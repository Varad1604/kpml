//! KPMPL Gate-to-Bill API Server
//!
//! Rust/Axum backend matching the frontend's httpAdapter.ts contract.

mod auth;
mod dataman_checks;
mod db;
mod erp;
mod erp_automation;
mod guards;
mod handlers;
mod types;

use axum::{
    middleware,
    routing::{get, post, put, patch, delete},
    Router,
};
use handlers::{AppState, ErpMode};
use std::sync::Arc;
use tower_http::cors::CorsLayer;
use tower_http::limit::RequestBodyLimitLayer;
use tower_http::set_header::SetResponseHeaderLayer;
use tracing::{Level, info};
use tracing_subscriber::fmt::format::FmtSpan;

type BoxError = Box<dyn std::error::Error + Send + Sync>;

fn main() -> Result<(), BoxError> {
    // `kpmpl-api.exe --service` is how the Windows Service Control Manager
    // starts us (see deploy/install-services.ps1). Without the flag the
    // binary runs in the console, which is how developers run it.
    #[cfg(windows)]
    if std::env::args().any(|a| a == "--service") {
        return winsvc::run_as_service();
    }
    let args: Vec<String> = std::env::args().collect();
    if args.iter().any(|arg| arg == "--check-provisioned-credentials") {
        let rt = tokio::runtime::Builder::new_multi_thread().enable_all().build()?;
        return rt.block_on(check_provisioned_credentials());
    }
    if let Some(pos) = args.iter().position(|a| a == "--create-admin") {
        let username = match args.get(pos + 1) {
            Some(u) if !u.starts_with("--") => u.clone(),
            _ => return Err("usage: kpmpl-api.exe --create-admin <username>".into()),
        };
        let rt = tokio::runtime::Builder::new_multi_thread().enable_all().build()?;
        return rt.block_on(create_admin(username));
    }
    let rt = tokio::runtime::Builder::new_multi_thread().enable_all().build()?;
    rt.block_on(run(async {
        let _ = tokio::signal::ctrl_c().await;
    }))
}

async fn check_provisioned_credentials() -> Result<(), BoxError> {
    let database_url = std::env::var("DATABASE_URL")?;
    let pool = sqlx::PgPool::connect(&database_url).await?;
    let accounts = sqlx::query_as::<_, (String, String, String)>(
        "SELECT username, password_hash, password_salt FROM users WHERE NOT synthetic ORDER BY username",
    )
    .fetch_all(&pool)
    .await?;
    check_credential_rows(&accounts)
}

fn check_credential_rows(accounts: &[(String, String, String)]) -> Result<(), BoxError> {
    use argon2::{password_hash::PasswordHash, Algorithm, Params, Version};

    if accounts.is_empty() {
        return Err("No provisioned accounts found.".into());
    }
    let invalid: Vec<_> = accounts.iter().filter(|(_, hash, salt)| {
        salt.trim().is_empty() || !PasswordHash::new(hash).is_ok_and(|parsed| {
            Algorithm::try_from(parsed.algorithm).is_ok()
                && parsed.version.is_none_or(|version| Version::try_from(version).is_ok())
                && Params::try_from(&parsed).is_ok()
                && parsed.salt.is_some_and(|salt| salt.decode_b64(&mut [0; 64]).is_ok())
                && parsed.hash.is_some()
        })
    }).map(|(username, _, _)| username.as_str()).collect();
    if !invalid.is_empty() {
        return Err(format!("Missing or invalid credentials for: {}", invalid.join(", ")).into());
    }
    Ok(())
}

#[cfg(test)]
#[test]
fn provisioning_check_rejects_blank_and_malformed_credentials() {
    let account = |hash: &str, salt: &str| ("plant-head".into(), hash.into(), salt.into());
    let hash = auth::hash_password("Test fixture credential", "unused").unwrap();
    assert!(check_credential_rows(&[account(&hash, "present")]).is_ok());
    for row in [account("", ""), account("malformed", "present"), account(&hash, " ")] {
        let error = check_credential_rows(&[row]).unwrap_err().to_string();
        assert_eq!(error, "Missing or invalid credentials for: plant-head");
    }
}

/// One-time bootstrap: creates an admin with a random temporary password that
/// must be changed at first sign-in. Prints the password once; it is never logged.
async fn create_admin(username: String) -> Result<(), BoxError> {
    dotenvy::dotenv().ok();
    let database_url =
        std::env::var("DATABASE_URL").map_err(|_| "DATABASE_URL environment variable is required")?;
    let pool = sqlx::PgPool::connect(&database_url).await?;
    db::init(&pool, None).await?;

    let exists: Option<(uuid::Uuid,)> = sqlx::query_as("SELECT id FROM users WHERE username = $1")
        .bind(&username)
        .fetch_optional(&pool)
        .await?;
    if exists.is_some() {
        return Err(format!("user '{username}' already exists").into());
    }

    let temp_pw = types::random_password(20);
    let salt = uuid::Uuid::now_v7().to_string();
    let pw_hash = auth::hash_password(&temp_pw, &salt).map_err(|e| format!("hash failed: {e}"))?;
    let now = chrono::Utc::now();
    sqlx::query(
        "INSERT INTO users (id, username, password_hash, password_salt, display_name, roles_json, synthetic, active, must_change_password, created_at, updated_at) VALUES ($1, $2, $3, $4, $5, $6, false, true, true, $7, $7)",
    )
    .bind(uuid::Uuid::now_v7())
    .bind(&username)
    .bind(&pw_hash)
    .bind(&salt)
    .bind(&username)
    .bind(r#"["admin"]"#)
    .bind(now)
    .execute(&pool)
    .await?;

    println!("Admin '{username}' created.");
    println!("Temporary password (shown once, change at first sign-in): {temp_pw}");
    Ok(())
}


/// R3-H4 break-glass admin. If KPMPL_BREAKGLASS_USER names an account, the API
/// makes sure it exists, is active and holds the admin role, so a lost admin
/// password or a mass forced-reset can never lock everyone out. A missing
/// account is created with a temporary password printed once (never logged);
/// it must still be changed at first sign-in. Every break-glass sign-in is
/// written to audit_events and logged at WARN.
async fn ensure_breakglass(pool: &sqlx::PgPool) -> Result<(), BoxError> {
    let Some(username) = handlers::breakglass_username() else { return Ok(()) };
    let existing: Option<(uuid::Uuid, String, bool)> =
        sqlx::query_as("SELECT id, roles_json, active FROM users WHERE username = $1")
            .bind(&username)
            .fetch_optional(pool)
            .await?;
    match existing {
        Some((id, roles_json, active)) => {
            let mut roles: Vec<String> = serde_json::from_str(&roles_json).unwrap_or_default();
            if !roles.iter().any(|r| r == "admin") {
                roles.push("admin".to_string());
            }
            if !active || !roles_json.contains("\"admin\"") {
                sqlx::query("UPDATE users SET active = TRUE, roles_json = $1, updated_at = NOW() WHERE id = $2")
                    .bind(serde_json::to_string(&roles)?)
                    .bind(id)
                    .execute(pool)
                    .await?;
            }
            tracing::warn!("Break-glass admin '{username}' is enabled (KPMPL_BREAKGLASS_USER)");
        }
        None => {
            create_admin(username).await?;
        }
    }
    Ok(())
}

async fn run(shutdown: impl std::future::Future<Output = ()> + Send + 'static) -> Result<(), BoxError> {
    // Load .env
    dotenvy::dotenv().ok();

    // Initialize tracing
    tracing_subscriber::fmt()
        .with_max_level(Level::INFO)
        .with_span_events(FmtSpan::ACTIVE)
        .init();

    info!("Starting KPMPL Gate-to-Bill API Server v1.5...");

    // Load configuration. DATABASE_URL is required — no hardcoded fallback, no
    // credential fallback, and the URL is never logged (secrets redacted).
    let database_url = match std::env::var("DATABASE_URL") {
        Ok(url) => url,
        Err(_) => return Err("DATABASE_URL environment variable is required".into()),
    };
    info!("Database configured");

    let dataman_url = std::env::var("DATAMAN_DATABASE_URL").ok();

    // Create PostgreSQL connection pool
    let pool = sqlx::PgPool::connect(&database_url).await?;
    info!("PostgreSQL database pool created");

    // Initialize migrations + optional SQL Server 2016 read-only pool
    db::init(&pool, dataman_url.as_deref()).await?;
    info!("Database initialized");
    ensure_breakglass(&pool).await?;

        // Build the optional DataMan repo from configuration only. A DataMan connection
        // failure must not prevent the local API from starting.
    let (erp_mode, erp) = initialize_erp(dataman_url.as_deref());
    info!(
        "ERP mode = {:?} (dataman configured: {})",
        erp_mode,
        dataman_url.is_some()
    );

    // Start ERP automation background task (non-fatal; degrades to Local mode).
    let automation = erp_automation::start(pool.clone(), erp.clone()).await;

    // Document store (local NTFS volume) must be writable before we serve.
    let docs = kpmpl_infra::docstore::DocumentStore::from_env()?;
    docs.ensure_ready().await?;
    info!("Document store ready");

    // ClamAV is checked per upload (fail closed); a warning here only.
    let clamav = kpmpl_infra::clamav::ClamAvClient::from_env();
    if let Err(e) = clamav.ping().await {
        tracing::warn!("ClamAV not reachable at startup; uploads will be refused until it is: {e}");
    } else {
        // V-1: prove the scanner really detects malware (EICAR) and is not a
        // stub that answers OK to everything. A failed self-test is logged as
        // an ERROR and reported by /api/v1/health; uploads are refused until
        // a later self-test passes.
        match clamav.self_test().await {
            Ok(()) => info!("ClamAV EICAR self-test passed"),
            Err(e) => tracing::error!("ClamAV EICAR self-test FAILED, uploads will be refused: {e}"),
        }
    }

    // V-8 / U4: id -> name map for "Entered by", package creator and history.
    handlers::refresh_user_names(&pool).await;
    {
        let pool = pool.clone();
        tokio::spawn(async move {
            let mut tick = tokio::time::interval(std::time::Duration::from_secs(60));
            loop {
                tick.tick().await;
                handlers::refresh_user_names(&pool).await;
            }
        });
    }

    let max_upload_mb: usize = std::env::var("MAX_UPLOAD_MB")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(10);
    let max_upload_bytes = max_upload_mb.saturating_mul(1024 * 1024);

    let login_limiter = kpmpl_infra::ratelimit::LoginLimiter::default();
    {
        let l = login_limiter.clone();
        tokio::spawn(async move {
            let mut tick = tokio::time::interval(std::time::Duration::from_secs(300));
            loop {
                tick.tick().await;
                l.retain_recent();
            }
        });
    }

    let state = Arc::new(AppState {
        package_allows_handwritten_grn: std::env::var("PACKAGE_ALLOWS_HANDWRITTEN_GRN").is_ok_and(|v| v.trim().eq_ignore_ascii_case("true")),
        overview_roles: handlers::overview_roles(std::env::var("OVERVIEW_ROLES").ok().as_deref()),
        pool,
        dataman_url,
        erp,
        #[cfg(test)]
        test_gate_prefills: Default::default(),
        erp_automation: Some(automation),
        clamav,
        docs,
        login_limiter,
        max_upload_bytes,
    });

    // Production is same-origin behind Caddy, so no CORS is needed. A
    // development origin (e.g. the Vite server) may be allowed via WEB_ORIGIN.
    let cors = match std::env::var("WEB_ORIGIN").ok().and_then(|o| o.parse::<axum::http::HeaderValue>().ok()) {
        Some(origin) => Some(
            CorsLayer::new()
                .allow_origin(origin)
                .allow_methods([axum::http::Method::GET, axum::http::Method::POST, axum::http::Method::PUT, axum::http::Method::PATCH, axum::http::Method::DELETE])
                .allow_headers([axum::http::header::CONTENT_TYPE, axum::http::header::AUTHORIZATION, axum::http::header::HeaderName::from_static("idempotency-key"), axum::http::header::HeaderName::from_static("if-match"), axum::http::header::HeaderName::from_static("x-requested-with")])
                .allow_credentials(true),
        ),
        None => None,
    };

    let mut app = build_app(state, max_upload_bytes);
    if let Some(cors) = cors {
        app = app.layer(cors);
    }

    // Loopback only: Caddy 2 is the single public entry (port 443).
    let bind_addr = std::env::var("BIND_ADDR").unwrap_or_else(|_| "127.0.0.1:3011".to_string());
    let addr: std::net::SocketAddr = bind_addr.parse()?;
    if !addr.ip().is_loopback() {
        return Err("BIND_ADDR must be a loopback address; Caddy is the only public entry point".into());
    }
    let listener = tokio::net::TcpListener::bind(addr).await?;
    info!("Server listening on http://{addr} (behind Caddy)");

    axum::serve(listener, app)
        .with_graceful_shutdown(shutdown)
        .await?;

    Ok(())
}

fn initialize_erp(dataman_url: Option<&str>) -> (ErpMode, Option<erp::ErpRepo>) {
    let erp = dataman_url.and_then(db::init_dataman);
    let mode = match (dataman_url.is_some(), erp.is_some()) {
        (true, true) => ErpMode::Hybrid,
        (true, false) => ErpMode::ErpRead,
        (false, _) => ErpMode::Local,
    };
    (mode, erp)
}

#[cfg(test)]
mod startup_tests {
    use super::*;

    #[test]
    fn invalid_dataman_credentials_do_not_abort_startup() {
        let url = "mssql://pravahax_readonly:invalid@127.0.0.1:1/KAYGAONNew24?encrypt=true";
        let (mode, erp) = initialize_erp(Some(url));

        assert_eq!(mode, ErpMode::Hybrid);
        assert!(erp.is_some_and(|repo| repo.is_configured()));
    }

    #[test]
    fn missing_dataman_configuration_uses_local_mode() {
        let (mode, erp) = initialize_erp(None);

        assert_eq!(mode, ErpMode::Local);
        assert!(erp.is_none());
    }
}

/// Request logging middleware
/// The idempotency layer keys stored responses by request path. That path
/// must come from the server's view of the request, never from the client, so
/// any client-supplied `x-original-path` is replaced with the real URI path.
/// The API router with every app-level layer (body limits, JSON errors,
/// security headers, logging). Used by `run` and by the integration tests, so
/// tests exercise the same limits as production.
pub(crate) fn build_app(state: Arc<AppState>, max_upload_bytes: usize) -> Router {
    // Caddy 2 forwards /api/v1 only; the contract lives there exclusively.
    // Liveness probes are also exposed at the root for the Windows service
    // monitor. Body limit: largest PDF plus multipart overhead.
    // R9-1: axum's extractors (Multipart, Json) default to a 2 MB cap
    // (DefaultBodyLimit). That was the real ~2 MB upload limit. It is now the
    // same transport cap as RequestBodyLimitLayer (file limit + 1 MiB); the
    // upload handler enforces the 10 MB file limit itself with a 413.
    let body_limit = max_upload_bytes.saturating_add(1024 * 1024);
    Router::new()
        .route("/healthz", get(handlers::healthz))
        .route("/readyz", get(handlers::readyz))
        .nest("/api/v1", guards::guarded_api_routes(state.clone()))
        .layer(axum::extract::DefaultBodyLimit::max(body_limit))
        // V-10: the body limit sits inside json_errors so an oversize upload
        // gets the JSON 413 ("File is larger than 10 MB."), never raw text.
        .layer(RequestBodyLimitLayer::new(body_limit))
        .layer(middleware::from_fn(guards::json_errors))
        .layer(SetResponseHeaderLayer::if_not_present(
            axum::http::header::X_CONTENT_TYPE_OPTIONS,
            axum::http::HeaderValue::from_static("nosniff"),
        ))
        .layer(SetResponseHeaderLayer::if_not_present(
            axum::http::header::CACHE_CONTROL,
            axum::http::HeaderValue::from_static("no-store"),
        ))
        .layer(middleware::from_fn(request_logger))
        .layer(middleware::from_fn(stamp_request_path))
        .with_state(state)
}

async fn stamp_request_path(
    mut req: axum::http::Request<axum::body::Body>,
    next: axum::middleware::Next,
) -> axum::response::Response {
    let path = req.uri().path().to_string();
    req.headers_mut().remove("x-original-path");
    if let Ok(v) = axum::http::HeaderValue::from_str(&path) {
        req.headers_mut().insert("x-original-path", v);
    }
    next.run(req).await
}

async fn request_logger(
    req: axum::http::Request<axum::body::Body>,
    next: axum::middleware::Next,
) -> axum::response::Response {
    let method = req.method().clone();
    let uri = req.uri().clone();
    let start = std::time::Instant::now();
    let response = next.run(req).await;
    let elapsed = start.elapsed();
    info!("{} {} {}ms", method, uri, elapsed.as_millis());
    response
}

/// Windows Server 2025 native service host (Architecture V1.4: no Docker).
#[cfg(windows)]
mod winsvc {
    use super::BoxError;
    use std::ffi::OsString;
    use std::time::Duration;
    use windows_service::service::{
        ServiceControl, ServiceControlAccept, ServiceExitCode, ServiceState, ServiceStatus, ServiceType,
    };
    use windows_service::service_control_handler::{self, ServiceControlHandlerResult};
    use windows_service::{define_windows_service, service_dispatcher};

    pub const SERVICE_NAME: &str = "kpmpl-api";

    define_windows_service!(ffi_service_main, service_main);

    pub fn run_as_service() -> Result<(), BoxError> {
        service_dispatcher::start(SERVICE_NAME, ffi_service_main)?;
        Ok(())
    }

    fn service_main(_args: Vec<OsString>) {
        if let Err(e) = run_service() {
            tracing::error!("kpmpl-api service stopped with error: {e}");
        }
    }

    fn status(state: ServiceState, accept: ServiceControlAccept, code: u32) -> ServiceStatus {
        ServiceStatus {
            service_type: ServiceType::OWN_PROCESS,
            current_state: state,
            controls_accepted: accept,
            exit_code: ServiceExitCode::Win32(code),
            checkpoint: 0,
            wait_hint: Duration::from_secs(10),
            process_id: None,
        }
    }

    fn run_service() -> Result<(), BoxError> {
        let (tx, rx) = tokio::sync::oneshot::channel::<()>();
        let mut tx = Some(tx);
        let handle = service_control_handler::register(SERVICE_NAME, move |event| match event {
            ServiceControl::Stop | ServiceControl::Shutdown => {
                if let Some(t) = tx.take() {
                    let _ = t.send(());
                }
                ServiceControlHandlerResult::NoError
            }
            ServiceControl::Interrogate => ServiceControlHandlerResult::NoError,
            _ => ServiceControlHandlerResult::NotImplemented,
        })?;
        handle.set_service_status(status(
            ServiceState::Running,
            ServiceControlAccept::STOP | ServiceControlAccept::SHUTDOWN,
            0,
        ))?;

        // The SCM starts services in System32; load config next to the exe.
        if let Ok(exe) = std::env::current_exe() {
            if let Some(dir) = exe.parent() {
                let _ = std::env::set_current_dir(dir);
            }
        }
        let rt = tokio::runtime::Builder::new_multi_thread().enable_all().build()?;
        let result = rt.block_on(super::run(async move {
            let _ = rx.await;
        }));
        let code = if result.is_ok() { 0 } else { 1 };
        handle.set_service_status(status(ServiceState::Stopped, ServiceControlAccept::empty(), code))?;
        result
    }
}

pub(crate) fn api_routes() -> Router<Arc<AppState>> {
    Router::new()
        // Health
        .route("/healthz", get(handlers::healthz))
        .route("/readyz", get(handlers::readyz))
        .route("/health", get(handlers::health))
        .route("/config/policies", get(handlers::config_policies))
        // Auth (§5.1)
        .route("/auth/login", post(handlers::login).layer(axum::extract::DefaultBodyLimit::max(4096)))
        .route("/auth/me", get(handlers::me))
        .route("/auth/logout", post(handlers::logout))
        .route("/auth/change-password", post(handlers::change_password).layer(axum::extract::DefaultBodyLimit::max(4096)))
        // Receiving (§5.2)
        .route("/receiving-visits", get(handlers::list_visits).post(handlers::create_visit))
        .route("/receiving-visits/counts", get(handlers::visit_counts))
        .route("/plate-override-approvals", get(handlers::list_plate_override_approvals))
        .route("/receiving-visits/{id}", get(handlers::get_visit).patch(handlers::correct_visit))
        .route("/receiving-visits/{id}/timeline", get(handlers::get_timeline))
        .route("/reference-data/receiving", get(handlers::get_reference_data))
        // Gate follow-up (§5.3)
        .route("/receiving-visits/{id}/weighments", post(handlers::record_tare))
        .route("/receiving-visits/{id}/exit", post(handlers::record_exit))
        .route("/receiving-visits/{id}/plate-override-approval", post(handlers::approve_plate_override))
        .route("/receiving-visits/{id}/grn-links", post(handlers::record_grn))
        .route("/grn-qc-exceptions", get(handlers::list_grn_qc_exceptions).post(handlers::resolve_grn_qc_exception))
        .route("/grn-replacement-approvals", get(handlers::list_grn_replacement_approvals))
        .route("/receiving-visits/{id}/grn-replacement-decisions", post(handlers::decide_grn_replacement))
        // QC (§5.4)
        .route("/qc/queue", get(handlers::get_qc_queue))
        .route("/qc/review-queue", get(handlers::get_qc_review_queue))
        .route("/receiving-visits/{id}/qc-inspections", get(handlers::get_qc_inspections).post(handlers::submit_qc))
        .route("/qc-inspections/{inspection_id}/decisions", post(handlers::review_qc))
        // Reports (§5.5)
        .route("/reports/overview", get(handlers::get_overview))
        .route("/reports/receiving.csv", get(handlers::export_receiving_csv))
        // Admin (§5.6)
        .route("/admin/master-items", get(handlers::list_master_items))
        .route("/admin/master-items/{id}", patch(handlers::review_master_item))
        .route("/admin/users", get(handlers::list_users).post(handlers::create_user))
        .route("/admin/users/{id}", patch(handlers::update_user))
        .route("/admin/users/{id}/reset-password", post(handlers::admin_reset_password))
        // Document packages (§5.7)
        .route("/document-packages", get(handlers::list_packages).post(handlers::create_package))
        .route("/document-packages/{id}", get(handlers::get_package).patch(handlers::update_package))
        .route("/document-packages/{id}/files", post(handlers::attach_file))
        .route("/document-packages/{id}/files/{file_id}", delete(handlers::remove_file))
        .route("/document-packages/{id}/items/{category}/applicability", put(handlers::set_not_applicable))
        .route("/document-packages/{id}/items/{category}/na-decision", post(handlers::na_decision))
        .route("/document-packages/{id}/actions", post(handlers::package_action))
        .route("/document-files/{file_id}/content", get(handlers::file_content))
        // Head Office (§5.8)
        .route("/head-office/cases", get(handlers::list_ho_cases))
        .route("/accounting/queue", get(handlers::list_accounting_queue))
        .route("/head-accountant/cases", get(handlers::list_head_accountant_cases))
        .route("/document-packages/{id}/accounting", post(handlers::accounting_action))
        .route("/accounting/cases/{id}/checks", post(handlers::record_accounting_checks))
        .route("/head-office/reviews", post(handlers::ho_check_item))
        .route("/head-office/cases/{id}/erp-milestones", post(handlers::record_erp_milestone))
        .route("/document-packages/{id}/erp-milestones/plant-head-approval", post(handlers::record_erp_milestone))
        .route("/head-office/cases/{id}/reminders", post(handlers::send_reminder))
        // ERP automation (§9)
        .route("/erp/sync/status", get(handlers::get_erp_sync_status))
        .route("/erp/sync/summary", get(handlers::get_erp_sync_summary))
        .route("/erp/gate/{kind}/{page}", get(handlers::live_gate_register))
        .route("/erp/gate/visits/{doc_id}", get(handlers::live_gate_visit))
        .route("/erp/gate-entries/recent", get(handlers::erp_recent_gate_entries))
        .route("/erp/prefill/gate/{doc_id}", get(handlers::erp_gate_prefill))
        .route("/erp/sync/log", get(handlers::get_erp_sync_log))
        .route("/erp/reconciliation/queue", get(handlers::get_erp_reconciliation_queue))
        .route("/erp/sync/trigger", post(handlers::trigger_erp_manual_sync))
        .route("/erp/discover-columns", get(handlers::discover_erp_columns))
}
#[cfg(test)]
#[path = "role_routes_test.rs"]
mod role_routes_test;
#[cfg(test)]
#[path = "r9_batch1_test.rs"]
mod r9_batch1_test;
#[cfg(test)]
#[path = "r9_batch2_test.rs"]
mod r9_batch2_test;
#[cfg(test)]
#[path = "r10_grn_test.rs"]
mod r10_grn_test;
#[cfg(test)]
#[path = "r10_handwritten_grn_test.rs"]
mod r10_handwritten_grn_test;
#[cfg(test)]
#[path = "r10_plate_test.rs"]
mod r10_plate_test;
#[cfg(test)]
mod r11_release_test;
