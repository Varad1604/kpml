//! Endpoint handlers matching the frontend's httpAdapter.ts contract.

use crate::auth;
use crate::erp::{within_limit, ErpError, ErpRepo};
use crate::erp_automation::ErpAutomation;
use crate::types::*;
use axum::body::Bytes;
use axum::extract::{FromRequest, Path, Query, Request, State};
use axum::http::{header, HeaderMap, Method, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::Serialize;
use serde_json::json;
use sqlx::{Row, PgPool, Postgres};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;
use uuid::Uuid;

/// App state shared across handlers.
/// `dataman_url` is Some when SQL Server 2016 read-only pool is configured;
/// handlers can use it to determine whether DataMan queries are supported.
/// `erp` holds the read-only Tiberius repo when a DataMan config is available.
#[derive(Clone)]
pub struct AppState {
    pub package_allows_handwritten_grn: bool,
    pub pool: PgPool,
    pub overview_roles: Vec<String>,
    #[allow(dead_code)]
    pub dataman_url: Option<String>,
    #[allow(dead_code)]
    pub erp: Option<ErpRepo>,
    #[cfg(test)]
    pub test_gate_prefills: HashMap<String, serde_json::Value>,
    #[allow(dead_code)]
    pub erp_automation: Option<ErpAutomation>,
    /// ClamAV 1.4 client: every uploaded PDF is scanned; scanner down => refused.
    pub clamav: kpmpl_infra::clamav::ClamAvClient,
    /// Local NTFS document store; the API serves every file, verified by SHA-256.
    pub docs: kpmpl_infra::docstore::DocumentStore,
    /// In-memory login throttle (governor); lockout itself lives in PostgreSQL.
    pub login_limiter: kpmpl_infra::ratelimit::LoginLimiter,
    /// Maximum accepted PDF size in bytes.
    pub max_upload_bytes: usize,
}

/// ERP operating mode: LOCAL (PostgreSQL only), ERP_READ (reads from DataMan),
/// HYBRID (reads from DataMan when available, falls back to PostgreSQL).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ErpMode {
    #[default]
    Local,
    ErpRead,
    Hybrid,
}

impl AppState {
    /// Effective ERP mode for this request context.
    ///
    /// - Hybrid: DataMan URL configured AND ErpRepo available → DataMan with PostgreSQL fallback
    /// - ErpRead: DataMan URL configured but ErpRepo not built → DataMan only
    /// - Local: no DataMan URL → PostgreSQL only
    pub fn erp_mode(&self) -> ErpMode {
        match (self.dataman_url.is_some(), self.erp.is_some()) {
            (true, true) => ErpMode::Hybrid,
            (true, false) => ErpMode::ErpRead,
            (false, _) => ErpMode::Local,
        }
    }

    /// True when ERP read operations should source from DataMan (ERP_READ or HYBRID).
    pub fn erp_reads_enabled(&self) -> bool {
        matches!(self.erp_mode(), ErpMode::ErpRead | ErpMode::Hybrid)
    }
}

async fn dataman_gate_prefill(
    state: &AppState,
    gate_entry_ref: &str,
) -> Option<Result<Option<serde_json::Value>, ErpError>> {
    #[cfg(test)]
    if let Some(prefill) = state.test_gate_prefills.get(gate_entry_ref) {
        return Some(Ok(Some(prefill.clone())));
    }

    match &state.erp {
        Some(erp) => Some(within_limit(erp.gate_prefill(gate_entry_ref)).await),
        None => None,
    }
}

/// Stage 6 — Data ownership rules (LOCAL / ERP_READ / HYBRID).
///
/// PostgreSQL-owned (transactional, always from PostgreSQL):
///   receiving_visits, qc_inspections, qc_reviews, qc_revisions,
///   document_packages, document_files, users, audit_events,
///   erp_milestones, idempotency_records
///
/// ERP-owned (DataMan read-only, SELECT only via pravahax_readonly):
///   GateInOut, Weightment, POrd, POrdDetail, PChallan, PChallanDetail,
///   PurBill, PurBillDet, GSTPurchase, StockHead, VoucherType, SubGroup, ItemMast
///
/// Dual-owned (mode-dependent):
///   reference_data (suppliers/materials) — PostgreSQL in LOCAL,
///   DataMan (ItemMast/GateInOut) in ERP_READ / HYBRID.

// ============================================================================
// RESPONSE HELPERS
// ============================================================================

fn ok<T: Serialize>(data: T) -> Response {
    (StatusCode::OK, Json(DataEnvelope { data })).into_response()
}

fn created<T: Serialize>(data: T) -> Response {
    (StatusCode::CREATED, Json(DataEnvelope { data })).into_response()
}

fn no_content() -> Response {
    StatusCode::NO_CONTENT.into_response()
}

pub(crate) struct ApiJson<T>(T);

/// A plain-words hint for a JSON body that didn't fit: the field it was about and what was
/// wrong, from serde's path and message, never the raw parser text.
pub(crate) fn json_field_hint(body_text: &str) -> Option<String> {
    let rest = body_text.split("target type: ").nth(1)?;
    let ident = |s: &str| !s.is_empty() && s.len() <= 64 && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '.' || c == '[' || c == ']');
    if let Some(start) = rest.find("missing field `") {
        let name = rest[start + 15..].split('`').next()?;
        return ident(name).then(|| format!("'{name}' is required."));
    }
    let (path, detail) = rest.split_once(": ")?;
    if !ident(path) || path == "." {
        return None;
    }
    let field = path.rsplit('.').next().unwrap_or(path);
    let looks_like_weight = field.to_ascii_lowercase().contains("weight") || field == "value";
    if detail.starts_with("invalid type") && looks_like_weight {
        return Some(format!("'{field}': send the weight as text in kg, for example \"25000\"."));
    }
    if detail.starts_with("invalid type") {
        return Some(format!("'{field}' has the wrong type."));
    }
    if detail.starts_with("unknown variant") {
        return Some(format!("'{field}' has a value that isn't allowed."));
    }
    Some(format!("Check '{field}'."))
}

impl<S: Send + Sync, T: serde::de::DeserializeOwned> FromRequest<S> for ApiJson<T> {
    type Rejection = Response;

    async fn from_request(request: Request, state: &S) -> Result<Self, Self::Rejection> {
        match Json::<T>::from_request(request, state).await {
            Ok(Json(input)) => Ok(Self(input)),
            Err(rejection) => {
                let status = rejection.status();
                let (code, message) = match status {
                    StatusCode::PAYLOAD_TOO_LARGE => ("PAYLOAD_TOO_LARGE", "This request exceeds the allowed size."),
                    StatusCode::UNSUPPORTED_MEDIA_TYPE => ("UNSUPPORTED_MEDIA_TYPE", "Send this request as JSON."),
                    _ => ("VALIDATION_FAILED", "Check the request fields and try again."),
                };
                // R4-G7: name the field (never the parser's own words). Callers reaching here
                // have already passed the permission gate (R3-M2).
                if code == "VALIDATION_FAILED" {
                    if let Some(message) = json_field_hint(&rejection.body_text()) {
                        return Err(err(ApiError::new(code, &message, status.as_u16())));
                    }
                }
                Err(err(ApiError::new(code, message, status.as_u16())))
            }
        }
    }
}

/// 400 for a list filter that is unknown or out of range (R3-L2).
pub(crate) fn bad_query(message: impl Into<String>) -> Response {
    err(ApiError::new("BAD_QUERY", &message.into(), 400))
}

/// R3-L2 / R3-M6: list filters are checked, not clamped, so junk is refused instead of ignored.
/// Round 6.2 (U2): the Receiving Register sort options. Each maps to a fixed ORDER BY; the id
/// tie-break keeps paging stable.
pub(crate) const VISIT_SORTS: [&str; 7] = ["newest", "oldest", "gateEntry", "vehicle", "plate", "supplier", "supplierDesc"];

pub(crate) fn visit_sort_order(sort: &str) -> &'static str {
    match sort {
        "oldest" => "COALESCE(arrived_at, created_at) ASC, id ASC",
        "gateEntry" => "official_gate_entry_ref ASC, id ASC",
        "vehicle" | "plate" => "vehicle_number ASC, id ASC",
        "supplier" => "LOWER(supplier_display_name) ASC, id ASC",
        "supplierDesc" => "LOWER(supplier_display_name) DESC, id DESC",
        _ => "COALESCE(arrived_at, created_at) DESC, official_gate_entry_ref ASC",
    }
}

pub(crate) fn check_visit_list_query(q: &VisitListQuery, statuses: &[String]) -> Result<(), String> {
    if let Some(sort) = &q.sort {
        if !VISIT_SORTS.contains(&sort.as_str()) {
            return Err(format!("sort must be one of {}.", VISIT_SORTS.join(", ")));
        }
    }
    if let Some(page) = q.page {
        if !(1..=100_000).contains(&page) {
            return Err("page must be between 1 and 100000.".into());
        }
    }
    if let Some(size) = q.page_size {
        if !(1..=500).contains(&size) {
            return Err("pageSize must be between 1 and 500.".into());
        }
    }
    if let Some(days) = q.since_days {
        if !(1..=3650).contains(&days) {
            return Err("sinceDays must be between 1 and 3650.".into());
        }
    }
    if let Some(search) = &q.search {
        if search.chars().count() > 100 || search.chars().any(|c| c.is_control() && !c.is_whitespace()) {
            return Err("search must be at most 100 characters with no control characters.".into());
        }
    }
    if let Some(exit) = &q.exit_status {
        if !["on_premises", "exited"].contains(&exit.as_str()) {
            return Err("exitStatus must be on_premises or exited.".into());
        }
    }
    if let Some(grn) = &q.grn_status {
        if !["not_recorded", "handwritten_recorded", "reference_recorded", "official_pending"].contains(&grn.as_str()) {
            return Err("Unknown GRN status filter.".into());
        }
    }
    const QC: [&str; 7] = ["pending", "in_progress", "submitted", "returned", "accepted", "accepted_with_deduction", "rejected"];
    if let Some(bad) = statuses.iter().find(|s| !QC.contains(&s.as_str())) {
        let shown: String = bad.chars().filter(|c| !c.is_control()).take(40).collect();
        return Err(format!("Unknown qcStatus '{shown}'."));
    }
    Ok(())
}

pub(crate) fn check_counts_days(days: Option<i64>) -> Result<i64, String> {
    match days {
        None => Ok(7),
        Some(days) if (1..=3650).contains(&days) => Ok(days),
        Some(_) => Err("days must be between 1 and 3650.".into()),
    }
}

fn err(e: ApiError) -> Response {
    let body = ErrorEnvelope {
        error: ErrorBody {
            code: e.code,
            message: e.message,
            fields: e.fields,
            request_id: Some(uuid::Uuid::now_v7().to_string()),
            meta: e.meta,
        },
    };
    (StatusCode::from_u16(e.status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR), Json(body)).into_response()
}

fn not_found() -> ApiError {
    ApiError::new("NOT_FOUND", "Record not found.", 404)
}

fn unauthenticated() -> ApiError {
    ApiError::new("UNAUTHENTICATED", "Please sign in.", 401)
}

fn forbidden() -> ApiError {
    ApiError::new("FORBIDDEN", "You do not have permission.", 403)
}

fn validation(msg: &str, fields: HashMap<String, String>) -> ApiError {
    ApiError::new("VALIDATION_FAILED", msg, 422).with_fields(fields)
}

fn version_conflict() -> ApiError {
    ApiError::new("VERSION_CONFLICT", "Updated by someone else. Refresh and try again.", 409)
}

fn invalid_state_transition() -> ApiError {
    ApiError::new("INVALID_STATE_TRANSITION", "Invalid package status transition.", 409)
}

// ============================================================================
// IDEMPOTENCY (Stage 4 — PostgreSQL)
// ============================================================================

/// Check if a write request has already been processed for this (user, method, path, key).
async fn idempotency_check<'e>(
    pool: impl sqlx::Executor<'e, Database = Postgres>,
    user_id: &str,
    method: &str,
    path: &str,
    key: &str,
) -> Result<Option<(u16, String)>, ApiError> {
    let user_id_uuid = match Uuid::parse_str(user_id) {
        Ok(u) => u,
        Err(_) => return Err(ApiError::new("SERVER_ERROR", "Invalid user id.", 500)),
    };
    let row: Option<(i32, String, Option<String>)> = sqlx::query_as::<_, (i32, String, Option<String>)>(
        "SELECT response_status, response_body, request_body_sha256 FROM idempotency_records WHERE user_id = $1 AND method = $2 AND path = $3 AND key = $4",
    )
    .bind(&user_id_uuid)
    .bind(method)
    .bind(path)
    .bind(key)
    .fetch_optional(pool)
    .await
    .map_err(|_| ApiError::new("SERVER_ERROR", "Idempotency check failed.", 500))?;
    // R3-M4: the key is bound to the body it first answered.
    if let Some((_, _, Some(stored))) = &row {
        if crate::guards::current_body_sha256().is_some_and(|now| &now != stored) {
            return Err(ApiError::new(
                "IDEMPOTENCY_KEY_REUSED",
                "This Idempotency-Key was already used for a different request. Use a new key.",
                422,
            ));
        }
    }
    Ok(row.map(|(status, body, _)| (status as u16, body)))
}

/// Store the response for an idempotent write request.
async fn idempotency_store<'e>(
    pool: impl sqlx::Executor<'e, Database = Postgres>,
    user_id: &str,
    method: &str,
    path: &str,
    key: &str,
    status: u16,
    body: &str,
) -> Result<(), ApiError> {
    let user_id_uuid = match Uuid::parse_str(user_id) {
        Ok(u) => u,
        Err(_) => return Err(ApiError::new("SERVER_ERROR", "Invalid user id.", 500)),
    };
    let id = uuid::Uuid::now_v7();
    let now = chrono::Utc::now();
    let result = sqlx::query::<Postgres>(
        "INSERT INTO idempotency_records (id, user_id, method, path, key, response_status, response_body, created_at, request_body_sha256) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)",
    )
    .bind(&id)
    .bind(&user_id_uuid)
    .bind(method)
    .bind(path)
    .bind(key)
    .bind(status as i32)
    .bind(body)
    .bind(&now)
    .bind(crate::guards::current_body_sha256())
    .execute(pool)
    .await;

    match result {
        Ok(_) => Ok(()),
        // SQLSTATE 23505 = unique_violation on UNIQUE(user_id, method, path, key).
        // Another request with the same key already stored the response — treat as idempotent success.
        Err(sqlx::Error::Database(db_err)) if db_err.code() == Some(std::borrow::Cow::Borrowed("23505")) => Ok(()),
        Err(_) => Err(ApiError::new("SERVER_ERROR", "Idempotency store failed.", 500)),
    }
}

/// Replay a previously stored idempotent response.
fn replay_idempotent_response(status: u16, body: &str) -> Response {
    let status_code = StatusCode::from_u16(status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
    let response = Response::builder()
        .status(status_code)
        .header(header::CONTENT_TYPE, "application/json")
        .body(axum::body::Body::from(body.to_string()))
        .unwrap_or_default();
    response
}

/// Capture a response's body and status, store it for idempotency, then return the response.
async fn store_idempotency_response(
    pool: &PgPool,
    user_id: &str,
    method: &Method,
    path: &str,
    key: &str,
    response: Response,
) -> Response {
    let (parts, body) = response.into_parts();
    let bytes = axum::body::to_bytes(body, usize::MAX).await.unwrap_or_default();
    let body_str = String::from_utf8_lossy(&bytes).to_string();
    let status = parts.status.as_u16();
    let _ = idempotency_store(pool, user_id, method.as_str(), path, key, status, &body_str).await;
    Response::from_parts(parts, axum::body::Body::from(bytes))
}

// ============================================================================
// MIDDLEWARE: auth, headers, idempotency
// ============================================================================

/// Extract the current user from the session cookie. Returns None if not authenticated.
pub async fn current_user(State(state): State<Arc<AppState>>, headers: HeaderMap) -> Option<crate::types::User> {
    let token = match auth::extract_token(&headers) {
        Some(t) => t,
        None => return None,
    };
    auth::user_from_token(&state.pool, &token).await
}

/// Require an authenticated user; returns 401 if missing.
pub async fn require_user(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
) -> Result<crate::types::User, Response> {
    current_user(State(state), headers)
        .await
        .ok_or_else(|| err(unauthenticated()))
}

static ROLE_MATRIX: std::sync::LazyLock<Option<RoleMatrix>> = std::sync::LazyLock::new(|| {
    match serde_json::from_str(include_str!("../../../../frontend/src/auth/role-matrix.json")) {
        Ok(matrix) => Some(matrix),
        Err(error) => {
            tracing::error!(%error, "Invalid role matrix");
            None
        }
    }
});

#[derive(serde::Deserialize)]
struct RoleMatrix {
    roles: HashMap<String, Vec<String>>,
}


pub(crate) fn overview_roles(setting: Option<&str>) -> Vec<String> {
    match setting {
        Some(list) => list.split(',').map(str::trim).filter(|r| !r.is_empty()).map(String::from).collect(),
        None => ROLE_MATRIX.as_ref().into_iter().flat_map(|m| &m.roles)
            .filter(|(_, grants)| grants.iter().any(|g| g == "overview.view"))
            .map(|(role, _)| role.clone()).collect(),
    }
}

fn overview_allowed(user: &User, state: &AppState) -> bool {
    user.active && user.roles().iter().any(|r| state.overview_roles.contains(r))
}

#[derive(Serialize)]
struct SessionInfo {
    #[serde(rename = "overviewAllowed")]
    overview_allowed: bool,
    #[serde(flatten)]
    user: User,
}

fn session_info(user: User, state: &AppState) -> SessionInfo {
    SessionInfo { overview_allowed: overview_allowed(&user, state), user }
}

/// Username of the break-glass admin (KPMPL_BREAKGLASS_USER), if configured.
pub(crate) fn breakglass_username() -> Option<String> {
    std::env::var("KPMPL_BREAKGLASS_USER")
        .ok()
        .map(|v| v.trim().to_string())
        .filter(|v| (3..=64).contains(&v.len()) && v.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_')))
}

fn is_breakglass(username: &str) -> bool {
    breakglass_username().is_some_and(|b| b == username)
}

/// Allow if the user holds any one of `actions` (used by the R3-M2 permission gate).
pub(crate) fn authorize_any(user: &User, actions: &[&str]) -> Result<(), Response> {
    let mut first = None;
    for action in actions {
        match authorize(user, action) {
            Ok(()) => return Ok(()),
            Err(e) => { first.get_or_insert(e); }
        }
    }
    Err(err(first.unwrap_or_else(forbidden)))
}

fn authorize(user: &User, action: &str) -> Result<(), ApiError> {
    if user.must_change_password == Some(true) && action != "auth.self" {
        return Err(ApiError::new("PASSWORD_CHANGE_REQUIRED", "Change your temporary password before continuing.", 403));
    }
    if ROLE_MATRIX.as_ref().is_some_and(|matrix| {
        user.active && user.roles().iter().any(|role| {
            matrix.roles.get(role).is_some_and(|actions| actions.iter().any(|grant| grant == action))
        })
    }) {
        Ok(())
    } else {
        Err(forbidden())
    }
}

/// Writes to an existing visit, inspection or package (anything with an id in the path),
/// and Head Office item reviews, must send `If-Match: <version>`.
/// Creates (`POST /receiving-visits`, `POST /document-packages`), auth, admin and ERP sync do not.
fn requires_if_match(method: &Method, path: &str) -> bool {
    if method == Method::GET || method == Method::HEAD || method == Method::OPTIONS {
        return false;
    }
    let p = path.trim_end_matches('/');
    let p = p.find("/api/v1").map(|i| &p[i + 7..]).unwrap_or(p);
    let segs: Vec<&str> = p.split('/').filter(|s| !s.is_empty()).collect();
    match segs.as_slice() {
        ["receiving-visits", _, ..] => true,
        ["qc-inspections", _, "decisions"] => true,
        ["document-packages", _, ..] => true,
        ["accounting", "cases", _, ..] => true,
        ["head-office", "reviews"] => true,
        ["head-office", "cases", _, ..] => true,
        _ => false,
    }
}

/// The integer version sent in If-Match (check_write_headers already refused a missing or bad one).
fn if_match_version(headers: &HeaderMap) -> i32 {
    headers.get(header::IF_MATCH).and_then(|v| v.to_str().ok()).and_then(|v| v.parse::<i32>().ok()).unwrap_or(-1)
}

/// True for characters that must never be stored in a reference or note:
/// control characters (NUL included) and Unicode bidi overrides that can disguise text.
fn is_unsafe_char(ch: char) -> bool {
    (ch.is_control() && ch != '\n' && ch != '\r' && ch != '\t')
        || matches!(ch, '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}' | '\u{200E}' | '\u{200F}' | '\u{FEFF}')
}

/// R3-M1: one sanitizer for free text. Trims, rejects blank, too short/long, and unsafe characters.
fn clean_text(value: &str, min: usize, max: usize, single_line: bool) -> Result<String, String> {
    let v = value.trim();
    let n = v.chars().count();
    if n == 0 {
        return Err("This field is required.".into());
    }
    if v.chars().any(|c| is_unsafe_char(c) || (single_line && c.is_control())) {
        return Err("Remove hidden or special characters and try again.".into());
    }
    if n < min {
        return Err(format!("Enter at least {min} characters."));
    }
    if n > max {
        return Err(format!("Keep this to {max} characters or fewer."));
    }
    Ok(v.to_string())
}

fn env_flag(name: &str, default: bool) -> bool {
    match std::env::var(name) {
        Ok(v) => matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "true" | "yes" | "on"),
        Err(_) => default,
    }
}

/// Package statuses in which the package is with Head Office (mirrors frontend HO_VISIBLE).
const HO_VISIBLE_STATUSES: &[&str] = &[
    "submitted_to_ho", "under_ho_review", "correction_requested", "resubmitted", "verified",
    "with_accounting", "with_head_accountant", "accounting_approved", "bill_posted", "returned_to_ho",
];

fn check_write_headers(method: &Method, headers: &HeaderMap) -> Result<(String, Option<String>), ApiError> {
    if method == Method::GET || method == Method::HEAD {
        return Ok((String::new(), None));
    }
    // X-Requested-With check
    if headers.get("X-Requested-With").and_then(|v| v.to_str().ok()) != Some("kpmpl-web") {
        return Err(ApiError::new("FORBIDDEN", "Missing X-Requested-With header.", 403));
    }
    // Idempotency-Key check (except login/logout)
    let path = headers.get("x-original-path").and_then(|v| v.to_str().ok()).unwrap_or("").to_string();
    let key = headers.get("Idempotency-Key").and_then(|v| v.to_str().ok()).map(|s| s.to_string());
    if !path.ends_with("/auth/login") && !path.ends_with("/auth/logout") {
        if key.is_none() {
            return Err(ApiError::new("VALIDATION_FAILED", "Idempotency-Key header required.", 422));
        }
    }
    // R3-M5: Idempotency-Key must be a sane token.
    if let Some(ref k) = key {
        if k.len() < 8 || k.len() > 128 || !k.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') {
            return Err(ApiError::new("BAD_REQUEST", "Idempotency-Key must be 8-128 letters, digits, '-' or '_'.", 400));
        }
    }
    // R3-H1 / R4-G4: every write to an existing visit or package must carry the record version.
    if requires_if_match(method, &path) {
        let valid = headers.get(header::IF_MATCH).and_then(|v| v.to_str().ok())
            .is_some_and(|v| !v.is_empty() && v.len() <= 10 && v.bytes().all(|b| b.is_ascii_digit()));
        if !valid {
            return Err(ApiError::new("PRECONDITION_REQUIRED", "This record may have changed. Refresh the page and try again.", 428));
        }
    }
    Ok((path, key))
}

// ============================================================================
// AUTH (§5.1)
// ============================================================================

/// POST /auth/login
pub async fn login(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    ApiJson(input): ApiJson<LoginInput>,
) -> Response {
    // One generic answer for unknown user, wrong password or
    // deactivated account: no account enumeration.
    let invalid = || err(ApiError::new("UNAUTHENTICATED", "Invalid username or password.", 401));
    let server_error = || err(ApiError::new("SERVER_ERROR", "Something went wrong. Please try again.", 500));

    if headers.get("X-Requested-With").and_then(|v| v.to_str().ok()) != Some("kpmpl-web") {
        return err(ApiError::new("FORBIDDEN", "Missing X-Requested-With header.", 403));
    }
    if !state.login_limiter.check(&client_ip(&headers), &input.username) {
        return err(ApiError::new("RATE_LIMITED", "Too many sign-in attempts. Wait a minute and try again.", 429));
    }

    let row_result = sqlx::query_as::<_, (uuid::Uuid, String, String, String, bool, bool, Option<bool>, Option<String>, Option<String>)>(
        "SELECT id, username, display_name, roles_json, synthetic, active, must_change_password, password_salt, password_hash FROM users WHERE username = $1",
    )
    .bind(&input.username)
    .fetch_optional(&state.pool)
    .await;
    let row = match row_result {
        Ok(r) => r,
        Err(e) => {
            tracing::error!("login lookup failed: {e:?}");
            return server_error();
        }
    };

    let Some((id_uuid, username, display_name, roles_json, synthetic, active, must_change, salt, hash)) = row else {
        // Burn comparable CPU so timing does not reveal unknown usernames.
        let _ = auth::hash_password(&input.password, "");
        return invalid();
    };
    if !active {
        return invalid();
    }

    let valid = match (salt.as_deref(), hash.as_deref()) {
        (Some(salt), Some(hash)) => auth::verify_password(&input.password, salt, hash),
        _ => false,
    };
    if !valid {
        return invalid();
    }

    let id = id_uuid.to_string();
    let Ok(mut tx) = state.pool.begin().await else { return server_error() };
    // A login verified against the old password cannot create a session after a password change.
    match sqlx::query_scalar::<_, Uuid>(
        "SELECT id FROM users WHERE id = $1 AND active AND password_hash = $2 FOR SHARE",
    ).bind(id_uuid).bind(hash.as_deref()).fetch_optional(&mut *tx).await
    {
        Ok(Some(_)) => {}
        Ok(None) => return invalid(),
        Err(_) => return server_error(),
    }
    let token = match auth::create_session(&mut *tx, &id).await {
        Ok(t) => t,
        Err(e) => {
            tracing::error!("create_session failed: {e:?}");
            return server_error();
        }
    };

    if is_breakglass(&username) {
        tracing::warn!(user = %username, "break-glass admin signed in");
        if sqlx::query(
            "INSERT INTO audit_events (event_type, user_id, resource_type, resource_id, action, ip_address, user_agent)
             VALUES ('auth', $1, 'user', $2, 'auth.breakglass_login', $3, $4)",
        )
        .bind(id_uuid)
        .bind(&id)
        .bind(client_ip(&headers))
        .bind(headers.get(header::USER_AGENT).and_then(|v| v.to_str().ok()).map(|v| v.chars().take(200).collect::<String>()))
        .execute(&mut *tx)
        .await
        .is_err()
        {
            return server_error();
        }
    }
    if tx.commit().await.is_err() {
        return server_error();
    }
    let user = User {
        id,
        username,
        display_name,
        roles_json,
        synthetic,
        active,
        must_change_password: must_change,
    };

    let mut response = ok(session_info(user, &state)).into_response();
    if let Ok(cv) = header::HeaderValue::from_str(&auth::cookie_value(&token, &headers)) {
        response.headers_mut().insert(header::SET_COOKIE, cv);
    }
    response
}

/// Client IP as seen by Caddy. The API listens on loopback only, so the
/// only peer is Caddy, which overwrites X-Forwarded-For with the real client.
fn client_ip(headers: &HeaderMap) -> String {
    headers
        .get("x-forwarded-for")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.split(',').next())
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| "unknown".to_string())
}

/// Safe `Content-Disposition` filename: no quotes, CR/LF, path separators or
/// non-ASCII (prevents header injection), always ending in `.pdf`.
fn safe_pdf_filename(name: &str) -> String {
    let base = name.rsplit(['/', '\\']).next().unwrap_or("");
    let mut cleaned: String = base
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_' | ' '))
        .take(120)
        .collect();
    cleaned = cleaned.trim().trim_start_matches('.').to_string();
    if cleaned.is_empty() {
        cleaned = "document".to_string();
    }
    if !cleaned.to_ascii_lowercase().ends_with(".pdf") {
        cleaned.push_str(".pdf");
    }
    cleaned
}

/// GET /auth/me
pub async fn me(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
) -> Response {
    match current_user(State(state.clone()), headers).await {
        Some(user) => match authorize(&user, "auth.self") {
            Ok(()) => ok(session_info(user, &state)),
            Err(error) => err(error),
        },
        None => err(unauthenticated()),
    }
}

/// POST /auth/logout
pub async fn logout(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
) -> Response {
    // R3-L1: logout is a write like any other; refuse cross-site requests.
    if headers.get("X-Requested-With").and_then(|v| v.to_str().ok()) != Some("kpmpl-web") {
        return err(ApiError::new("FORBIDDEN", "Missing X-Requested-With header.", 403));
    }
    if let Some(token) = auth::extract_token(&headers) {
        if let Some(user) = auth::user_from_token(&state.pool, &token).await {
            if let Err(error) = authorize(&user, "auth.self") {
                return err(error);
            }
        }
        if let Err(error) = auth::revoke_session(&state.pool, &token).await {
            tracing::error!(%error, "Session revocation failed");
            return err(accounting_database_error());
        }
    }
    let mut response = no_content();
    if let Ok(cv) = header::HeaderValue::from_str(&auth::expired_cookie_value(&headers)) {
        response.headers_mut().insert(header::SET_COOKIE, cv);
    }
    response
}

/// POST /auth/change-password
pub async fn change_password(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    ApiJson(input): ApiJson<ChangePasswordInput>,
) -> Response {
    let user = match require_user(State(state.clone()), headers.clone()).await {
        Ok(u) => u,
        Err(r) => return r,
    };
    if let Err(error) = authorize(&user, "auth.self") {
        return err(error);
    }

    // Verify current password — bind id as uuid::Uuid to the UUID column
    let user_id_uuid = match Uuid::parse_str(&user.id) {
        Ok(u) => u,
        Err(_) => return err(ApiError::new("SERVER_ERROR", "Something went wrong. Nothing was saved.", 500)),
    };
    let credentials = sqlx::query_as::<_, (Option<String>, Option<String>)>(
        "SELECT password_salt, password_hash FROM users WHERE id = $1 AND active",
    ).bind(user_id_uuid).fetch_optional(&state.pool).await;
    let (salt, hash) = match credentials {
        Ok(Some((Some(salt), Some(hash)))) => (salt, hash),
        Ok(_) => return err(unauthenticated()),
        Err(_) => return err(accounting_database_error()),
    };
    if !auth::verify_password(&input.current_password, &salt, &hash) {
        let mut fields = HashMap::new();
        fields.insert("currentPassword".to_string(), "Current password is incorrect.".to_string());
        return err(validation("Please check the highlighted fields.", fields));
    }

    // R3-H4 password policy (12-128, 3 classes, no identity, not common).
    if let Err(policy) = kpmpl_domain::check_password_policy(
        &input.new_password,
        Some(&input.current_password),
        &user.username,
        &user.display_name,
    ) {
        return err(accounting_field_error("newPassword", policy.message()));
    }

    // Update password
    let new_salt = uuid::Uuid::now_v7().to_string();
    let new_hash = match auth::hash_password(&input.new_password, &new_salt) {
        Ok(h) => h,
        Err(e) => {
            tracing::error!("hash_password failed: {e:?}");
            return err(ApiError::new("SERVER_ERROR", "Something went wrong. Nothing was saved.", 500));
        }
    };
    let Ok(mut tx) = state.pool.begin().await else { return err(accounting_database_error()) };
    let updated = sqlx::query(
        "UPDATE users SET password_hash = $1, password_salt = $2, must_change_password = false, password_changed_at = NOW(), updated_at = NOW()
         WHERE id = $3 AND active AND password_hash = $4",
    )
    .bind(new_hash).bind(new_salt).bind(user_id_uuid).bind(hash)
    .execute(&mut *tx).await;
    match updated {
        Ok(result) if result.rows_affected() == 1 => {}
        Ok(_) => return err(ApiError::new("CONFLICT", "Your credentials changed. Sign in again.", 409)),
        Err(_) => return err(accounting_database_error()),
    }
    if auth::revoke_all_sessions(&mut *tx, &user.id).await.is_err() {
        return err(accounting_database_error());
    }
    let new_session = match auth::create_session(&mut *tx, &user.id).await {
        Ok(token) => token,
        Err(_) => return err(accounting_database_error()),
    };
    let cookie = match header::HeaderValue::from_str(&auth::cookie_value(&new_session, &headers)) {
        Ok(cookie) => cookie,
        Err(_) => return err(accounting_database_error()),
    };
    if tx.commit().await.is_err() {
        return err(accounting_database_error());
    }
    let mut response = no_content();
    response.headers_mut().insert(header::SET_COOKIE, cookie);
    response
}

// ============================================================================
// RECEIVING (§5.2)
// ============================================================================

/// GET /receiving-visits
pub async fn list_visits(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Query(q): Query<VisitListQuery>,
    Query(query_pairs): Query<Vec<(String, String)>>,
) -> Response {
    let user = match require_user(State(state.clone()), headers).await {
        Ok(user) => user,
        Err(response) => return response,
    };
    if let Err(error) = authorize(&user, "receiving.view") {
        return err(error);
    }

    let statuses: Vec<String> = query_pairs.into_iter()
        .filter(|(key, status)| key == "qcStatus" && !status.is_empty())
        .map(|(_, status)| status)
        .collect();
    let qc_waiting_view = statuses.len() == 2
        && statuses.iter().any(|status| status == "pending")
        && statuses.iter().any(|status| status == "in_progress");
    if let Err(message) = check_visit_list_query(&q, &statuses) {
        return bad_query(message);
    }
    let page = q.page.unwrap_or(1);
    let page_size = q.page_size.unwrap_or(50);
    let offset = (page - 1) * page_size;

    let mut conditions = vec!["1=1".to_string()];
    let mut params: Vec<String> = vec![];
    let mut param_idx: usize = 1;

    if let Some(search) = &q.search {
        let fields = ["official_gate_entry_ref", "vehicle_number", "supplier_display_name"];
        let mut matches: Vec<_> = fields.iter().map(|field| format!(
            "strpos(lower(regexp_replace({field}, '[[:space:]]+', ' ', 'g')), lower(${param_idx})) > 0"
        )).collect();
        // S7-1: plates also match on the normalised key (MH2O QA-9101 finds MH20QA9101).
        matches.push(format!(
            "(kpmpl_plate_key(${param_idx}) <> '' AND strpos(vehicle_number_key, kpmpl_plate_key(${param_idx})) > 0)"
        ));
        conditions.push(format!("({})", matches.join(" OR ")));
        params.push(search.split_whitespace().collect::<Vec<_>>().join(" "));
        param_idx += 1;
    }
    if !statuses.is_empty() {
        let placeholders: Vec<String> = statuses.iter().map(|_| { let p = param_idx; param_idx += 1; format!("${}", p) }).collect();
        conditions.push(format!("qc_status IN ({})", placeholders.join(",")));
        params.extend(statuses);
        if qc_waiting_view {
            conditions.push(format!("NOT (created_by = 'erp_automation' AND qc_status = 'pending'
                AND exit_status = 'on_premises'
                AND COALESCE(arrived_at, created_at) < NOW() - INTERVAL '{WORKLIST_DAYS} days')
                AND NOT (created_by = 'erp_automation' AND qc_status = 'pending' AND exit_status = 'exited')"));
        }
    }
    if let Some(reference) = &q.gate_entry_no {
        conditions.push(format!("kpmpl_gate_entry_key(official_gate_entry_ref) = kpmpl_gate_entry_key(${param_idx})
            AND gate_duplicate_of IS NULL AND voided_at IS NULL"));
        params.push(reference.clone());
        param_idx += 1;
    }
    if let Some(work) = q.gate_work.as_deref() {
        let predicate = match work {
            "needs_tare" => TARE_PENDING_PREDICATE,
            "ready_exit" => EXIT_READY_PREDICATE,
            "waiting_qc" => QC_WAITING_PREDICATE,
            "awaiting_decision" => "qc_status = 'submitted'",
            _ => return err(ApiError::new("VALIDATION_FAILED", "Unknown gate work filter.", 422)),
        };
        conditions.push(format!("({predicate})"));
    }
    if let Some(exit_status) = &q.exit_status {
        conditions.push(format!("exit_status = ${}", param_idx));
        params.push(exit_status.clone());
        param_idx += 1;
    }
    if let Some(grn_status) = &q.grn_status {
        if grn_status == "official_pending" {
            conditions.push(format!("({GRN_PENDING_PREDICATE})"));
        } else {
            conditions.push(format!("grn_status = ${}", param_idx));
            params.push(grn_status.clone());
            param_idx += 1;
        }
    }
    // Trucks that arrived in the last N days, newest arrival first. The arrival time is the
    // truck's own gate time; created_at only says when the row was first seen, which for a
    // bulk import is the same minute for years of trucks.
    let mut order = "created_at DESC".to_string();
    if let Some(days) = q.since_days.filter(|days| *days > 0) {
        conditions.push(format!("COALESCE(arrived_at, created_at) >= ${param_idx}::timestamptz"));
        params.push(ist_window_start(chrono::Utc::now(), days.min(3650)).to_rfc3339());
        param_idx += 1;
        order = "COALESCE(arrived_at, created_at) DESC".to_string();
    }
    // Round 6.2 (check 18 / U2): optional sort from a fixed allow-list (validated in
    // check_visit_list_query, never interpolated from the request). Absent = unchanged order.
    if let Some(sort) = q.sort.as_deref() {
        order = visit_sort_order(sort).to_string();
    }

    let where_clause = conditions.join(" AND ");

    // Count total
    let count_sql = format!("SELECT COUNT(*) FROM receiving_visits WHERE {}", where_clause);
    let mut count_query = sqlx::query_scalar::<_, i64>(&count_sql);
    for p in &params {
        count_query = count_query.bind(p);
    }
    let total: i64 = count_query.fetch_one(&state.pool).await.unwrap_or(0);

    // Fetch page
    let data_sql = format!("SELECT v.*, {GRN_EXCEPTION_CLASS} AS grn_qc_exception
        FROM receiving_visits v WHERE {} ORDER BY {} LIMIT ${} OFFSET ${}", where_clause, order, param_idx, param_idx + 1);
    let mut data_query = sqlx::query(&data_sql);
    for p in &params {
        data_query = data_query.bind(p);
    }
    data_query = data_query.bind(page_size).bind(offset);

    let rows = data_query.fetch_all(&state.pool).await.unwrap_or_default();
    let visits: Vec<ReceivingVisit> = rows.iter().filter_map(|r| row_to_visit(r)).collect();

    ok(Page {
        data: visits,
        page,
        page_size,
        total,
    })
}

/// GET /receiving-visits/{id}
pub async fn get_visit(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Query(params): Query<HashMap<String, String>>,
) -> Response {
    let user = match require_user(State(state.clone()), headers).await {
        Ok(user) => user,
        Err(response) => return response,
    };
    if let Err(error) = authorize(&user, "receiving.view") {
        return err(error);
    }
    let id_uuid = match Uuid::parse_str(&id) {
        Ok(u) => u,
        Err(_) => return err(not_found()),
    };
    let row = match sqlx::query(&format!("SELECT v.*, {GRN_EXCEPTION_CLASS} AS grn_qc_exception, (
        SELECT jsonb_build_object('revision',r.revision,'state',r.state) FROM qc_inspections i
        JOIN qc_revisions r ON r.inspection_id=i.id WHERE i.visit_id=v.id
        ORDER BY r.revision DESC LIMIT 1) AS latest_revision FROM receiving_visits v WHERE id=$1"))
        .bind(id_uuid).fetch_optional(&state.pool).await {
        Ok(row) => row,
        Err(_) => return err(ApiError::new("SERVER_ERROR", "Unable to read the visit.", 500)),
    };
    let revision = row.as_ref().and_then(|r| r.try_get::<Option<serde_json::Value>, _>("latest_revision").ok().flatten());
    match row.and_then(|r| row_to_visit(&r)) {
        Some(mut visit) => {
            if params.get("local").is_some_and(|value| value == "1") {
                let mut response = json!(visit);
                response["latestQcRevision"] = json!(revision);
                return ok(response);
            }
            // Zero-typing prefill: every screen from the Gate to the QC decision reads its
            // values from here instead of asking a person to type or copy them.
            // DataMan is read within a fixed time (PREFILL_BUDGET in erp.rs): a truck's screen
            // opens with what the app holds even when DataMan is slow at that moment.
            let doc_roles = authorize(&user, "docs.prepare").is_ok();
            let (prefill, invoice) = tokio::join!(
                async {
                    #[cfg(test)]
                    if state.test_gate_prefills.get(&visit.official_gate_entry_ref).is_some_and(|value| value.is_null()) {
                        return json!({"status": "not_found", "data": null});
                    }
                    match &state.erp {
                        Some(erp) if authorize(&user, "erp.visit.sources").is_ok() => {
                            match tokio::time::timeout(PREFILL_LIMIT, erp.gate_prefill(&visit.official_gate_entry_ref)).await {
                                Ok(Ok(Some(data))) => json!({"status": "available", "data": data}),
                                Ok(Ok(None)) => json!({"status": "not_found", "data": null}),
                                Ok(Err(error)) => {
                                    tracing::warn!(%error, "DataMan prefill unavailable");
                                    json!({"status": "unavailable", "data": null})
                                }
                                Err(_) => {
                                    tracing::warn!("DataMan prefill timed out");
                                    json!({"status": "unavailable", "data": null})
                                }
                            }
                        }
                        _ => json!({"status": "unavailable", "data": null}),
                    }
                },
                // The supplier invoice DataMan has linked to this gate entry (document roles).
                async {
                    match &state.erp {
                        Some(erp) if doc_roles => {
                            match tokio::time::timeout(PREFILL_LIMIT, erp.purchase_bills_for_gate(&visit.official_gate_entry_ref)).await {
                                Ok(Ok(bills)) if bills.len() == 1 && bills[0]["invoice"].as_str().is_some_and(|value| !value.trim().is_empty()) => {
                                    Some(json!({
                                        "docId": bills[0]["docId"],
                                        "number": bills[0]["invoice"],
                                    }))
                                }
                                Ok(Ok(_)) => None,
                                Ok(Err(error)) => { tracing::warn!(%error, "DataMan invoice prefill unavailable"); None }
                                Err(_) => { tracing::warn!("DataMan invoice prefill timed out"); None }
                            }
                        }
                        _ => None,
                    }
                },
            );
            // DataMan is the source of truth: whatever it holds for this gate entry is shown,
            // for every role and every screen. Values DataMan does not hold yet keep what the
            // app has (a manual override with its reason, or empty).
            if prefill["status"] == "available" {
                live_receiving_fields(&mut visit, &prefill["data"]);
            }
            // Every lab test DataMan links to this gate entry, read together with the prefill.
            let lab_records = authorize(&user, "erp.visit.lab").is_ok()
                .then(|| prefill["data"]["labRecords"].as_array().cloned().unwrap_or_default());
            let data_man_status = prefill["status"].clone();
            let mut response = json!(visit);
            response["latestQcRevision"] = json!(revision);
            response["dataMan"] = prefill;
            if let Some(invoice) = invoice { response["dataManInvoice"] = invoice; }
            if let Some(records) = lab_records {
                response["dataManLab"] = json!({
                    "status": if data_man_status == "available" { "available" } else { "unavailable" },
                    "records": records,
                });
            }
            ok(response)
        }
        None => err(not_found()),
    }
}

/// Outer safety net for `gate_prefill`, which keeps its own (shorter) budget.
const PREFILL_LIMIT: Duration = Duration::from_secs(10);

/// GET /erp/gate-entries/recent — DataMan gate entries for the zero-typing "New truck" picker.
/// Each row says whether the app already holds it and whether the Gate has confirmed it.
pub async fn erp_recent_gate_entries(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
) -> Response {
    let user = match require_user(State(state.clone()), headers).await {
        Ok(user) => user,
        Err(response) => return response,
    };
    if let Err(error) = authorize(&user, "erp.gate.recent") {
        return err(error);
    }
    let Some(erp) = &state.erp else {
        return err(ApiError::new("ERP_UNAVAILABLE", "DataMan is unavailable.", 503));
    };
    let mut entries = match within_limit(erp.recent_gate_entries()).await {
        Ok(rows) => rows,
        Err(error) => {
            tracing::warn!(%error, "DataMan recent gate entries failed");
            return err(ApiError::new("ERP_UNAVAILABLE", "DataMan could not load the gate entries.", 503));
        }
    };
    let refs: Vec<String> = entries.iter().filter_map(|e| e["docId"].as_str().map(str::to_string)).collect();
    let local = sqlx::query(
        r#"SELECT v.id, incoming.reference AS official_gate_entry_ref,
                  EXISTS (SELECT 1 FROM timeline_events t WHERE t.visit_id = v.id AND t.action IN ('created', 'gate_confirmed') AND t.source = 'app') AS confirmed
           FROM unnest($1::text[]) AS incoming(reference)
           JOIN receiving_visits v ON kpmpl_gate_entry_key(v.official_gate_entry_ref) = kpmpl_gate_entry_key(incoming.reference)
           WHERE v.voided_at IS NULL AND v.gate_duplicate_of IS NULL"#,
    )
    .bind(&refs)
    .fetch_all(&state.pool)
    .await;
    let local = match local {
        Ok(rows) => rows,
        Err(_) => return err(accounting_database_error()),
    };
    let mut by_ref: HashMap<String, (String, bool)> = HashMap::new();
    for row in &local {
        let (Ok(id), Ok(r)) = (row.try_get::<Uuid, _>("id"), row.try_get::<String, _>("official_gate_entry_ref")) else { continue };
        by_ref.insert(r, (id.to_string(), row.try_get::<bool, _>("confirmed").unwrap_or(false)));
    }
    for entry in entries.iter_mut() {
        let key = entry["docId"].as_str().unwrap_or_default().to_string();
        let (visit_id, confirmed) = by_ref.get(&key).cloned().map(|(i, c)| (Some(i), c)).unwrap_or((None, false));
        entry["visitId"] = json!(visit_id);
        entry["gateConfirmed"] = json!(confirmed);
    }
    ok(entries)
}

/// GET /erp/prefill/gate/{doc_id} — every value the Gate needs for one DataMan gate entry.
pub async fn erp_gate_prefill(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Path(doc_id): Path<String>,
) -> Response {
    let user = match require_user(State(state.clone()), headers).await {
        Ok(user) => user,
        Err(response) => return response,
    };
    if let Err(error) = authorize(&user, "erp.gate.prefill") {
        return err(error);
    }
    let Some(erp) = &state.erp else {
        return err(ApiError::new("ERP_UNAVAILABLE", "DataMan is unavailable.", 503));
    };
    // `gate_prefill` keeps its own time budget; this is only the outer net, so the picker
    // always gets an answer well before the browser gives up on the request.
    match tokio::time::timeout(PREFILL_LIMIT, erp.gate_prefill(&doc_id)).await {
        Ok(Ok(Some(data))) => ok(data),
        Ok(Ok(None)) => err(ApiError::new("ERP_NOT_FOUND", "This gate entry is not in DataMan.", 404)),
        Ok(Err(error)) => {
            tracing::warn!(%error, "DataMan gate prefill failed");
            err(ApiError::new("ERP_UNAVAILABLE", "DataMan could not load this gate entry.", 503))
        }
        Err(_) => {
            tracing::warn!("DataMan gate prefill timed out");
            err(ApiError::new("ERP_UNAVAILABLE", "DataMan could not load this gate entry in time. Pick the truck again.", 503))
        }
    }
}

fn live_receiving_fields(visit: &mut ReceivingVisit, dm: &serde_json::Value) {
    fn value(field: &serde_json::Value) -> Option<String> {
        field.as_str().map(str::trim).filter(|field| !field.is_empty()).map(str::to_owned)
    }
    if !visit.plate_override {
        if let Some(vehicle) = value(&dm["entry"]["vehicle"]) { visit.vehicle_number = kpmpl_domain::plate_key(&vehicle); }
    }
    // Supplier name from the party master; the party code only if the master has no name.
    if let Some(supplier) = value(&dm["entry"]["supplier"]) {
        let code = value(&dm["entry"]["partyCode"]).unwrap_or_default();
        if supplier != code || visit.supplier_display_name.trim().is_empty() {
            visit.supplier_display_name = supplier;
        }
    }
    if let Some(material) = value(&dm["material"]) { visit.material_display_name = material; }
    if let Some(at) = value(&dm["entry"]["arrivedAt"]) { visit.arrived_at = Some(at); }
    if let Some(po) = value(&dm["purchaseOrder"]) { visit.po_ref = Some(po); }
    if let Some(challan) = value(&dm["challan"]["challan"]) { visit.challan_ref = Some(challan); }
    // Weights arrive in kg (converted from DataMan tonnes in the ERP layer).
    if let Some(gross) = value(&dm["weighment"]["gross"]).and_then(|g| receiving_weight(&g)) { visit.gross_weight = Some(gross); }
    if let Some(tare) = value(&dm["weighment"]["tare"]).and_then(|t| receiving_weight(&t)) { visit.tare_weight = Some(tare); }
    // The DataMan GRN prefill is shown separately until the reference is saved or synced.
    if visit.physical_exit_at.is_none() {
        if let Some(exit) = value(&dm["entry"]["exitedAt"]) { visit.physical_exit_at = Some(exit); }
    }
    // Gate remark (GateInOut.Remark) shows when the app has no note of its own; the sync
    // placeholder is not a note. A note written in the app (manual-override reason) stays.
    if let Some(remark) = value(&dm["entry"]["remark"]) {
        let no_note = visit.notes.as_deref()
            .map(|note| note.trim().is_empty() || note.starts_with("Auto-populated from DataMan"))
            .unwrap_or(true);
        if no_note { visit.notes = Some(remark); }
    }
}

/// POST /receiving-visits
pub async fn create_visit(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    ApiJson(input): ApiJson<CreateReceivingVisitInput>,
) -> Response {
    let user = match require_user(State(state.clone()), headers.clone()).await {
        Ok(u) => u,
        Err(r) => return r,
    };
    if let Err(error) = authorize(&user, "receiving.create") {
        return err(error);
    }
    use sha2::{Digest, Sha256};

    let (path, key) = match check_write_headers(&Method::POST, &headers) {
        Ok((path, Some(key))) if !key.trim().is_empty() && key.len() <= 200 => (path, key),
        Ok(_) => return err(accounting_field_error("idempotencyKey", "Provide a valid Idempotency-Key.")),
        Err(error) => return err(error),
    };
    let user_id = match Uuid::parse_str(&user.id) {
        Ok(id) => id,
        Err(_) => return err(accounting_database_error()),
    };
    let fingerprint = match serde_json::to_vec(&input) {
        Ok(bytes) => format!("{:x}", Sha256::digest(bytes)),
        Err(_) => return err(accounting_database_error()),
    };
    let replay = |status: i32, body: String, stored: Option<String>| {
        if stored.as_deref() == Some(fingerprint.as_str()) {
            replay_idempotent_response(status as u16, &body)
        } else {
            err(ApiError::new("IDEMPOTENCY_KEY_REUSED", "This Idempotency-Key was already used for a different request. Use a new key.", 422))
        }
    };
    const READ_REPLAY: &str = "SELECT response_status, response_body, request_fingerprint
         FROM idempotency_records WHERE user_id = $1 AND method = 'POST' AND path = $2 AND key = $3";
    match sqlx::query_as::<_, (i32, String, Option<String>)>(READ_REPLAY)
        .bind(user_id).bind(&path).bind(&key).fetch_optional(&state.pool).await
    {
        Ok(Some((status, body, stored))) => return replay(status, body, stored),
        Ok(None) => {}
        Err(_) => return err(accounting_database_error()),
    }

    let mut input = input;
    let supplier_override_reason = match input.supplier_override_reason.as_deref().map(str::trim).filter(|reason| !reason.is_empty()) {
        None => None,
        Some(reason) => match clean_text(reason, 10, 300, false) {
            Ok(reason) => Some(reason),
            Err(message) => return err(accounting_field_error("supplierOverrideReason", &message)),
        },
    };
    if !valid_gate_text(&input.official_gate_entry_ref, 120)
        || input.official_gate_entry_ref != input.official_gate_entry_ref.trim()
    {
        return err(accounting_field_error("officialGateEntryRef", "Enter the Gate Entry No. as shown in DataMan."));
    }
    // Zero typing: when DataMan holds this gate entry its values win over anything sent.
    // R4-G6: a DataMan gate entry is only confirmed after a successful read-only DataMan
    // check; if DataMan can't be read the write is refused (503), never saved unchecked.
    // R8-2: "DH0Gate ..." (zero for O, 1 for I) is never a DataMan number: refuse it
    // instead of saving it as a manual entry that skips the DataMan check.
    if crate::dataman_checks::is_dataman_lookalike(&input.official_gate_entry_ref) {
        return err(crate::dataman_checks::lookalike_error("officialGateEntryRef"));
    }
    let gate_lookup = dataman_gate_prefill(&state, &input.official_gate_entry_ref).await;
    let checked = match crate::dataman_checks::gate_entry_check(&input.official_gate_entry_ref, gate_lookup) {
        Ok(found) => found,
        Err(error) => return err(error),
    };
    let checked_from_dataman = checked.is_some();
    let source_vehicle = checked.as_ref().and_then(|dm| dm["entry"]["vehicle"].as_str())
        .map(kpmpl_domain::plate_key);
    let source_exit_at = checked.as_ref().and_then(|dm| dm["entry"]["exitedAt"].as_str())
        .and_then(|value| chrono::DateTime::parse_from_rfc3339(value).ok())
        .map(|time| time.with_timezone(&chrono::Utc));
    let verified_history_cutoff = checked.as_ref().and_then(|dm| {
        let source_plate = dm["entry"]["vehicle"].as_str()?;
        if kpmpl_domain::plate_key(source_plate) != kpmpl_domain::plate_key(&input.vehicle_number) {
            return None;
        }
        chrono::DateTime::parse_from_rfc3339(dm["entry"]["arrivedAt"].as_str()?)
            .ok().map(|time| time.with_timezone(&chrono::Utc))
    });
    let mut dataman_supplier_original = None;
    {
        if let Some(dm) = checked {
            let text = |v: &serde_json::Value| v.as_str().map(str::trim).filter(|x| !x.is_empty()).map(str::to_string);
            dataman_supplier_original = text(&dm["entry"]["supplier"]).or_else(|| text(&dm["entry"]["partyCode"]));
            // U11: a typed plate with a valid override reason wins over DataMan's.
            let plate_override = match input.vehicle_override_reason.as_deref().map(str::trim).filter(|r| !r.is_empty()) {
                None => false,
                Some(reason) => match clean_text(reason, 10, 300, false) {
                    Ok(_) if !input.vehicle_number.trim().is_empty() => true,
                    Ok(_) => return err(accounting_field_error("vehicleNumber", "Enter the corrected vehicle number.")),
                    Err(message) => return err(accounting_field_error("vehicleOverrideReason", &message)),
                },
            };
            if !plate_override {
                if let Some(v) = text(&dm["entry"]["vehicle"]) { input.vehicle_number = v; }
            }
            if supplier_override_reason.is_none() {
                if let Some(v) = dataman_supplier_original.clone() { input.supplier_display_name = v; }
            }
            if let Some(v) = text(&dm["material"]) { input.material_display_name = v; }
            if let Some(v) = text(&dm["challan"]["challan"]) { input.challan_ref = Some(v); }
            if let Some(v) = text(&dm["purchaseOrder"]) { input.po_ref = Some(v); }
            if let Some(v) = text(&dm["entry"]["arrivedAt"]) { input.arrived_at = Some(v); }
            if let Some(v) = text(&dm["weighment"]["gross"]) { input.gross_weight = Quantity { value: v, unit: "kg".to_string() }; }
            if input.notes.is_none() { input.notes = text(&dm["entry"]["remark"]); }
        }
    }
    let raw_vehicle = input.vehicle_number.trim();
    let normalized_vehicle = kpmpl_domain::plate_key(raw_vehicle);
    let vehicle = normalized_vehicle.as_str();
    if !valid_gate_text(raw_vehicle, 32)
        || !raw_vehicle.bytes().all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, b' ' | b'-' | b'/'))
        || !vehicle.bytes().any(|ch| ch.is_ascii_alphanumeric())
    {
        return err(ApiError::new("INVALID_PLATE", PLATE_FORMAT_MESSAGE, 422).with_fields(HashMap::from([("vehicleNumber".into(), PLATE_FORMAT_MESSAGE.into())])));
    }
    for (field, value) in [
        ("supplierDisplayName", &input.supplier_display_name),
        ("materialDisplayName", &input.material_display_name),
    ] {
        if !valid_gate_text(value, 200) {
            return err(accounting_field_error(field, "Enter a name of up to 200 characters."));
        }
    }
    let from_dataman = checked_from_dataman;
    if supplier_override_reason.is_some() && !from_dataman {
        return err(accounting_field_error("supplierOverrideReason", "A supplier override reason is only valid for a DataMan gate entry."));
    }
    // V-4: notes up to 1,000 characters, no hidden characters.
    if let Some(notes) = input.notes.as_deref() {
        if notes.trim().is_empty() {
            input.notes = None;
        } else {
            match clean_text(notes, 1, 1000, false) {
                Ok(v) => input.notes = Some(v),
                Err(message) => return err(accounting_field_error("notes", &message)),
            }
        }
    }
    if !from_dataman {
        // V-4 / U12: manual entries pick supplier and material from the known list.
        for (field, kind, value, label) in [
            ("supplierDisplayName", "supplier", input.supplier_display_name.clone(), "supplier"),
            ("materialDisplayName", "material", input.material_display_name.clone(), "material"),
        ] {
            match known_master_value(&state.pool, kind, &value).await {
                Ok(true) => {}
                Ok(false) => return err(ApiError::new(
                    "UNKNOWN_MASTER",
                    &format!("Pick the {label} from the list. A new {label} must first be added by Admin."),
                    422,
                ).with_fields(HashMap::from([(field.to_string(), format!("Unknown {label}. Pick one from the list."))]))),
                Err(e) => return err(e),
            }
        }
        if supplier_override_reason.is_some() {
            match known_master_value(&state.pool, "supplier", &input.supplier_display_name).await {
                Ok(true) => {}
                Ok(false) => return err(ApiError::new(
                    "UNKNOWN_MASTER",
                    "Pick the supplier from the approved list.",
                    422,
                ).with_fields(HashMap::from([("supplierDisplayName".to_string(), "Pick the supplier from the approved list.".to_string())]))),
                Err(error) => return err(error),
            }
        }
        // V-4: a manual entry needs a reason (why it is not in DataMan).
        if input.notes.as_deref().map_or(true, |n| n.chars().count() < 10) {
            return err(accounting_field_error("notes", "This truck is not in DataMan. Enter the reason for a manual entry (at least 10 characters)."));
        }
    }
    // Round 10 R10-1: a typed plate (manual entry, or a DataMan plate corrected at the gate)
    // must be in an Indian format unless a supervisor accepts it with a reason. A plate read
    // from DataMan is saved as DataMan holds it.
    let plate_format_override = if source_vehicle.as_deref() == Some(vehicle) {
        None
    } else {
        match check_plate_format(&user, vehicle, input.plate_format_override_reason.as_deref(), true) {
            Ok(used) => used,
            Err(error) => return err(error),
        }
    };
    let now = chrono::Utc::now();
    let arrived_at = match input.arrived_at.as_deref() {
        None => None,
        Some(value) => match chrono::DateTime::parse_from_rfc3339(value).map(|dt| dt.with_timezone(&chrono::Utc)) {
            // V-4: manual entries must have arrived within the last 7 days.
            Ok(date) if !from_dataman && date < now - chrono::Duration::days(7) =>
                return err(accounting_field_error("arrivedAt", "The arrival time must be within the last 7 days.")),
            Ok(date) if date <= now + chrono::Duration::minutes(10) => Some(date),
            Ok(_) => return err(accounting_field_error("arrivedAt", "Arrival time cannot be more than 10 minutes in the future.")),
            Err(_) => return err(accounting_field_error("arrivedAt", "Enter a valid arrival time.")),
        },
    };
    if input.gross_weight.unit != "kg" {
        return err(accounting_field_error("grossWeight", "Enter loaded weight in kg."));
    }
    let gross = match parse_positive_weight(&input.gross_weight.value, "grossWeight", "Loaded truck weight") {
        Ok(weight) => weight.to_kg_string(),
        Err(error) => return err(error),
    };

    let mut tx = match state.pool.begin().await {
        Ok(tx) => tx,
        Err(_) => return err(accounting_database_error()),
    };
    // Serialize retries by caller and key without holding a transaction during the DataMan read.
    let lock_key = format!("receiving-create:{user_id}:{path}:{key}");
    if sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, 0))")
        .bind(&lock_key).execute(&mut *tx).await.is_err()
    {
        return err(accounting_database_error());
    }
    match sqlx::query_as::<_, (i32, String, Option<String>)>(READ_REPLAY)
        .bind(user_id).bind(&path).bind(&key).fetch_optional(&mut *tx).await
    {
        Ok(Some((status, body, stored))) => return replay(status, body, stored),
        Ok(None) => {}
        Err(_) => return err(accounting_database_error()),
    }

    if sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended('receiving-gate:' || kpmpl_gate_entry_key($1), 0))")
        .bind(&input.official_gate_entry_ref).execute(&mut *tx).await.is_err()
    {
        return err(accounting_database_error());
    }
    let existing_id = match sqlx::query_scalar::<_, Uuid>(EXISTING_GATE_VISIT)
        .bind(&input.official_gate_entry_ref).fetch_optional(&mut *tx).await
    {
        Ok(id) => id,
        Err(_) => return err(accounting_database_error()),
    };
    if let Some(id) = existing_id {
        let confirmed = sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS (SELECT 1 FROM timeline_events WHERE visit_id = $1
             AND action IN ('created', 'gate_confirmed') AND source = 'app')",
        ).bind(id).fetch_one(&mut *tx).await;
        match confirmed {
            Ok(false) if checked_from_dataman => {}
            Ok(_) => return err(duplicate_gate_entry(id)),
            Err(_) => return err(accounting_database_error()),
        }
    }

    // S7-1: one open visit per normalised plate unless a supervisor overrides with a reason.
    let plate_override = if source_exit_at.is_some() {
        None
    } else {
        match check_open_plate(
            &mut tx, &user, vehicle, OpenPlateCheck {
                exclude_id: None,
                exclude_gate_ref: &input.official_gate_entry_ref,
                override_reason: input.duplicate_override_reason.as_deref(),
                verified_history_cutoff,
            },
        ).await {
            Ok(used) => used,
            Err(error) => return err(error),
        }
    };

    if from_dataman {
        let discovery = if supplier_override_reason.is_some() {
            sqlx::query("INSERT INTO master_items(kind,value,source) VALUES ('material',$1,'dataman') ON CONFLICT DO NOTHING")
                .bind(input.material_display_name.trim()).execute(&mut *tx).await
        } else {
            sqlx::query("INSERT INTO master_items(kind,value,source)
                VALUES ('supplier',$1,'dataman'),('material',$2,'dataman') ON CONFLICT DO NOTHING")
                .bind(input.supplier_display_name.trim()).bind(input.material_display_name.trim())
                .execute(&mut *tx).await
        };
        if discovery.is_err() { return err(accounting_database_error()); }
    }

    // The unique constraint is the final guard against a concurrent visit insert.
    let new_id = existing_id.unwrap_or_else(Uuid::now_v7);
    let write_sql = if existing_id.is_some() {
        "UPDATE receiving_visits SET official_gate_entry_ref = $2, vehicle_number = $3,
         supplier_display_name = $4, material_display_name = $5, challan_ref = $6,
         po_ref = $7, arrived_at = $8, gross_weight_value = $9, gross_weight_unit = 'kg',
         notes = $10, created_by = $11, updated_at = now(), version = version + 1,
         physical_exit_at = COALESCE(physical_exit_at, $12),
         exit_status = CASE WHEN COALESCE(physical_exit_at, $12) IS NOT NULL THEN 'exited' ELSE exit_status END
         WHERE id = $1 AND voided_at IS NULL AND gate_duplicate_of IS NULL RETURNING *"
    } else {
        "INSERT INTO receiving_visits (
            id, official_gate_entry_ref, vehicle_number, supplier_display_name, material_display_name,
            challan_ref, po_ref, arrived_at, gross_weight_value, gross_weight_unit, notes, created_by,
            physical_exit_at, exit_status
         ) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, 'kg', $10, $11, $12,
                   CASE WHEN $12::timestamptz IS NOT NULL THEN 'exited' ELSE 'on_premises' END)
         ON CONFLICT DO NOTHING RETURNING *"
    };
    let result = sqlx::query(write_sql)
    .bind(new_id).bind(&input.official_gate_entry_ref).bind(vehicle)
    .bind(input.supplier_display_name.trim()).bind(input.material_display_name.trim())
    .bind(&input.challan_ref).bind(&input.po_ref).bind(arrived_at).bind(&gross)
    .bind(&input.notes).bind(&user.id).bind(source_exit_at).fetch_optional(&mut *tx).await;
    let row = match result {
        Ok(Some(row)) => row,
        Ok(None) => {
            let existing = sqlx::query_scalar::<_, Uuid>(EXISTING_GATE_VISIT)
                .bind(&input.official_gate_entry_ref).fetch_optional(&mut *tx).await;
            return match existing {
                Ok(Some(id)) => err(duplicate_gate_entry(id)),
                _ => err(accounting_database_error()),
            };
        }
        Err(error) => {
            tracing::error!(%error, "Gate entry could not be recorded");
            return err(accounting_database_error());
        }
    };
    let id = row.get::<Uuid, _>("id");
    let action = if existing_id.is_some() { "gate_confirmed" } else { "created" };
    if let Err(error) = add_timeline_event_tx(&mut tx, Some(&id), None, &user.display_name, action, None, "app").await {
        tracing::error!(%error, "Gate entry timeline could not be recorded");
        return err(accounting_database_error());
    }
    if let Some(used) = &plate_override {
        if let Err(error) = record_open_plate_override(&mut tx, &user, &headers, id, vehicle, used).await {
            return err(error);
        }
    }
    if let Some(reason) = &plate_format_override {
        if let Err(error) = record_plate_format_override(&mut tx, &user, &headers, id, None, vehicle, reason).await {
            return err(error);
        }
    }
    if let Some(reason) = &supplier_override_reason {
        let detail = format!(
            "DataMan supplier {} corrected to {}. Reason: {}",
            dataman_supplier_original.as_deref().unwrap_or("not provided"),
            input.supplier_display_name.trim(),
            reason,
        );
        if let Err(error) = add_timeline_event_tx(&mut tx, Some(&id), None, &user.display_name, "supplier_overridden", Some(&detail), "app").await {
            tracing::error!(%error, "Supplier override timeline could not be recorded");
            return err(accounting_database_error());
        }
    }
    let Some(mut visit) = row_to_visit(&row) else { return err(accounting_database_error()) };
    visit.grn_qc_exception = match sqlx::query_scalar::<_, Option<String>>(
        &format!("SELECT {GRN_EXCEPTION_CLASS} FROM receiving_visits v WHERE v.id=$1"),
    ).bind(id).fetch_one(&mut *tx).await {
        Ok(class) => class,
        Err(_) => return err(accounting_database_error()),
    };
    visit.plate_override = plate_format_override.is_some();
    visit.plate_override_needs_review = visit.plate_override;
    visit.plate_override_requested_by = visit.plate_override.then(|| user.id.clone());
    let Ok(body) = serde_json::to_string(&DataEnvelope { data: visit }) else { return err(accounting_database_error()) };
    if sqlx::query(
        "INSERT INTO idempotency_records (id, user_id, method, path, key, response_status, response_body, request_fingerprint)
         VALUES ($1, $2, 'POST', $3, $4, 201, $5, $6)",
    ).bind(Uuid::now_v7()).bind(user_id).bind(&path).bind(&key).bind(&body).bind(fingerprint)
        .execute(&mut *tx).await.is_err() || tx.commit().await.is_err()
    {
        return err(accounting_database_error());
    }
    replay_idempotent_response(201, &body)
}

const EXISTING_GATE_VISIT: &str = "SELECT id FROM receiving_visits
    WHERE kpmpl_gate_entry_key(official_gate_entry_ref) = kpmpl_gate_entry_key($1)
      AND gate_duplicate_of IS NULL AND voided_at IS NULL";

fn duplicate_gate_entry(id: Uuid) -> ApiError {
    ApiError::new("DUPLICATE_GATE_ENTRY", "This gate entry is already in the register.", 409)
        .with_meta(json!({ "existingId": id }))
}

fn valid_gate_text(value: &str, max: usize) -> bool {
    // V-4: bidi overrides (RTL tricks) are refused along with control characters.
    !value.trim().is_empty() && value.chars().count() <= max
        && !value.chars().any(|ch| ch.is_control() || is_unsafe_char(ch) || matches!(ch, '<' | '>'))
}

/// S7-1: roles that may record a second open visit for the same vehicle, with a reason. Only
/// `gate_doc_authority` can create visits and `admin` can correct them, so the role matrix is
/// unchanged: this narrows who may override, it grants nothing new.
pub(crate) const PLATE_OVERRIDE_ROLES: [&str; 2] = ["gate_doc_authority", "admin"];

fn can_override_open_plate(user: &User) -> bool {
    user.roles().iter().any(|role| PLATE_OVERRIDE_ROLES.contains(&role.as_str()))
}

/// Unworked imports with missing exits can be reconciled when DataMan verifies a later
/// arrival. Confirmed or worked visits keep the open-vehicle protection.
const OPEN_PLATE_SQL: &str = "SELECT v.id, v.official_gate_entry_ref, v.vehicle_number,
      COALESCE(v.arrived_at < $4::timestamptz AND v.created_by = 'erp_automation'
        AND v.qc_status = 'pending'
        AND NOT EXISTS (SELECT 1 FROM timeline_events t WHERE t.visit_id = v.id AND t.source = 'app')
        AND NOT EXISTS (SELECT 1 FROM qc_inspections q WHERE q.visit_id = v.id)
        AND NOT EXISTS (SELECT 1 FROM package_visits p WHERE p.visit_id = v.id), false) AS history_only
    FROM receiving_visits v
    WHERE vehicle_number_key = $1 AND exit_status = 'on_premises'
      AND physical_exit_at IS NULL AND voided_at IS NULL AND gate_duplicate_of IS NULL
      AND ($2::uuid IS NULL OR id <> $2) AND official_gate_entry_ref <> $3
      AND NOT (created_by = 'erp_automation' AND qc_status = 'pending'
               AND COALESCE(arrived_at, created_at) < NOW() - INTERVAL '7 days'
               AND NOT EXISTS (SELECT 1 FROM timeline_events t WHERE t.visit_id = v.id AND t.source = 'app')
               AND NOT EXISTS (SELECT 1 FROM qc_inspections q WHERE q.visit_id = v.id)
               AND NOT EXISTS (SELECT 1 FROM package_visits p WHERE p.visit_id = v.id))
    ORDER BY COALESCE(arrived_at, created_at), id";

/// A supervisor override of the one-open-visit-per-plate rule, to be audit-logged.
pub(crate) struct OpenPlateOverride {
    reason: String,
    other_id: Uuid,
    other_gate_ref: String,
}

struct OpenPlateCheck<'a> {
    exclude_id: Option<Uuid>,
    exclude_gate_ref: &'a str,
    override_reason: Option<&'a str>,
    verified_history_cutoff: Option<chrono::DateTime<chrono::Utc>>,
}

/// S7-1: refuse a second open visit for the same normalised plate (409) unless a supervisor
/// role gives a reason of 10-300 characters. Serialised per plate with an advisory lock.
/// `exclude_id` is the visit being corrected; `exclude_gate_ref` the DataMan visit being confirmed.
async fn check_open_plate(
    tx: &mut sqlx::PgConnection,
    user: &User,
    vehicle: &str,
    check: OpenPlateCheck<'_>,
) -> Result<Option<OpenPlateOverride>, ApiError> {
    let OpenPlateCheck { exclude_id, exclude_gate_ref, override_reason, verified_history_cutoff } = check;
    let key = kpmpl_domain::plate_key(vehicle);
    if key.is_empty() {
        return Ok(None);
    }
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, 0))")
        .bind(format!("open-plate:{key}")).execute(&mut *tx).await
        .map_err(|_| accounting_database_error())?;
    let conflicts = sqlx::query_as::<_, (Uuid, String, String, bool)>(OPEN_PLATE_SQL)
        .bind(&key).bind(exclude_id).bind(exclude_gate_ref).bind(verified_history_cutoff)
        .fetch_all(&mut *tx).await
        .map_err(|_| accounting_database_error())?;
    let mut other = None;
    for (id, reference, plate, history_only) in conflicts {
        if history_only {
            let detail = format!(
                "Imported visit {reference} for {plate} has no recorded exit. A later DataMan entry {exclude_gate_ref} was verified for New Receiving. Verify the earlier visit against gate records."
            );
            sqlx::query("INSERT INTO erp_reconciliation_queue
                (table_name, erp_ref, local_ref, discrepancy_type, discrepancy_detail)
                SELECT 'GateInOut', $1, $2, 'missing_exit', $3
                WHERE NOT EXISTS (SELECT 1 FROM erp_reconciliation_queue
                    WHERE table_name='GateInOut' AND erp_ref=$1
                    AND discrepancy_type='missing_exit' AND status='open')")
                .bind(&reference).bind(id.to_string()).bind(detail)
                .execute(&mut *tx).await.map_err(|_| accounting_database_error())?;
        } else if other.is_none() {
            other = Some((id, reference, plate));
        }
    }
    let Some((other_id, other_gate_ref, other_vehicle)) = other else { return Ok(None) };
    let can_override = can_override_open_plate(user);
    match override_reason.map(str::trim).filter(|reason| !reason.is_empty()) {
        Some(reason) if can_override => match clean_text(reason, 10, 300, false) {
            Ok(reason) => Ok(Some(OpenPlateOverride { reason, other_id, other_gate_ref })),
            Err(message) => Err(accounting_field_error("duplicateOverrideReason", &message)),
        },
        _ => {
            let next = if can_override {
                "Verify the earlier visit against the gate records, or enter a reason (at least 10 characters) to allow a second entry."
            } else {
                "Ask the Gate Operator + Document Authority to reconcile the earlier visit or allow a second entry with a reason."
            };
            Err(ApiError::new(
                "VEHICLE_ALREADY_INSIDE",
                &format!("Vehicle {other_vehicle} has an earlier open visit in KPMPL (Gate Entry No. {other_gate_ref}) with no recorded exit. {next}"),
                409,
            ).with_meta(json!({
                "existingId": other_id,
                "existingGateEntryRef": other_gate_ref,
                "existingVehicleNumber": other_vehicle,
                "vehicleKey": key,
                "canOverride": can_override,
            })))
        }
    }
}

/// S7-1: write the supervisor override to the visit timeline and the audit log.
async fn record_open_plate_override(
    tx: &mut sqlx::PgConnection,
    user: &User,
    headers: &HeaderMap,
    visit_id: Uuid,
    vehicle: &str,
    used: &OpenPlateOverride,
) -> Result<(), ApiError> {
    let detail = format!(
        "Second open visit for {vehicle} allowed (already inside: Gate Entry No. {}). Reason: {}",
        used.other_gate_ref, used.reason
    );
    add_timeline_event_tx(&mut *tx, Some(&visit_id), None, &user.display_name, "open_plate_override", Some(&detail), "app")
        .await.map_err(|_| accounting_database_error())?;
    let new_state = json!({
        "vehicleNumber": vehicle,
        "vehicleKey": kpmpl_domain::plate_key(vehicle),
        "otherVisitId": used.other_id,
        "otherGateEntryRef": used.other_gate_ref,
        "reason": used.reason,
    }).to_string();
    sqlx::query(
        "INSERT INTO audit_events (event_type, user_id, resource_type, resource_id, action, new_state, ip_address, user_agent)
         VALUES ('receiving', $1, 'receiving_visit', $2, 'receiving.open_plate_override', $3, $4, $5)",
    )
    .bind(Uuid::parse_str(&user.id).ok())
    .bind(visit_id.to_string())
    .bind(new_state)
    .bind(client_ip(headers))
    .bind(headers.get(header::USER_AGENT).and_then(|v| v.to_str().ok()).map(|v| v.chars().take(200).collect::<String>()))
    .execute(&mut *tx).await
    .map_err(|_| accounting_database_error())?;
    Ok(())
}

/// Round 10 R10-1: the format refusal, with an example.
const PLATE_FORMAT_MESSAGE: &str = "Enter the vehicle number in Indian format: state code, 2-digit RTO number, 1-3 letters and 4 digits, for example MH20AB1234, or a BH-series number such as 22BH1234AB.";

/// Round 10 R10-1: a typed vehicle number must be an Indian plate (standard or BH series,
/// checked on the S7-1 normalised key). For an odd plate (army, temporary, foreign) the same
/// supervisor roles as the S7-1 duplicate override (`PLATE_OVERRIDE_ROLES`) may accept it with
/// a reason of 10-300 characters. No reason -> 422; a reason from any other role -> 403.
/// `Ok(Some(reason))` means the override was used and must be audit-logged.
fn check_plate_format(user: &User, vehicle: &str, override_reason: Option<&str>, allow_gate_request: bool) -> Result<Option<String>, ApiError> {
    if kpmpl_domain::indian_plate_format(vehicle).is_some() {
        return Ok(None);
    }
    let can_override = can_override_open_plate(user) || (allow_gate_request && user.roles().iter().any(|role| *role == "gate"));
    match override_reason.map(str::trim).filter(|reason| !reason.is_empty()) {
        Some(_) if !can_override => Err(ApiError::new(
            "FORBIDDEN",
            "Only the Gate Operator + Document Authority can accept a vehicle number that is not in Indian format.",
            403,
        )),
        Some(reason) => clean_text(reason, 10, 300, false)
            .map(Some)
            .map_err(|message| accounting_field_error("plateFormatOverrideReason", &message)),
        None => {
            let next = if can_override {
                " If the number really is different (army, temporary or foreign plate), enter a reason (at least 10 characters) to accept it."
            } else {
                " If the number really is different (army, temporary or foreign plate), ask the Gate Operator + Document Authority to accept it with a reason."
            };
            Err(ApiError::new("INVALID_PLATE", &format!("{PLATE_FORMAT_MESSAGE}{next}"), 422)
                .with_fields(HashMap::from([("vehicleNumber".to_string(), PLATE_FORMAT_MESSAGE.to_string())]))
                .with_meta(json!({
                    "canOverride": can_override,
                    "example": kpmpl_domain::PLATE_FORMAT_EXAMPLE,
                    "vehicleKey": kpmpl_domain::plate_key(vehicle),
                })))
        }
    }
}

/// Round 10 R10-1: write an accepted odd plate to the visit timeline and the audit log.
async fn record_plate_format_override(
    tx: &mut sqlx::PgConnection,
    user: &User,
    headers: &HeaderMap,
    visit_id: Uuid,
    old_vehicle: Option<&str>,
    vehicle: &str,
    reason: &str,
) -> Result<(), ApiError> {
    sqlx::query("UPDATE receiving_visits SET plate_override=true, plate_override_needs_review=true,
        plate_override_requested_by=$2, plate_override_approved_by=NULL WHERE id=$1")
        .bind(visit_id).bind(&user.id).execute(&mut *tx).await.map_err(|_| accounting_database_error())?;
    let detail = format!("Plate override requested for vehicle {vehicle}. Reason: {reason}");
    add_timeline_event_tx(&mut *tx, Some(&visit_id), None, &user.display_name, "plate_format_override", Some(&detail), "app")
        .await.map_err(|_| accounting_database_error())?;
    let new_state = json!({
        "vehicleNumber": vehicle,
        "vehicleKey": kpmpl_domain::plate_key(vehicle),
        "reason": reason,
    }).to_string();
    let previous_state = old_vehicle.map(|old| json!({ "vehicleNumber": old }).to_string());
    sqlx::query(
        "INSERT INTO audit_events (event_type, user_id, resource_type, resource_id, action, previous_state, new_state, ip_address, user_agent)
         VALUES ('receiving', $1, 'receiving_visit', $2, 'receiving.plate_format_override', $3, $4, $5, $6)",
    )
    .bind(Uuid::parse_str(&user.id).ok())
    .bind(visit_id.to_string())
    .bind(previous_state)
    .bind(new_state)
    .bind(client_ip(headers))
    .bind(headers.get(header::USER_AGENT).and_then(|v| v.to_str().ok()).map(|v| v.chars().take(200).collect::<String>()))
    .execute(&mut *tx).await
    .map_err(|_| accounting_database_error())?;
    Ok(())
}

#[derive(serde::Deserialize)]
pub struct PlateOverrideApproval { reason: String }

pub async fn list_plate_override_approvals(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
) -> Response {
    let user = match require_user(State(state.clone()), headers).await {
        Ok(user) => user,
        Err(error) => return error,
    };
    if !can_override_open_plate(&user) {
        return err(forbidden());
    }
    match sqlx::query("SELECT * FROM receiving_visits
        WHERE plate_override_needs_review AND voided_at IS NULL AND gate_duplicate_of IS NULL
        ORDER BY created_at, id")
        .fetch_all(&state.pool).await
    {
        Ok(rows) => ok(rows.iter().filter_map(row_to_visit).collect::<Vec<_>>()),
        Err(_) => err(accounting_database_error()),
    }
}

pub async fn approve_plate_override(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
    ApiJson(input): ApiJson<PlateOverrideApproval>,
) -> Response {
    let user = match require_user(State(state.clone()), headers.clone()).await {
        Ok(user) => user,
        Err(error) => return error,
    };
    if !can_override_open_plate(&user) { return err(forbidden()); }
    let reason = match clean_text(&input.reason, 10, 300, false) {
        Ok(reason) => reason,
        Err(message) => return err(accounting_field_error("reason", &message)),
    };
    let Ok(mut tx) = state.pool.begin().await else { return err(accounting_database_error()) };
    let visit = match lock_gate_visit(&mut tx, id, &headers).await {
        Ok(visit) => visit,
        Err(error) => return err(error),
    };
    let requested_by: Option<String> = visit.get("plate_override_requested_by");
    if requested_by.as_deref() == Some(user.id.as_str()) {
        return err(ApiError::new("SELF_APPROVAL_NOT_ALLOWED", "Another authorized user must approve this plate override.", 403));
    }
    if requested_by.is_none() || !visit.get::<bool, _>("plate_override_needs_review") {
        return err(gate_rule("No plate override is awaiting approval."));
    }
    if sqlx::query("UPDATE receiving_visits SET plate_override_needs_review=false,
        plate_override_approved_by=$2, version=version+1, updated_at=now() WHERE id=$1")
        .bind(id).bind(&user.id).execute(&mut *tx).await.is_err() {
        return err(accounting_database_error());
    }
    let detail = format!("Plate override approved. Reason: {reason}");
    let state = json!({"requestedBy":requested_by, "approvedBy":user.id, "reason":reason}).to_string();
    if add_timeline_event_tx(&mut tx, Some(&id), None, &user.display_name, "plate_override_approved", Some(&detail), "app").await.is_err()
        || sqlx::query("INSERT INTO audit_events (event_type,user_id,resource_type,resource_id,action,new_state)
            VALUES ('receiving',$1,'receiving_visit',$2,'receiving.plate_override_approved',$3)")
            .bind(Uuid::parse_str(&user.id).ok()).bind(id.to_string()).bind(state).execute(&mut *tx).await.is_err()
        || tx.commit().await.is_err() {
        return err(accounting_database_error());
    }
    ok(json!({"approved":true}))
}

/// Round 10 R8-1: a GRN No. is typed in plain ASCII. A non-ASCII character (zero-width space,
/// full-width letter, en dash, ...) could make two GRNs look the same on paper and different to
/// the system, so it is refused rather than stripped. A GRN with no letter or digit is refused
/// too, because it has nothing to compare on (see kpmpl_domain::grn_key).
fn check_grn_text(field: &str, raw: &str) -> Result<(), ApiError> {
    if !raw.is_ascii() {
        return Err(accounting_field_error(
            field,
            "Type the GRN No. with plain letters A-Z, digits 0-9 and - / . only. Hidden, full-width or special characters (such as a long dash) are not allowed.",
        ));
    }
    if kpmpl_domain::grn_key(raw).is_none() {
        return Err(accounting_field_error(field, "A GRN No. must contain letters or digits."));
    }
    Ok(())
}

/// R8-1 / Round 10 R9-1: a GRN key (kpmpl_domain::grn_key) is used by one truck per financial
/// year, across official AND handwritten GRNs. A truck's own official GRN may equal its own
/// handwritten GRN (the same paper), so the truck itself is left out. The advisory lock on the
/// key serialises every API write of that key; the grn_key_claims primary key (migration
/// 20261209000002) is the database backstop for anything else. Returns the 409 naming the
/// other truck; `field` is the input field the error is reported on.
async fn check_grn_unique(
    tx: &mut sqlx::PgConnection,
    visit_id: Uuid,
    fy: i32,
    reference: &str,
    field: &str,
) -> Result<(), ApiError> {
    let Some(key) = kpmpl_domain::grn_key(reference) else { return Ok(()) };
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, 0))")
        .bind(format!("grn:{fy}:{key}")).execute(&mut *tx).await
        .map_err(|_| accounting_database_error())?;
    let other = sqlx::query_as::<_, (Uuid, String, String, Option<String>, Option<String>, bool)>(
        "SELECT id, vehicle_number, official_gate_entry_ref, official_grn_ref, handwritten_grn_ref,
                official_grn_key IS NOT DISTINCT FROM $1 AS official
         FROM receiving_visits
         WHERE grn_fy = $2 AND id <> $3 AND (official_grn_key = $1 OR handwritten_grn_key = $1)
         ORDER BY created_at, id LIMIT 1",
    )
    .bind(&key).bind(fy).bind(visit_id)
    .fetch_optional(&mut *tx).await
    .map_err(|_| accounting_database_error())?;
    match other {
        None => Ok(()),
        Some((other_id, vehicle, gate_ref, official_ref, handwritten_ref, official)) => {
            let (other_ref, kind) = if official { (official_ref, "official") } else { (handwritten_ref, "handwritten") };
            Err(grn_in_use(reference, fy, other_id, &vehicle, &gate_ref, other_ref.as_deref(), kind, field))
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn grn_in_use(reference: &str, fy: i32, other_id: Uuid, vehicle: &str, gate_ref: &str, other_ref: Option<&str>, kind: &str, field: &str) -> ApiError {
    let label = kpmpl_domain::financial_year_label(fy);
    let as_kind = if kind == "handwritten" { " as its handwritten GRN" } else { "" };
    ApiError::new(
        "GRN_ALREADY_USED",
        &format!("GRN {reference} is already linked to truck {vehicle} (Gate Entry No. {gate_ref}){as_kind} in FY {label}. Check the GRN No. in DataMan."),
        409,
    )
    .with_fields(HashMap::from([(field.to_string(), format!("Already used on truck {vehicle}."))]))
    .with_meta(json!({
        "otherVisitId": other_id,
        "otherVehicleNumber": vehicle,
        "otherGateEntryRef": gate_ref,
        "otherGrnRef": other_ref,
        "otherGrnKind": kind,
        "financialYear": label,
    }))
}

/// A GRN write that lost a race: the unique index or the cross-kind claims table refused it.
fn grn_clash(saved: &Result<sqlx::postgres::PgRow, sqlx::Error>, reference: &str, fy: i32, field: &str) -> Option<ApiError> {
    match saved {
        Err(sqlx::Error::Database(db))
            if matches!(db.constraint(), Some("uq_receiving_visits_grn_key_fy" | "uq_grn_key_claims_key_fy")) =>
        {
            Some(ApiError::new(
                "GRN_ALREADY_USED",
                &format!("GRN {reference} is already linked to another truck in FY {}. Check the GRN No. in DataMan.", kpmpl_domain::financial_year_label(fy)),
                409,
            ).with_fields(HashMap::from([(field.to_string(), "Already used on another truck.".to_string())])))
        }
        _ => None,
    }
}

/// Round 10 R9-1: the handwritten GRN No. as written on the slip: plain ASCII, 3-20 characters,
/// letters, digits, - / . and single spaces, starting with a letter or digit, with at least one
/// digit. Returns the trimmed value.
fn check_handwritten_grn_format(raw: &str) -> Result<String, ApiError> {
    let value = raw.trim();
    let ok = raw.is_ascii()
        && (3..=20).contains(&value.len())
        && value.bytes().next().is_some_and(|b| b.is_ascii_alphanumeric())
        && value.bytes().any(|b| b.is_ascii_digit())
        && value.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'/' | b'.' | b' '))
        && !value.contains("  ");
    if ok {
        Ok(value.to_owned())
    } else {
        Err(accounting_field_error(
            "handwrittenGrnRef",
            "Enter the handwritten GRN No. as written on the slip: 3 to 20 characters (letters, digits, - / . and single spaces), starting with a letter or digit and with at least one digit.",
        ))
    }
}

/// Round 10 R9-1: audit row for a handwritten-GRN replacement request or decision.
async fn audit_grn_replacement(
    tx: &mut sqlx::PgConnection,
    user: &User,
    headers: &HeaderMap,
    visit_id: Uuid,
    action: &str,
    new_state: serde_json::Value,
) -> Result<(), ApiError> {
    sqlx::query(
        "INSERT INTO audit_events (event_type, user_id, resource_type, resource_id, action, new_state, ip_address, user_agent)
         VALUES ('receiving', $1, 'receiving_visit', $2, $3, $4, $5, $6)",
    )
    .bind(Uuid::parse_str(&user.id).ok())
    .bind(visit_id.to_string())
    .bind(action)
    .bind(new_state.to_string())
    .bind(client_ip(headers))
    .bind(headers.get(header::USER_AGENT).and_then(|v| v.to_str().ok()).map(|v| v.chars().take(200).collect::<String>()))
    .execute(&mut *tx).await
    .map_err(|_| accounting_database_error())?;
    Ok(())
}

pub(crate) async fn approved_master_values(pool: &PgPool, kind: &str) -> Result<Vec<String>, ApiError> {
    let groups: Vec<String> = std::env::var("RAW_MATERIAL_GROUPS").unwrap_or_else(|_| "raw material".into())
        .split(',').map(|group| group.trim().to_lowercase()).filter(|group| !group.is_empty()).collect();
    let names = sqlx::query_scalar("SELECT value FROM master_items WHERE kind=$1 AND approved AND active
        AND (kind='supplier' OR lower(trim(item_group))=ANY($2)) ORDER BY normalized_value")
        .bind(kind).bind(groups).fetch_all(pool).await.map_err(|_| accounting_database_error())?;
    let names = clean_master_list(names);
    Ok(if kind == "material" { picker_materials(names) } else { names })
}

async fn known_master_value(pool: &PgPool, kind: &str, value: &str) -> Result<bool, ApiError> {
    let normalized = value.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase();
    Ok(approved_master_values(pool, kind).await?.iter().any(|name| name.to_lowercase() == normalized))
}

/// PATCH /receiving-visits/{id}
pub async fn correct_visit(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Path(id): Path<String>,
    ApiJson(input): ApiJson<CorrectVisitInput>,
) -> Response {
    let user = match require_user(State(state.clone()), headers.clone()).await {
        Ok(u) => u,
        Err(r) => return r,
    };
    if let Err(error) = authorize(&user, "receiving.edit") {
        return err(error);
    }
    let id_uuid = match Uuid::parse_str(&id) {
        Ok(u) => u,
        Err(_) => return err(not_found()),
    };
    let (path, key) = match check_write_headers(&Method::PATCH, &headers) {
        Ok(pk) => pk,
        Err(e) => return err(e),
    };
    if let Some(ref key_str) = key {
        match idempotency_check(&state.pool, &user.id, "PATCH", &path, key_str).await {
            Ok(Some((status, body))) => return replay_idempotent_response(status, &body),
            Ok(None) => {}
            Err(e) => return err(e),
        }
    }

    // If-Match version check
    let expected_version = headers
        .get("If-Match")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.parse::<i64>().ok());

    let row = sqlx::query("SELECT * FROM receiving_visits WHERE id = $1")
        .bind(&id_uuid)
        .fetch_optional(&state.pool)
        .await
        .ok()
        .flatten();
    let row = match row {
        Some(r) => r,
        None => return err(not_found()),
    };

    let current_version = i64::from(row.get::<i32, _>("version"));
    if let Some(ev) = expected_version {
        if ev != current_version {
            return err(version_conflict());
        }
    }

    // R4-G2: validate the correction and lock weights once QC has decided, a GRN exists or the truck has left.
    let mut fields = HashMap::new();
    if let Err(message) = clean_text(&input.reason, 10, 500, false) {
        fields.insert("reason".to_string(), format!("Reason for correction: {message}"));
    }
    if !valid_gate_text(&input.vehicle_number, 32) {
        fields.insert("vehicleNumber".to_string(), "Enter a valid vehicle number (up to 32 characters).".to_string());
    }
    if !valid_gate_text(&input.supplier_display_name, 200) || input.supplier_display_name.chars().any(is_unsafe_char) {
        fields.insert("supplierDisplayName".to_string(), "Enter a valid supplier name.".to_string());
    }
    if !valid_gate_text(&input.material_display_name, 200) || input.material_display_name.chars().any(is_unsafe_char) {
        fields.insert("materialDisplayName".to_string(), "Enter a valid material.".to_string());
    }
    for (name, value, max) in [("challanRef", &input.challan_ref, 60usize), ("poRef", &input.po_ref, 60), ("notes", &input.notes, 2000)] {
        if let Some(v) = value.as_deref() {
            if v.chars().count() > max || v.chars().any(is_unsafe_char) {
                fields.insert(name.to_string(), format!("Keep this to {max} characters with no hidden characters."));
            }
        }
    }
    let new_gross = kpmpl_domain::MilliKilogram::from_kg_str(input.gross_weight.value.trim()).ok();
    match new_gross {
        Some(g) if g.0 > 0 && g.0 <= 100_000_000 => {}
        _ => { fields.insert("grossWeight".to_string(), "Enter the gross weight in kg (above 0, up to 100000, max 3 decimals).".to_string()); }
    }
    if !fields.is_empty() {
        return err(validation("Check the highlighted fields.", fields));
    }
    // Round 10 R10-1: a changed plate must be in Indian format (supervisor override with a
    // reason). A correction that keeps the stored plate never re-checks it, so older plates
    // stay editable.
    let stored_vehicle: String = row.try_get("vehicle_number").unwrap_or_default();
    let plate_format_override = if kpmpl_domain::plate_key(&stored_vehicle) != kpmpl_domain::plate_key(&input.vehicle_number) {
        match check_plate_format(&user, &input.vehicle_number, input.plate_format_override_reason.as_deref(), false) {
            Ok(used) => used,
            Err(error) => return err(error),
        }
    } else {
        None
    };
    let old_gross: Option<String> = row.try_get("gross_weight_value").ok().flatten();
    let tare: Option<String> = row.try_get("tare_weight_value").ok().flatten();
    let parse = |v: &Option<String>| v.as_deref().and_then(|t| kpmpl_domain::MilliKilogram::from_kg_str(t.trim()).ok()).map(|m| m.0);
    let gross_changed = parse(&old_gross) != new_gross.map(|m| m.0);
    // R4-G2 remainder: a visit correction never changes a weight. The loaded
    // (gross) weight is the weighbridge reading; the only weight that can be
    // corrected is the tare, through "Weigh empty truck" with a correction reason.
    if input.gross_weight.unit != "kg" {
        return err(accounting_field_error("grossWeight", "Weights are in kg only."));
    }
    if gross_changed {
        let qc: String = row.try_get("qc_status").unwrap_or_default();
        let grn: String = row.try_get("grn_status").unwrap_or_default();
        let exit: String = row.try_get("exit_status").unwrap_or_default();
        if matches!(qc.as_str(), "accepted" | "accepted_with_deduction" | "rejected") || grn != "not_recorded" || exit == "exited" {
            return err(gate_rule("Weights are locked after the QC decision, GRN or exit."));
        }
        let _ = &tare;
        return err(ApiError::new(
            "WEIGHT_CORRECTION_NOT_ALLOWED",
            "Only the tare weight can be corrected (Weigh empty truck). The loaded weight can't be changed here.",
            422,
        ).with_fields(HashMap::from([("grossWeight".to_string(), "Only the tare weight can be corrected.".to_string())])));
    }

    let now = chrono::Utc::now();
    let new_version = current_version + 1;

    // Wrap multi-statement write in a transaction for atomicity
    let mut tx = match state.pool.begin().await {
        Ok(t) => t,
        Err(_) => return err(ApiError::new("SERVER_ERROR", "Something went wrong. Nothing was saved.", 500)),
    };

    // S7-1: a corrected plate must not duplicate another open visit (supervisor override with reason).
    let old_vehicle: String = row.try_get("vehicle_number").unwrap_or_default();
    let still_inside = row.try_get::<String, _>("exit_status").is_ok_and(|exit| exit == "on_premises");
    let plate_override = if still_inside && kpmpl_domain::plate_key(&old_vehicle) != kpmpl_domain::plate_key(&input.vehicle_number) {
        match check_open_plate(&mut tx, &user, &input.vehicle_number, OpenPlateCheck {
            exclude_id: Some(id_uuid),
            exclude_gate_ref: "",
            override_reason: input.duplicate_override_reason.as_deref(),
            verified_history_cutoff: None,
        }).await {
            Ok(used) => used,
            Err(error) => return err(error),
        }
    } else {
        None
    };

    let update_result = sqlx::query(
        r#"
        UPDATE receiving_visits SET
            vehicle_number = $1, supplier_display_name = $2, material_display_name = $3,
            challan_ref = $4, po_ref = $5, notes = $6, gross_weight_value = $7,
            updated_at = $8, version = $9
        WHERE id = $10 AND version = $11
        "#,
    )
    .bind(if stored_vehicle == input.vehicle_number { stored_vehicle.clone() } else { kpmpl_domain::plate_key(&input.vehicle_number) })
    .bind(&input.supplier_display_name)
    .bind(&input.material_display_name)
    .bind(&input.challan_ref)
    .bind(&input.po_ref)
    .bind(&input.notes)
    .bind(&input.gross_weight.value)
    .bind(&now)
    .bind(new_version)
    .bind(&id_uuid)
    .bind(current_version)
    .execute(&mut *tx)
    .await;

    if update_result.is_err() {
        let _ = tx.rollback().await;
        return err(ApiError::new("SERVER_ERROR", "Something went wrong. Nothing was saved.", 500));
    }

    // Timeline event inside the transaction (before commit)
    if let Err(error) = add_timeline_event_tx(&mut *tx, Some(&id_uuid), None, &user.display_name, "corrected", Some(input.reason.as_str()), "app").await {
        tracing::error!(%error, "Timeline write failed");
        return err(accounting_database_error());
    }
    if let Some(used) = &plate_override {
        if let Err(error) = record_open_plate_override(&mut tx, &user, &headers, id_uuid, &input.vehicle_number, used).await {
            return err(error);
        }
    }
    if let Some(reason) = &plate_format_override {
        if let Err(error) = record_plate_format_override(&mut tx, &user, &headers, id_uuid, Some(&stored_vehicle), &input.vehicle_number, reason).await {
            return err(error);
        }
    }

    if tx.commit().await.is_err() {
        return err(ApiError::new("SERVER_ERROR", "Something went wrong. Nothing was saved.", 500));
    }

    let row = sqlx::query("SELECT * FROM receiving_visits WHERE id = $1")
        .bind(&id_uuid)
        .fetch_optional(&state.pool)
        .await
        .ok()
        .flatten();
    let response = match row.and_then(|r| row_to_visit(&r)) {
        Some(v) => ok(v),
        None => err(not_found()),
    };
    store_idempotency_response(&state.pool, &user.id, &Method::PATCH, &path, key.as_deref().unwrap_or(""), response).await
}

/// GET /receiving-visits/{id}/timeline
pub async fn get_timeline(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Response {
    let user = match require_user(State(state.clone()), headers).await {
        Ok(user) => user,
        Err(response) => return response,
    };
    if let Err(error) = authorize(&user, "receiving.view") {
        return err(error);
    }
    let id_uuid = match Uuid::parse_str(&id) {
        Ok(u) => u,
        Err(_) => return err(not_found()),
    };
    let rows = sqlx::query("SELECT * FROM timeline_events WHERE visit_id = $1 ORDER BY at DESC")
        .bind(&id_uuid)
        .fetch_all(&state.pool)
        .await
        .unwrap_or_default();
    let events: Vec<TimelineEvent> = rows.iter().filter_map(|r| {
        Some(TimelineEvent {
            id: r.try_get::<uuid::Uuid, _>("id").ok()?.to_string(),
            at: r.try_get::<chrono::DateTime<chrono::Utc>, _>("at").ok()?.to_rfc3339(),
            actor: display_user(&r.try_get::<String, _>("actor").ok()?),
            action: r.try_get("action").ok()?,
            detail: r.try_get::<Option<String>, _>("detail").ok().flatten(),
            source: r.try_get("source").ok().unwrap_or("app".to_string()),
        })
    }).collect();
    ok(events)
}

/// GET /reference-data/receiving — supplier and material names offered as typing suggestions.
///
/// Stage 6 data ownership: in LOCAL mode these come from the PostgreSQL reference_data table,
/// in ERP_READ / HYBRID mode from DataMan. DataMan's own lists need a full read of the gate
/// register and the item master (tens of thousands of rows; 105 s on a VPN link), which is far
/// too slow for a request and a heavy load for DataMan. The names the app already holds are
/// offered instead: the sync engine and every gate entry keep them current. In ERP mode an
/// empty result is still an explicit error, never a silently empty list.
/// Finding (7 Dec): the list held blanks, tab-prefixed and duplicate names. Trim, collapse
/// whitespace, drop blanks/control/bidi text, de-duplicate ignoring case, sort.
pub(crate) fn clean_master_list(values: Vec<String>) -> Vec<String> {
    let mut seen = std::collections::HashSet::new();
    let mut out: Vec<String> = values
        .into_iter()
        .map(|v| v.split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|v| !v.is_empty() && v.chars().count() <= 200)
        .filter(|v| !v.chars().any(|c| c.is_control() || matches!(c, '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}' | '\u{200E}' | '\u{200F}')))
        .filter(|v| seen.insert(v.to_lowercase()))
        .collect();
    out.sort_by_key(|v| v.to_lowercase());
    out
}

/// Round 6.2 (check 1): a gate picker material must start with a letter or digit. DataMan
/// stores-only items carry markers such as ". Power Contactor" or "=V BELT"; those are dropped.
pub(crate) fn picker_materials(values: Vec<String>) -> Vec<String> {
    values
        .into_iter()
        .filter(|v| v.chars().next().is_some_and(|c| c.is_alphanumeric()))
        .collect()
}

pub async fn get_reference_data(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
) -> Response {
    let user = match require_user(State(state.clone()), headers).await {
        Ok(user) => user,
        Err(response) => return response,
    };
    if let Err(error) = authorize(&user, "receiving.view") {
        return err(error);
    }

    let (suppliers, materials) = match tokio::try_join!(
        approved_master_values(&state.pool, "supplier"), approved_master_values(&state.pool, "material")
    ) {
        Ok(values) => values,
        Err(error) => return err(error),
    };
    if state.erp_reads_enabled() && suppliers.is_empty() && materials.is_empty() {
        return err(ApiError::new("ERP_ERROR", "No supplier or material names are known yet.", 503));
    }
    ok(ReferenceData { suppliers, materials })
}

// ============================================================================
// WORK LISTS — trucks of the last few days, not all of DataMan's history
// ============================================================================

const QC_WAITING_PREDICATE: &str = "qc_status = 'pending'
    AND voided_at IS NULL AND gate_duplicate_of IS NULL
    AND (created_by <> 'erp_automation'
         OR id IN (SELECT t.visit_id FROM timeline_events t
                   WHERE t.source='app' AND t.action IN ('created','gate_confirmed'))
         OR id IN (SELECT q.visit_id FROM qc_inspections q))
    AND NOT (created_by = 'erp_automation' AND exit_status = 'exited')";
fn qc_accepted(status: &str) -> bool {
    matches!(status, "accepted" | "accepted_with_deduction")
}
#[test]
fn qc_requires_an_accepted_decision() {
    for status in ["pending", "in_progress", "submitted", "returned", "rejected"] {
        assert!(require_qc_accepted(status).is_err(), "{status}");
    }
    for status in ["accepted", "accepted_with_deduction"] {
        assert!(require_qc_accepted(status).is_ok(), "{status}");
    }
}

fn require_qc_accepted(status: &str) -> Result<(), ApiError> {
    if qc_accepted(status) {
        Ok(())
    } else {
        Err(ApiError::new("QC_NOT_ACCEPTED", "Wait for an accepted QC decision.", 409))
    }
}
const TARE_PENDING_PREDICATE: &str =
    "exit_status = 'on_premises' AND NULLIF(BTRIM(tare_weight_value), '') IS NULL";
const EXIT_READY_PREDICATE: &str = "exit_status = 'on_premises' AND NOT plate_override_needs_review
    AND NULLIF(BTRIM(tare_weight_value), '') IS NOT NULL
    AND qc_status IN ('accepted', 'accepted_with_deduction')";
const GRN_PENDING_PREDICATE: &str = "qc_status IN ('accepted', 'accepted_with_deduction')
    AND (grn_status IN ('not_recorded', 'handwritten_recorded')
      OR (grn_status = 'reference_recorded' AND NULLIF(BTRIM(official_grn_ref), '') IS NULL))
    AND exit_status = 'exited'";
const WORKLIST_DAYS: i64 = 7;

fn ist_window_start(now: chrono::DateTime<chrono::Utc>, days: i64) -> chrono::DateTime<chrono::Utc> {
    let ist = chrono::FixedOffset::east_opt(5 * 3600 + 30 * 60).expect("valid offset");
    let first_day = now.with_timezone(&ist).date_naive()
        - chrono::Duration::days(days.saturating_sub(1));
    first_day.and_hms_opt(0, 0, 0).expect("midnight exists")
        .and_local_timezone(ist).single().expect("IST has no daylight saving").to_utc()
}

/// GET /receiving-visits/counts?days=7 — the Gate work lists as numbers, for the Home cards.
/// Counted over trucks that arrived in the last `days` days only: the sync engine holds years
/// of DataMan gate entries that never got a gate-out entry, and as "work" they added up to
/// thousands waiting.
pub async fn visit_counts(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Query(q): Query<VisitCountsQuery>,
) -> Response {
    let user = match require_user(State(state.clone()), headers).await {
        Ok(user) => user,
        Err(response) => return response,
    };
    if let Err(error) = authorize(&user, "receiving.view") {
        return err(error);
    }
    let days = match check_counts_days(q.days) {
        Ok(days) => days,
        Err(message) => return bad_query(message),
    };
    // Start of today in the plant's time zone (IST) — the same day the app's screens use.
    let now = chrono::Utc::now();
    let today_start = ist_window_start(now, 1);
    let window_start = ist_window_start(now, days);
    // Same groups as the Tare / Exit / GRN list, so a badge always matches its list.
    let counts = sqlx::query(&format!(
        "SELECT
            COUNT(*) FILTER (WHERE COALESCE(arrived_at, created_at) >= $1) AS \"today\",
            COUNT(*) FILTER (WHERE {TARE_PENDING_PREDICATE}) AS needs_tare,
            COUNT(*) FILTER (WHERE {EXIT_READY_PREDICATE}) AS ready_exit,
            (SELECT COUNT(*) FROM receiving_visits WHERE {GRN_PENDING_PREDICATE}) AS grn_pending,
            COUNT(*) FILTER (WHERE exit_status = 'on_premises') AS on_premises,
            COUNT(*) FILTER (WHERE exit_status = 'exited' AND (qc_status = 'rejected'
                               OR (grn_status = 'reference_recorded' AND NULLIF(BTRIM(official_grn_ref), '') IS NOT NULL))) AS done
         FROM receiving_visits
         WHERE COALESCE(arrived_at, created_at) >= $2"
    ))
    .bind(today_start)
    .bind(window_start)
    .fetch_one(&state.pool)
    .await;
    match counts {
        Ok(row) => ok(VisitCounts {
            today: row.try_get("today").unwrap_or(0),
            needs_tare: row.try_get("needs_tare").unwrap_or(0),
            ready_exit: row.try_get("ready_exit").unwrap_or(0),
            grn_pending: row.try_get("grn_pending").unwrap_or(0),
            on_premises: row.try_get("on_premises").unwrap_or(0),
            done: row.try_get("done").unwrap_or(0),
            days,
        }),
        Err(error) => {
            tracing::error!("visit counts failed: {error}");
            err(ApiError::new("SERVER_ERROR", "Something went wrong.", 500))
        }
    }
}

// ============================================================================
// GATE FOLLOW-UP (§5.3)
// ============================================================================

fn gate_rule(message: &str) -> ApiError {
    ApiError::new("DOMAIN_RULE", message, 409)
}

async fn lock_gate_visit(
    tx: &mut sqlx::PgConnection,
    id: Uuid,
    headers: &HeaderMap,
) -> Result<sqlx::postgres::PgRow, ApiError> {
    let visit = sqlx::query("SELECT * FROM receiving_visits WHERE id = $1 FOR UPDATE")
        .bind(id)
        .fetch_optional(tx)
        .await
        .map_err(|_| accounting_database_error())?
        .ok_or_else(not_found)?;
    check_visit_version(&visit, headers)?;
    Ok(visit)
}

fn check_visit_version(visit: &sqlx::postgres::PgRow, headers: &HeaderMap) -> Result<(), ApiError> {
    if let Some(value) = headers.get(header::IF_MATCH) {
        let version = value.to_str().map_err(|_| version_conflict())?
            .parse::<i32>().map_err(|_| version_conflict())?;
        if version != visit.get::<i32, _>("version") {
            return Err(version_conflict());
        }
    }
    Ok(())
}

fn kg_weight(value: &str) -> Result<kpmpl_domain::MilliKilogram, ApiError> {
    kpmpl_domain::MilliKilogram::from_kg_str(value)
        .map_err(|_| accounting_field_error("value", "Enter a non-negative weight in kg with up to three decimal places."))
}

fn parse_positive_weight(value: &str, field: &str, label: &str) -> Result<kpmpl_domain::MilliKilogram, ApiError> {
    let weight = match kpmpl_domain::MilliKilogram::from_kg_str(value.trim()) {
        Ok(weight) => weight,
        Err(kpmpl_domain::MoneyError::NegativeValue) => {
            return Err(accounting_field_error(field, &format!("{label} cannot be negative.")));
        }
        Err(kpmpl_domain::MoneyError::InvalidFormat) => {
            return Err(accounting_field_error(field, "Enter a number with up to 3 decimal places, e.g. 15000.000."));
        }
        Err(kpmpl_domain::MoneyError::Overflow) => {
            return Err(accounting_field_error(field, &format!("{label} cannot be more than 100,000 kg.")));
        }
    };
    if weight.0 == 0 {
        return Err(accounting_field_error(field, &format!("{label} must be greater than zero.")));
    }
    if weight.0 > 100_000_000 {
        return Err(accounting_field_error(field, &format!("{label} cannot be more than 100,000 kg.")));
    }
    Ok(weight)
}

/// POST /receiving-visits/{id}/weighments — record tare
pub async fn record_tare(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Path(id): Path<String>,
    ApiJson(input): ApiJson<RecordTareInput>,
) -> Response {
    let user = match require_user(State(state.clone()), headers.clone()).await {
        Ok(u) => u,
        Err(r) => return r,
    };
    if let Err(error) = authorize(&user, "weighment.record") {
        return err(error);
    }
    let id_uuid = match Uuid::parse_str(&id) {
        Ok(u) => u,
        Err(_) => return err(not_found()),
    };
    let (path, key) = match check_write_headers(&Method::POST, &headers) {
        Ok(pk) => pk,
        Err(e) => return err(e),
    };
    if let Some(ref key_str) = key {
        match idempotency_check(&state.pool, &user.id, "POST", &path, key_str).await {
            Ok(Some((status, body))) => return replay_idempotent_response(status, &body),
            Ok(None) => {}
            Err(e) => return err(e),
        }
    }

    let mut tx = match state.pool.begin().await {
        Ok(tx) => tx,
        Err(_) => return err(accounting_database_error()),
    };
    let visit = match lock_gate_visit(&mut tx, id_uuid, &headers).await {
        Ok(visit) => visit,
        Err(error) => return err(error),
    };
    if visit.get::<String, _>("exit_status") != "on_premises" {
        return err(gate_rule("Tare can only be recorded while the truck is on the premises."));
    }
    if input.kind.as_deref().is_some_and(|kind| kind != "tare") {
        return err(accounting_field_error("kind", "Only the empty-truck (tare) weight can be recorded here. Gross weight comes from the gate entry."));
    }
    if input.unit != "kg" {
        return err(accounting_field_error("unit", "Enter tare weight in kg."));
    }
    let tare = match parse_positive_weight(&input.value, "value", "Tare") {
        Ok(weight) => weight,
        Err(error) => return err(error),
    };
    let gross_unit: Option<String> = visit.get("gross_weight_unit");
    if gross_unit.as_deref().is_some_and(|unit| unit != "kg") {
        return err(gate_rule("Correct the gross weight to kilograms before recording tare."));
    }
    let gross: Option<String> = visit.get("gross_weight_value");
    let Some(gross) = gross.as_deref() else {
        return err(gate_rule("Record gross weight before recording tare."));
    };
    match kg_weight(gross) {
        Ok(gross) if tare < gross => {}
        Ok(_) => return err(accounting_field_error("value", "Tare must be less than gross weight.")),
        Err(_) => return err(gate_rule("Correct the gross weight before recording tare.")),
    }
    let previous_tare: Option<String> = visit.get("tare_weight_value");
    let reason = input.correction_reason.as_deref().map(str::trim).filter(|reason| !reason.is_empty());
    if previous_tare.is_some() && reason.is_none() {
        return err(accounting_field_error("correctionReason", "Enter a reason for correcting the recorded tare."));
    }
    let new_tare = tare.to_kg_string();
    let detail = match (previous_tare, reason) {
        (Some(previous), Some(reason)) => format!("Previous tare: {previous} kg. Corrected tare: {new_tare} kg. Reason: {reason}"),
        _ => format!("Tare: {new_tare} kg"),
    };
    let now = chrono::Utc::now();

    let update_result = sqlx::query(
        "UPDATE receiving_visits SET tare_weight_value = $1, tare_weight_unit = 'kg', updated_at = $2, version = version + 1 WHERE id = $3",
    )
    .bind(&new_tare)
    .bind(&now)
    .bind(&id_uuid)
    .execute(&mut *tx)
    .await;

    if update_result.is_err() {
        return err(ApiError::new("SERVER_ERROR", "Something went wrong. Nothing was saved.", 500));
    }

    if let Err(error) = add_timeline_event_tx(&mut *tx, Some(&id_uuid), None, &user.display_name, "tare_recorded", Some(&detail), "app").await {
        tracing::error!(%error, "Timeline write failed");
        return err(accounting_database_error());
    }

    if tx.commit().await.is_err() {
        return err(ApiError::new("SERVER_ERROR", "Something went wrong. Nothing was saved.", 500));
    }

    let row = match sqlx::query("SELECT * FROM receiving_visits WHERE id = $1")
        .bind(id_uuid).fetch_optional(&state.pool).await
    {
        Ok(row) => row,
        Err(_) => return err(accounting_database_error()),
    };
    let response = match row.and_then(|r| row_to_visit(&r)) {
        Some(v) => ok(v),
        None => err(not_found()),
    };
    store_idempotency_response(&state.pool, &user.id, &Method::POST, &path, key.as_deref().unwrap_or(""), response).await
}

/// POST /receiving-visits/{id}/exit
pub async fn record_exit(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Path(id): Path<String>,
    ApiJson(input): ApiJson<RecordExitInput>,
) -> Response {
    let user = match require_user(State(state.clone()), headers.clone()).await {
        Ok(u) => u,
        Err(r) => return r,
    };
    if let Err(error) = authorize(&user, "movement.exit") {
        return err(error);
    }
    let id_uuid = match Uuid::parse_str(&id) {
        Ok(u) => u,
        Err(_) => return err(not_found()),
    };
    let (path, key) = match check_write_headers(&Method::POST, &headers) {
        Ok(pk) => pk,
        Err(e) => return err(e),
    };
    if let Some(ref key_str) = key {
        match idempotency_check(&state.pool, &user.id, "POST", &path, key_str).await {
            Ok(Some((status, body))) => return replay_idempotent_response(status, &body),
            Ok(None) => {}
            Err(e) => return err(e),
        }
    }

    let mut tx = match state.pool.begin().await {
        Ok(tx) => tx,
        Err(_) => return err(accounting_database_error()),
    };
    let visit = match lock_gate_visit(&mut tx, id_uuid, &headers).await {
        Ok(visit) => visit,
        Err(error) => return err(error),
    };
    if visit.get::<String, _>("exit_status") != "on_premises" {
        return err(gate_rule("This truck has already exited."));
    }
    let qc_status = visit.get::<String, _>("qc_status");
    if let Err(error) = require_qc_accepted(&qc_status) {
        return err(error);
    }
    if visit.get::<bool, _>("plate_override_needs_review") {
        return err(ApiError::new("PLATE_OVERRIDE_PENDING", "Another authorized user must approve the plate override before exit.", 409));
    }
    let tare: Option<String> = visit.get("tare_weight_value");
    if !tare.as_deref().is_some_and(|value| kg_weight(value).is_ok()) {
        return err(gate_rule("Record a valid tare before exit."));
    }
    if !input.mill_checks_confirmed {
        return err(gate_rule("Confirm the mill checks before recording exit."));
    }
    let physical_exit_at = match chrono::DateTime::parse_from_rfc3339(&input.physical_exit_at) {
        Ok(timestamp) => timestamp.with_timezone(&chrono::Utc),
        Err(_) => return err(accounting_field_error("physicalExitAt", "Enter a valid exit date and time.")),
    };
    let now = chrono::Utc::now();
    let arrived: Option<chrono::DateTime<chrono::Utc>> = visit.get("arrived_at");
    // R4-G1: with no arrival time on record, exit may not be more than a day before the visit was created.
    let created: Option<chrono::DateTime<chrono::Utc>> = visit.try_get("created_at").ok();
    let earliest = arrived.or(created.map(|c| c - chrono::Duration::hours(24)));
    if physical_exit_at > now + chrono::Duration::minutes(5) || earliest.is_some_and(|timestamp| physical_exit_at < timestamp) {
        return err(gate_rule("Exit time must be on or after arrival and cannot be in the future."));
    }

    let update_result = sqlx::query(
        "UPDATE receiving_visits SET exit_status = 'exited', physical_exit_at = $1, notes = COALESCE(notes, '') || CASE WHEN $2 IS NOT NULL THEN (' ' || $2) ELSE '' END, updated_at = $3, version = version + 1 WHERE id = $4",
    )
    .bind(&physical_exit_at)
    .bind(&input.remarks)
    .bind(&now)
    .bind(&id_uuid)
    .execute(&mut *tx)
    .await;

    if update_result.is_err() {
        return err(ApiError::new("SERVER_ERROR", "Something went wrong. Nothing was saved.", 500));
    }

    if let Err(error) = add_timeline_event_tx(&mut *tx, Some(&id_uuid), None, &user.display_name, "exit_recorded", Some(&format!("millChecksConfirmed={}", input.mill_checks_confirmed)), "app").await {
        tracing::error!(%error, "Timeline write failed");
        return err(accounting_database_error());
    }

    if sqlx::query("UPDATE erp_reconciliation_queue SET status='resolved', resolved_at=now(),
        resolved_by=$2, updated_at=now() WHERE table_name='GateInOut'
        AND discrepancy_type='missing_exit' AND status='open' AND local_ref=$1")
        .bind(id_uuid.to_string()).bind(&user.id).execute(&mut *tx).await.is_err()
    {
        return err(accounting_database_error());
    }

    if tx.commit().await.is_err() {
        return err(ApiError::new("SERVER_ERROR", "Something went wrong. Nothing was saved.", 500));
    }

    let row = match sqlx::query("SELECT * FROM receiving_visits WHERE id = $1")
        .bind(id_uuid).fetch_optional(&state.pool).await
    {
        Ok(row) => row,
        Err(_) => return err(accounting_database_error()),
    };
    let response = match row.and_then(|r| row_to_visit(&r)) {
        Some(v) => ok(v),
        None => err(not_found()),
    };
    store_idempotency_response(&state.pool, &user.id, &Method::POST, &path, key.as_deref().unwrap_or(""), response).await
}

/// POST /receiving-visits/{id}/grn-links
pub async fn record_grn(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Path(id): Path<String>,
    ApiJson(input): ApiJson<RecordGrnInput>,
) -> Response {
    let user = match require_user(State(state.clone()), headers.clone()).await {
        Ok(u) => u,
        Err(r) => return r,
    };
    if let Err(error) = authorize(&user, "grn.record") {
        return err(error);
    }
    let id_uuid = match Uuid::parse_str(&id) {
        Ok(u) => u,
        Err(_) => return err(not_found()),
    };
    let (path, key) = match check_write_headers(&Method::POST, &headers) {
        Ok((path, Some(key))) => (path, key),
        Ok(_) => return err(accounting_field_error("idempotencyKey", "Provide an Idempotency-Key.")),
        Err(error) => return err(error),
    };
    let Ok(mut tx) = state.pool.begin().await else { return err(accounting_database_error()) };
    let visit = match lock_gate_visit(&mut tx, id_uuid, &HeaderMap::new()).await {
        Ok(visit) => visit,
        Err(error) => return err(error),
    };
    match idempotency_check(&mut *tx, &user.id, "POST", &path, &key).await {
        Ok(Some((status, body))) => return replay_idempotent_response(status, &body),
        Ok(None) => {}
        Err(error) => return err(error),
    }
    if let Err(error) = check_visit_version(&visit, &headers) {
        return err(error);
    }
    if let Err(error) = require_qc_accepted(&visit.get::<String, _>("qc_status")) {
        return err(error);
    }
    let existing_grn: Option<String> = visit.get("official_grn_ref");
    if visit.get::<String, _>("grn_status") == "reference_recorded"
        && existing_grn.as_deref().is_some_and(|value| !value.trim().is_empty())
    {
        return err(gate_rule("An official GRN is already recorded for this truck."));
    }
    let handwritten: Option<String> = visit.get("handwritten_grn_ref");
    let now = chrono::Utc::now();
    let fy: i32 = visit.try_get("grn_fy").unwrap_or_else(|_| kpmpl_domain::financial_year(now));
    let mut status = 200;
    let (saved, action, detail) = match input {
        RecordGrnInput::Handwritten { handwritten_grn_ref, handwritten_grn_date } => {
            // Round 10 R9-1 (a): the plant policy decides whether handwritten GRNs are used at all.
            if !state.package_allows_handwritten_grn {
                return err(ApiError::new(
                    "HANDWRITTEN_GRN_DISABLED",
                    "Handwritten GRNs are switched off for this plant. Record the official GRN No. from DataMan.",
                    422,
                ).with_fields(HashMap::from([(
                    "handwrittenGrnRef".to_string(),
                    "Handwritten GRNs are switched off for this plant.".to_string(),
                )])));
            }
            if handwritten.is_some() {
                return err(gate_rule("A handwritten GRN is already recorded for this truck."));
            }
            // Round 10 R9-1 (b): format rule.
            let reference = match check_handwritten_grn_format(&handwritten_grn_ref) {
                Ok(reference) => reference,
                Err(error) => return err(error),
            };
            // Round 10 R9-1 (d): dated between the truck's arrival day and today (IST), inclusive.
            let ist = chrono::FixedOffset::east_opt(5 * 3600 + 30 * 60).expect("valid offset");
            let today = now.with_timezone(&ist).date_naive();
            let arrived = visit.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("arrived_at").ok().flatten()
                .or_else(|| visit.try_get::<chrono::DateTime<chrono::Utc>, _>("created_at").ok())
                .unwrap_or(now);
            let arrival_day = arrived.with_timezone(&ist).date_naive();
            let window = format!("between the truck's arrival ({}) and today ({})", arrival_day.format("%d %b %Y"), today.format("%d %b %Y"));
            let date = match chrono::NaiveDate::parse_from_str(&handwritten_grn_date, "%Y-%m-%d") {
                Ok(date) if date >= arrival_day && date <= today => date,
                _ => return err(accounting_field_error("handwrittenGrnDate", &format!("Enter the date on the handwritten GRN, {window}."))),
            };
            match grn_exception_blocks(&mut tx, id_uuid, Some(&reference)).await {
                Ok(false) => {}
                Ok(true) => return err(grn_exception_error()),
                Err(error) => return err(error),
            }
            // Round 10 R9-1 (c): unique across handwritten and official GRNs per financial year.
            if let Err(error) = check_grn_unique(&mut tx, id_uuid, fy, &reference, "handwrittenGrnRef").await {
                return err(error);
            }
            let saved = sqlx::query(
                "UPDATE receiving_visits SET grn_status = 'handwritten_recorded', handwritten_grn_ref = $1, handwritten_grn_date = $2,
                    updated_at = $3, version = version + 1 WHERE id = $4 RETURNING *",
            ).bind(&reference).bind(date).bind(now).bind(id_uuid).fetch_one(&mut *tx).await;
            if let Some(error) = grn_clash(&saved, &reference, fy, "handwrittenGrnRef") {
                return err(error);
            }
            (saved, "handwritten_grn_recorded", format!("{reference} dated {date}"))
        }
        RecordGrnInput::Official { official_grn_ref, verified_in_data_man_by_staff, replacement_reason } => {
            if !verified_in_data_man_by_staff {
                return err(gate_rule("Confirm the GRN in DataMan before recording it."));
            }
            let reference = official_grn_ref.trim();
            if reference.is_empty() {
                return err(accounting_field_error("officialGrnRef", "Enter the official GRN reference."));
            }
            // Round 10 R8-1: plain ASCII only, and something left to compare on.
            if let Err(error) = check_grn_text("officialGrnRef", &official_grn_ref) {
                return err(error);
            }
            match grn_exception_blocks(&mut tx, id_uuid, Some(reference)).await {
                Ok(false) => {}
                Ok(true) => return err(grn_exception_error()),
                Err(error) => return err(error),
            }
            // Round 10 R9-1 (e): an official GRN over a handwritten GRN needs a reason and a
            // Document Authority's approval; it is held as a pending replacement until then.
            let replacement = match &handwritten {
                None => None,
                Some(_) => {
                    if visit.try_get::<Option<String>, _>("grn_replacement_ref").ok().flatten().is_some() {
                        return err(gate_rule("An official GRN for this truck is already waiting for approval."));
                    }
                    match replacement_reason.as_deref().map(|reason| clean_text(reason, 10, 300, false)) {
                        Some(Ok(reason)) => Some(reason),
                        Some(Err(message)) => return err(accounting_field_error("replacementReason", &message)),
                        None => return err(accounting_field_error(
                            "replacementReason",
                            "This truck has a handwritten GRN. Give the reason for replacing it with the official GRN (10 to 300 characters); a Document Authority must approve it.",
                        )),
                    }
                }
            };
            // R4-G5: for a DataMan truck the GRN No. must be the one DataMan holds (read-only check).
            let gate_ref: String = visit.get("official_gate_entry_ref");
            if crate::dataman_checks::is_dataman_gate_ref(&gate_ref) {
                let lookup = match &state.erp {
                    Some(erp) => Some(within_limit(erp.gate_prefill(&gate_ref)).await),
                    None => None,
                };
                if let Err(error) = crate::dataman_checks::grn_check(&gate_ref, reference, lookup) {
                    return err(error);
                }
            }
            // R8-1: unique per financial year, compared on letters and digits only (O read as 0),
            // across official and handwritten GRNs (Round 10 R9-1).
            if let Err(error) = check_grn_unique(&mut tx, id_uuid, fy, reference, "officialGrnRef").await {
                return err(error);
            }
            match (replacement, handwritten) {
                (Some(reason), Some(previous)) => {
                    let saved = sqlx::query(
                        "UPDATE receiving_visits SET grn_replacement_ref = $1, grn_replacement_reason = $2,
                            grn_replacement_requested_by = $3, grn_replacement_requested_by_name = $4,
                            grn_replacement_requested_at = $5, updated_at = $5, version = version + 1
                         WHERE id = $6 RETURNING *",
                    ).bind(reference).bind(&reason).bind(&user.id).bind(&user.display_name).bind(now).bind(id_uuid)
                    .fetch_one(&mut *tx).await;
                    if let Err(error) = audit_grn_replacement(&mut tx, &user, &headers, id_uuid, "receiving.grn_replacement_requested", json!({
                        "officialGrnRef": reference, "handwrittenGrnRef": previous, "reason": reason,
                    })).await {
                        return err(error);
                    }
                    status = 202;
                    (saved, "grn_replacement_requested", format!(
                        "Official GRN {reference} to replace handwritten GRN {previous}. Reason: {reason}. Waiting for Document Authority approval."
                    ))
                }
                (_, previous) => {
                    let saved = sqlx::query(
                        "UPDATE receiving_visits SET grn_status = 'reference_recorded', official_grn_ref = $1,
                            updated_at = $2, version = version + 1 WHERE id = $3 RETURNING *",
                    ).bind(reference).bind(now).bind(id_uuid).fetch_one(&mut *tx).await;
                    // A clash that slipped past the check (e.g. a DataMan sync in between) hits the
                    // unique index or the claims table.
                    if let Some(error) = grn_clash(&saved, reference, fy, "officialGrnRef") {
                        return err(error);
                    }
                    let detail = match previous {
                        Some(previous) => format!("Official GRN {reference} linked to handwritten GRN {previous}"),
                        None => reference.to_owned(),
                    };
                    (saved, "grn_recorded", detail)
                }
            }
        }
    };
    let row = match saved {
        Ok(row) => row,
        Err(error) => {
            tracing::error!(%error, "GRN could not be saved");
            return err(accounting_database_error());
        }
    };
    if let Err(error) = add_timeline_event_tx(&mut tx, Some(&id_uuid), None, &user.display_name, action, Some(&detail), "app").await {
        tracing::error!(%error, "Timeline write failed");
        return err(accounting_database_error());
    }
    let Some(visit) = row_to_visit(&row) else { return err(accounting_database_error()) };
    let Ok(body) = serde_json::to_string(&DataEnvelope { data: visit }) else { return err(accounting_database_error()) };
    if let Err(error) = idempotency_store(&mut *tx, &user.id, "POST", &path, &key, status, &body).await {
        return err(error);
    }
    if tx.commit().await.is_err() {
        return err(accounting_database_error());
    }
    replay_idempotent_response(status, &body)
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GrnQcResolution {
    visit_id: Uuid,
    grn_ref: String,
    decision: String,
    reason: String,
}

#[derive(serde::Deserialize)]
pub struct GrnQcExceptionQuery { older: Option<bool> }

const GRN_EXCEPTION_CLASS: &str = "(SELECT CASE WHEN older THEN 'older' ELSE 'current' END
    FROM grn_qc_exception_worklist WHERE visit_id=v.id)";

pub async fn list_grn_qc_exceptions(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Query(query): Query<GrnQcExceptionQuery>,
) -> Response {
    let user = match require_user(State(state.clone()), headers).await {
        Ok(user) => user,
        Err(error) => return error,
    };
    if let Err(error) = authorize(&user, "grn.exception.view") { return err(error); }
    let rows = sqlx::query("SELECT e.visit_id,v.official_gate_entry_ref,v.vehicle_number,e.grn_ref,e.detected_at
        FROM grn_qc_exception_worklist e JOIN receiving_visits v ON v.id=e.visit_id
        WHERE e.older=$1 ORDER BY e.detected_at,e.visit_id")
        .bind(query.older.unwrap_or(false))
        .fetch_all(&state.pool).await;
    match rows {
        Ok(rows) => ok(rows.into_iter().map(|row| json!({
            "visitId":row.get::<Uuid,_>("visit_id"),
            "gateEntry":row.get::<String,_>("official_gate_entry_ref"),
            "vehicle":row.get::<String,_>("vehicle_number"),
            "grnRef":row.get::<String,_>("grn_ref"),
            "detectedAt":row.get::<chrono::DateTime<chrono::Utc>,_>("detected_at")
        })).collect::<Vec<_>>()),
        Err(_) => err(accounting_database_error()),
    }
}

pub async fn resolve_grn_qc_exception(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    ApiJson(input): ApiJson<GrnQcResolution>,
) -> Response {
    let user = match require_user(State(state.clone()), headers.clone()).await {
        Ok(user) => user,
        Err(error) => return error,
    };
    if let Err(error) = authorize(&user, "grn.exception.resolve") { return err(error); }
    let (path, key) = match check_write_headers(&Method::POST, &headers) {
        Ok((path, Some(key))) => (path, key),
        Ok(_) => return err(accounting_field_error("idempotencyKey", "Provide an Idempotency-Key.")),
        Err(error) => return err(error),
    };
    let next = match input.decision.as_str() {
        "hold" => "held",
        "void" => "void",
        _ => return err(accounting_field_error("decision", "Choose Hold GRN or Void GRN.")),
    };
    let reason = match clean_text(&input.reason, 10, 300, false) {
        Ok(reason) => reason,
        Err(message) => return err(accounting_field_error("reason", &message)),
    };
    let Ok(mut tx) = state.pool.begin().await else { return err(accounting_database_error()) };
    if let Err(error) = lock_gate_visit(&mut tx, input.visit_id, &HeaderMap::new()).await { return err(error); }
    match idempotency_check(&mut *tx, &user.id, "POST", &path, &key).await {
        Ok(Some((status, body))) => return replay_idempotent_response(status, &body),
        Ok(None) => {}
        Err(error) => return err(error),
    }
    let updated = sqlx::query("UPDATE receiving_grn_exceptions SET state=$3, reason=$4, resolved_by=$5, resolved_at=now()
        WHERE visit_id=$1 AND grn_key=kpmpl_grn_key($2) AND state IN ('pending','deferred')")
        .bind(input.visit_id).bind(&input.grn_ref).bind(next).bind(&reason).bind(&user.id)
        .execute(&mut *tx).await;
    match updated {
        Ok(result) if result.rows_affected() == 0 => return err(gate_rule("This GRN exception has already been resolved.")),
        Ok(_) => {}
        Err(_) => return err(accounting_database_error()),
    }
    let detail = format!("GRN {} marked {next}. Reason: {reason}", input.grn_ref);
    if add_timeline_event_tx(&mut tx, Some(&input.visit_id), None, &user.display_name,
        "grn_exception_resolved", Some(&detail), "app").await.is_err() {
        return err(accounting_database_error());
    }
    let body = json!({"data":{"state":next}}).to_string();
    if let Err(error) = idempotency_store(&mut *tx, &user.id, "POST", &path, &key, 200, &body).await {
        return err(error);
    }
    if tx.commit().await.is_err() { return err(accounting_database_error()); }
    replay_idempotent_response(200, &body)
}

async fn grn_exception_blocks(tx: &mut sqlx::PgConnection, id: Uuid, reference: Option<&str>) -> Result<bool, ApiError> {
    sqlx::query_scalar("SELECT kpmpl_grn_exception_blocks($1,$2)")
        .bind(id).bind(reference).fetch_one(tx).await.map_err(|_| accounting_database_error())
}

fn grn_exception_error() -> ApiError {
    ApiError::new("GRN_EXCEPTION_BLOCKED", "Resolve the GRN before QC exception or use a fresh GRN after QC acceptance.", 409)
}

/// GET /grn-replacement-approvals — pending GRN replacement requests for existing approvers.
pub async fn list_grn_replacement_approvals(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
) -> Response {
    let user = match require_user(State(state.clone()), headers).await {
        Ok(user) => user,
        Err(response) => return response,
    };
    if let Err(error) = authorize(&user, "erp.plant_head_approval") {
        return err(error);
    }
    let rows = match sqlx::query("SELECT * FROM receiving_visits
        WHERE grn_replacement_ref IS NOT NULL
        ORDER BY grn_replacement_requested_at ASC, id ASC")
        .fetch_all(&state.pool)
        .await
    {
        Ok(rows) => rows,
        Err(error) => {
            tracing::error!(%error, "GRN replacement approval queue could not be read");
            return err(accounting_database_error());
        }
    };
    let Some(visits) = rows.iter().map(row_to_visit).collect::<Option<Vec<_>>>() else {
        return err(accounting_database_error());
    };
    ok(visits)
}

/// POST /receiving-visits/{id}/grn-replacement-decisions
///
/// Round 10 R9-1 (e): approve or reject an official GRN waiting to replace a handwritten GRN.
/// Approvers hold the existing `erp.plant_head_approval` grant (Document Authority and Head
/// Office); nobody approves their own request. Approval re-runs the GRN checks inside this
/// transaction and applies the official GRN; rejection clears the request. Both are audited and
/// written to the truck's timeline.
pub async fn decide_grn_replacement(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Path(id): Path<String>,
    ApiJson(input): ApiJson<GrnReplacementDecisionInput>,
) -> Response {
    let user = match require_user(State(state.clone()), headers.clone()).await {
        Ok(u) => u,
        Err(r) => return r,
    };
    if let Err(error) = authorize(&user, "erp.plant_head_approval") {
        return err(error);
    }
    let id_uuid = match Uuid::parse_str(&id) {
        Ok(u) => u,
        Err(_) => return err(not_found()),
    };
    let (path, key) = match check_write_headers(&Method::POST, &headers) {
        Ok((path, Some(key))) => (path, key),
        Ok(_) => return err(accounting_field_error("idempotencyKey", "Provide an Idempotency-Key.")),
        Err(error) => return err(error),
    };
    let approve = match input.decision.as_str() {
        "approve" => true,
        "reject" => false,
        _ => return err(accounting_field_error("decision", "Choose approve or reject.")),
    };
    let note = match input.note.as_deref() {
        None => return err(accounting_field_error("note", "Enter a decision reason of 10 to 300 characters.")),
        Some(note) => match clean_text(note, 10, 300, false) {
            Ok(note) => Some(note),
            Err(message) => return err(accounting_field_error("note", &message)),
        },
    };
    let Ok(mut tx) = state.pool.begin().await else { return err(accounting_database_error()) };
    let visit = match lock_gate_visit(&mut tx, id_uuid, &HeaderMap::new()).await {
        Ok(visit) => visit,
        Err(error) => return err(error),
    };
    match idempotency_check(&mut *tx, &user.id, "POST", &path, &key).await {
        Ok(Some((status, body))) => return replay_idempotent_response(status, &body),
        Ok(None) => {}
        Err(error) => return err(error),
    }
    if let Err(error) = check_visit_version(&visit, &headers) {
        return err(error);
    }
    let Some(requested) = visit.try_get::<Option<String>, _>("grn_replacement_ref").ok().flatten() else {
        return err(gate_rule("No official GRN is waiting for approval on this truck."));
    };
    let requested_by: String = visit.try_get::<Option<String>, _>("grn_replacement_requested_by").ok().flatten().unwrap_or_default();
    let requested_by_name: String = visit.try_get::<Option<String>, _>("grn_replacement_requested_by_name").ok().flatten().unwrap_or_default();
    let reason: String = visit.try_get::<Option<String>, _>("grn_replacement_reason").ok().flatten().unwrap_or_default();
    let handwritten: String = visit.try_get::<Option<String>, _>("handwritten_grn_ref").ok().flatten().unwrap_or_default();
    if approve && requested_by == user.id {
        return err(ApiError::new(
            "SELF_APPROVAL_NOT_ALLOWED",
            "You asked for this GRN replacement, so another Document Authority must approve it.",
            403,
        ));
    }
    let now = chrono::Utc::now();
    let fy: i32 = visit.try_get("grn_fy").unwrap_or_else(|_| kpmpl_domain::financial_year(now));
    let note_text = note.as_deref().map(|n| format!(" Note: {n}")).unwrap_or_default();
    let (saved, action, detail, audit_action) = if approve {
        if let Err(error) = require_qc_accepted(&visit.get::<String, _>("qc_status")) { return err(error); }
        match grn_exception_blocks(&mut tx, id_uuid, Some(&requested)).await {
            Ok(false) => {}
            Ok(true) => return err(grn_exception_error()),
            Err(error) => return err(error),
        }
        let existing: Option<String> = visit.get("official_grn_ref");
        if visit.get::<String, _>("grn_status") == "reference_recorded" && existing.as_deref().is_some_and(|v| !v.trim().is_empty()) {
            return err(gate_rule("An official GRN is already recorded for this truck."));
        }
        if let Err(error) = check_grn_text("officialGrnRef", &requested) {
            return err(error);
        }
        if let Err(error) = check_grn_unique(&mut tx, id_uuid, fy, &requested, "officialGrnRef").await {
            return err(error);
        }
        let saved = sqlx::query(
            "UPDATE receiving_visits SET grn_status = 'reference_recorded', official_grn_ref = grn_replacement_ref,
                grn_replacement_ref = NULL, grn_replacement_reason = NULL, grn_replacement_requested_by = NULL,
                grn_replacement_requested_by_name = NULL, grn_replacement_requested_at = NULL,
                updated_at = $1, version = version + 1 WHERE id = $2 RETURNING *",
        ).bind(now).bind(id_uuid).fetch_one(&mut *tx).await;
        if let Some(error) = grn_clash(&saved, &requested, fy, "officialGrnRef") {
            return err(error);
        }
        (saved, "grn_recorded", format!(
            "Official GRN {requested} replaces handwritten GRN {handwritten}. Asked by {requested_by_name}: {reason}. Approved by {}.{note_text}",
            user.display_name
        ), "receiving.grn_replacement_approved")
    } else {
        let saved = sqlx::query(
            "UPDATE receiving_visits SET grn_replacement_ref = NULL, grn_replacement_reason = NULL, grn_replacement_requested_by = NULL,
                grn_replacement_requested_by_name = NULL, grn_replacement_requested_at = NULL,
                updated_at = $1, version = version + 1 WHERE id = $2 RETURNING *",
        ).bind(now).bind(id_uuid).fetch_one(&mut *tx).await;
        (saved, "grn_replacement_rejected", format!(
            "Official GRN {requested} to replace handwritten GRN {handwritten} was not approved by {}.{note_text}",
            user.display_name
        ), "receiving.grn_replacement_rejected")
    };
    let row = match saved {
        Ok(row) => row,
        Err(error) => {
            tracing::error!(%error, "GRN replacement decision could not be saved");
            return err(accounting_database_error());
        }
    };
    if let Err(error) = audit_grn_replacement(&mut tx, &user, &headers, id_uuid, audit_action, json!({
        "officialGrnRef": requested, "handwrittenGrnRef": handwritten, "reason": reason,
        "requestedBy": requested_by, "requestedByName": requested_by_name, "note": note,
    })).await {
        return err(error);
    }
    if let Err(error) = add_timeline_event_tx(&mut tx, Some(&id_uuid), None, &user.display_name, action, Some(&detail), "app").await {
        tracing::error!(%error, "Timeline write failed");
        return err(accounting_database_error());
    }
    let Some(visit) = row_to_visit(&row) else { return err(accounting_database_error()) };
    let Ok(body) = serde_json::to_string(&DataEnvelope { data: visit }) else { return err(accounting_database_error()) };
    if let Err(error) = idempotency_store(&mut *tx, &user.id, "POST", &path, &key, 200, &body).await {
        return err(error);
    }
    if tx.commit().await.is_err() {
        return err(accounting_database_error());
    }
    replay_idempotent_response(200, &body)
}

// ============================================================================
// QC (§5.4)
// ============================================================================

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkListQuery {
    page: Option<i64>,
    sort: Option<String>,
    status: Option<String>,
    search: Option<String>,
    since_days: Option<i64>,
}

impl WorkListQuery {
    fn offset(&self) -> Result<i64, ApiError> {
        let page = self.page.unwrap_or(1);
        if !(1..=100_000).contains(&page)
            || !matches!(self.sort.as_deref(), None | Some("oldest" | "newest" | "gateEntry" | "vehicle" | "supplier"))
            || !matches!(self.since_days, None | Some(0 | 1 | 7 | 30 | 90))
        {
            return Err(ApiError::new("BAD_QUERY", "Use a positive page, supported sort, and a date window of 1, 7, 30 or 90 days.", 400));
        }
        Ok((page - 1) * 50)
    }

    fn statuses(&self) -> Vec<&str> {
        self.status.as_deref().unwrap_or("").split(',').filter(|s| !s.is_empty()).collect()
    }

    fn response<T: Serialize>(&self, data: Vec<T>, counts: HashMap<String, i64>) -> Response {
        if self.page.is_none() && self.status.is_none() && self.sort.is_none() && self.search.is_none() && self.since_days.is_none() { return ok(data); }
        let statuses = self.statuses();
        let total: i64 = counts.iter().filter(|(s, _)| statuses.is_empty() || statuses.contains(&s.as_str())).map(|(_, n)| n).sum();
        ok(json!({"data": data, "page": self.page.unwrap_or(1), "pageSize": 50, "total": total, "counts": counts}))
    }

    fn limit(&self) -> Option<i64> {
        (self.page.is_some() || self.status.is_some() || self.sort.is_some() || self.search.is_some() || self.since_days.is_some()).then_some(50)
    }
}

fn qc_queue_visit_filter() -> String {
    format!("(({QC_WAITING_PREDICATE}) OR (v.qc_status IN ('in_progress','submitted','returned')
        AND v.voided_at IS NULL AND v.gate_duplicate_of IS NULL))")
}

/// GET /qc/queue
pub async fn get_qc_queue(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Query(q): Query<WorkListQuery>,
) -> Response {
    let offset = match q.offset() { Ok(n) => n, Err(e) => return err(e) };
    let user = match require_user(State(state.clone()), headers).await {
        Ok(user) => user,
        Err(response) => return response,
    };
    if let Err(error) = authorize(&user, "qc.queue.view") {
        return err(error);
    }
    // One query instead of two per truck: with DataMan sync every gate entry ever made is a
    // receiving visit, and the per-truck lookups made this list time out ("No connection").
    // Trucks the sync created from old DataMan history (over 7 days, never touched by QC)
    // are left out; they are not waiting for a sample.
    let queue_filter = qc_queue_visit_filter();
    let qc_filter = format!(
        "{queue_filter} AND ($1 = '' OR strpos(lower(concat_ws(' ', v.vehicle_number, v.official_gate_entry_ref, v.supplier_display_name)), lower($1)) > 0
         OR (kpmpl_plate_key($1) <> '' AND strpos(v.vehicle_number_key, kpmpl_plate_key($1)) > 0))"
    );
    let sql = format!(
        r#"SELECT v.*, {GRN_EXCEPTION_CLASS} AS grn_qc_exception, lr.latest_revision, rr.last_return_reason
           FROM receiving_visits v
           LEFT JOIN LATERAL (
               SELECT MAX(qr.revision)::bigint AS latest_revision
               FROM qc_revisions qr JOIN qc_inspections qi ON qr.inspection_id = qi.id
               WHERE qi.visit_id = v.id
           ) lr ON TRUE
           LEFT JOIN LATERAL (
               SELECT qr.reason AS last_return_reason
               FROM qc_reviews qr JOIN qc_inspections qi ON qr.inspection_id = qi.id
               WHERE qi.visit_id = v.id AND qr.outcome = 'returned'
               ORDER BY qr.recorded_at DESC LIMIT 1
           ) rr ON TRUE
           WHERE {qc_filter} AND COALESCE(v.arrived_at, v.created_at) >= $5 AND (cardinality($2::text[]) = 0 OR v.qc_status = ANY($2))
           ORDER BY {} LIMIT $3 OFFSET $4"#, visit_sort_order(q.sort.as_deref().unwrap_or("oldest")));
    let search = q.search.as_deref().unwrap_or("").trim();
    let counts_sql = format!("SELECT qc_status, count(*) FROM receiving_visits v WHERE {queue_filter} AND ($1 = '' OR strpos(lower(concat_ws(' ', v.vehicle_number, v.official_gate_entry_ref, v.supplier_display_name)), lower($1)) > 0
                  OR (kpmpl_plate_key($1) <> '' AND strpos(v.vehicle_number_key, kpmpl_plate_key($1)) > 0)) AND COALESCE(v.arrived_at, v.created_at) >= $2 GROUP BY qc_status");
    let start = ist_window_start(chrono::Utc::now(), WORKLIST_DAYS);
    let counts = match sqlx::query_as::<_, (String, i64)>(&counts_sql).bind(search).bind(start).fetch_all(&state.pool).await {
        Ok(rows) => rows.into_iter().collect(),
        Err(_) => return err(ApiError::new("SERVER_ERROR", "Unable to count the QC queue.", 500)),
    };
    let rows = match sqlx::query(&sql).bind(search).bind(q.statuses()).bind(q.limit()).bind(offset).bind(start)
    .fetch_all(&state.pool)
    .await
    {
        Ok(rows) => rows,
        Err(e) => {
            tracing::error!("qc queue query failed: {e}");
            return err(ApiError::new("SERVER_ERROR", "The QC queue could not be read. Try again.", 500));
        }
    };

    let mut items = Vec::new();
    for r in &rows {
        if let Some(visit) = row_to_visit(r) {
            items.push(QcQueueItem {
                visit,
                latest_revision: r.try_get::<Option<i64>, _>("latest_revision").ok().flatten(),
                last_return_reason: r.try_get::<Option<String>, _>("last_return_reason").ok().flatten(),
            });
        }
    }
    q.response(items, counts)
}

/// GET /receiving-visits/{visitId}/qc-inspections
pub async fn get_qc_inspections(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Path(visit_id): Path<String>,
) -> Response {
    let user = match require_user(State(state.clone()), headers).await {
        Ok(user) => user,
        Err(response) => return response,
    };
    if let Err(error) = authorize(&user, "qc.review_queue") {
        return err(error);
    }
    let visit_uuid = match Uuid::parse_str(&visit_id) {
        Ok(u) => u,
        Err(_) => return ok(Vec::<QcInspection>::new()),
    };
    match get_inspection_for_visit(&state.pool, &visit_uuid).await {
        Some(insp) => ok(vec![insp]),
        None => ok(Vec::<QcInspection>::new()),
    }
}

/// POST /receiving-visits/{visitId}/qc-inspections
pub async fn submit_qc(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Path(visit_id): Path<String>,
    ApiJson(input): ApiJson<QcSubmitInput>,
) -> Response {
    let user = match require_user(State(state.clone()), headers.clone()).await {
        Ok(u) => u,
        Err(r) => return r,
    };
    if let Err(error) = authorize(&user, "qc.measure") {
        return err(error);
    }
    let visit_uuid = match Uuid::parse_str(&visit_id) {
        Ok(u) => u,
        Err(_) => return err(not_found()),
    };
    let (path, key) = match check_write_headers(&Method::POST, &headers) {
        Ok((path, Some(key))) => (path, key),
        Ok(_) => return err(accounting_field_error("idempotencyKey", "Idempotency-Key header required.")),
        Err(error) => return err(error),
    };
    let mut tx = match state.pool.begin().await {
        Ok(tx) => tx,
        Err(_) => return err(accounting_database_error()),
    };
    // Serialize both new revisions and duplicate keys with the visit row lock.
    let visit = match lock_gate_visit(&mut tx, visit_uuid, &HeaderMap::new()).await {
        Ok(visit) => visit,
        Err(error) => return err(error),
    };
    match idempotency_check(&mut *tx, &user.id, "POST", &path, &key).await {
        Ok(Some((status, body))) => return replay_idempotent_response(status, &body),
        Ok(None) => {}
        Err(error) => return err(error),
    }
    if !headers.contains_key(header::IF_MATCH) {
        return err(ApiError::new("PRECONDITION_REQUIRED", "Refresh the receiving visit before saving QC readings.", 428));
    }
    if let Err(error) = check_visit_version(&visit, &headers) {
        return err(error);
    }
    let dataman_catchup = crate::dataman_checks::is_dataman_gate_ref(&visit.get::<String, _>("official_gate_entry_ref"))
        && visit.get::<Option<chrono::DateTime<chrono::Utc>>, _>("physical_exit_at").is_some();
    if (visit.get::<String, _>("exit_status") != "on_premises" && !dataman_catchup)
        || !matches!(visit.get::<String, _>("qc_status").as_str(), "pending" | "in_progress" | "returned")
    {
        return err(gate_rule("QC readings can only be changed while QC is open for this visit."));
    }
    match grn_exception_blocks(&mut tx, visit_uuid, None).await {
        Ok(false) => {}
        Ok(true) => return err(grn_exception_error()),
        Err(error) => return err(error),
    }
    if !matches!(input.intent.as_str(), "draft" | "submit") {
        return err(accounting_field_error("intent", "Choose draft or submit."));
    }

    let mut measurements = std::collections::HashSet::new();
    let mut total_percent_milli = 0_i128;
    for reading in &input.measurements {
        let value = match kpmpl_domain::MilliKilogram::from_kg_str(&reading.value) {
            Ok(value) if value.0 <= 100_000 && value.0 % 10 == 0 => value,
            _ => return err(accounting_field_error("measurements", "Enter distinct moisture and impurity percentages from 0 to 100, with up to two decimal places.")),
        };
        if !matches!(reading.code.as_str(), "moisture" | "impurity")
            || reading.unit != "percent" || !measurements.insert(reading.code.as_str())
        {
            return err(accounting_field_error("measurements", "Enter distinct moisture and impurity percentages from 0 to 100, with up to two decimal places."));
        }
        total_percent_milli += value.0;
    }
    if measurements.len() == 2 && total_percent_milli > 100_000 {
        return err(accounting_field_error("measurements", "Moisture plus impurity must not exceed 100%."));
    }
    if input.intent == "submit" && measurements.len() != 2 {
        return err(accounting_field_error("measurements", "Enter both readings before submitting."));
    }

    // Get or create inspection
    let inspection_id = match sqlx::query_scalar("SELECT id FROM qc_inspections WHERE visit_id = $1 ORDER BY created_at, id LIMIT 1")
        .bind(visit_uuid).fetch_optional(&mut *tx).await
    {
        Err(_) => return err(accounting_database_error()),
        Ok(Some(id)) => id,
        Ok(None) => {
            let new_id = uuid::Uuid::now_v7();
            let now = chrono::Utc::now();
            if let Err(e) = sqlx::query("INSERT INTO qc_inspections (id, visit_id, qc_status, created_at, updated_at) VALUES ($1, $2, 'in_progress', $3, $4)")
                .bind(&new_id)
                .bind(&visit_uuid)
                .bind(&now)
                .bind(&now)
                .execute(&mut *tx)
                .await {
                tracing::error!("database write failed: {e:?}");
                return err(ApiError::new("SERVER_ERROR", "Something went wrong. Nothing was saved.", 500));
            }
            new_id
        }
    };

    let latest = match sqlx::query_as::<_, (i32, String, bool)>(
        "SELECT revision, state,
                EXISTS (SELECT 1 FROM qc_revisions prior
                        WHERE prior.inspection_id = $1 AND prior.state = 'submitted')
         FROM qc_revisions WHERE inspection_id = $1 ORDER BY revision DESC LIMIT 1",
    )
    .bind(inspection_id)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(latest) => latest,
        Err(_) => return err(accounting_database_error()),
    };
    let revision_reason = input.revision_reason.as_deref().map(str::trim).filter(|reason| !reason.is_empty());
    let is_resubmission = visit.get::<String, _>("qc_status") == "returned"
        || latest.as_ref().is_some_and(|(_, _, previously_submitted)| *previously_submitted);
    if input.intent == "submit" && is_resubmission && revision_reason.is_none() {
        return err(accounting_field_error("revisionReason", "Enter the reason for this revised submission."));
    }
    if revision_reason.is_some_and(|reason| reason.chars().count() > 500) {
        return err(accounting_field_error("revisionReason", "Use 500 characters or fewer."));
    }
    if input.intent == "submit" && !QcLimits::from_env().above_limit(&input.measurements).is_empty()
        && clean_text(input.remarks.as_deref().unwrap_or(""), 10, 500, false).is_err() {
        return err(accounting_field_error("remarks", "Enter remarks of 10 to 500 characters for an above-limit reading."));
    }
    if input.remarks.as_ref().is_some_and(|remarks| remarks.chars().count() > 1000) {
        return err(accounting_field_error("remarks", "Use 1,000 characters or fewer."));
    }
    let revision = match latest {
        Some((number, state, _)) if input.intent == "draft" && state == "draft" => number,
        Some((number, _, _)) => number + 1,
        None => 1,
    };

    let actor_id = match Uuid::parse_str(&user.id) {
        Ok(actor_id) => actor_id,
        Err(_) => return err(accounting_database_error()),
    };
    let state_str = if input.intent == "submit" { "submitted" } else { "draft" };
    let now = chrono::Utc::now();

    // Reuse the current draft while preserving submitted revisions.
    let measurements_json = serde_json::to_string(&input.measurements).unwrap_or_else(|_| "[]".to_string());
    if let Err(e) = sqlx::query(
        "INSERT INTO qc_revisions (id, inspection_id, revision, state, measurements_json, remarks, revision_reason, recorded_by, recorded_at, recorded_by_user_id)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10)
         ON CONFLICT (inspection_id, revision) DO UPDATE
         SET measurements_json = excluded.measurements_json, remarks = excluded.remarks,
             revision_reason = excluded.revision_reason, recorded_by = excluded.recorded_by,
             recorded_at = excluded.recorded_at, recorded_by_user_id = excluded.recorded_by_user_id
         WHERE qc_revisions.state = 'draft' AND excluded.state = 'draft'",
    )
    .bind(uuid::Uuid::now_v7())
    .bind(&inspection_id)
    .bind(revision)
    .bind(state_str)
    .bind(&measurements_json)
    .bind(&input.remarks)
    .bind(revision_reason)
    .bind(&user.display_name)
    .bind(&now)
    .bind(actor_id)
    .execute(&mut *tx)
    .await {
        tracing::error!("database write failed: {e:?}");
        return err(ApiError::new("SERVER_ERROR", "Something went wrong. Nothing was saved.", 500));
    }

    // Update visit qc_status
    let new_qc_status = if input.intent == "submit" { "submitted" } else { "in_progress" };
    if let Err(e) = sqlx::query("UPDATE receiving_visits SET qc_status = $1, updated_at = $2, version = version + 1 WHERE id = $3")
        .bind(new_qc_status)
        .bind(&now)
        .bind(&visit_uuid)
    .execute(&mut *tx)
    .await {
        tracing::error!("database write failed: {e:?}");
        return err(ApiError::new("SERVER_ERROR", "Something went wrong. Nothing was saved.", 500));
    }

    // Update inspection status
    if let Err(e) = sqlx::query("UPDATE qc_inspections SET qc_status = $1, updated_at = $2 WHERE id = $3")
        .bind(new_qc_status)
        .bind(&now)
        .bind(&inspection_id)
        .execute(&mut *tx)
        .await {
        tracing::error!("database write failed: {e:?}");
        return err(ApiError::new("SERVER_ERROR", "Something went wrong. Nothing was saved.", 500));
    }

    let event = if input.intent == "submit" { "qc_submitted" } else { "qc_draft_saved" };
    if let Err(error) = add_timeline_event_tx(&mut tx, Some(&visit_uuid), None, &user.display_name, event, input.remarks.as_deref(), "app").await {
        tracing::error!(%error, "Timeline write failed");
        return err(accounting_database_error());
    }
    let inspection = match load_qc_inspection(&mut tx, inspection_id, visit_uuid).await {
        Some(inspection) => inspection,
        None => return err(accounting_database_error()),
    };
    let body = match serde_json::to_string(&DataEnvelope { data: inspection }) {
        Ok(body) => body,
        Err(_) => return err(accounting_database_error()),
    };
    if let Err(error) = idempotency_store(&mut *tx, &user.id, "POST", &path, &key, 200, &body).await {
        return err(error);
    }
    if tx.commit().await.is_err() {
        return err(accounting_database_error());
    }
    replay_idempotent_response(200, &body)
}

/// GET /qc/review-queue
pub async fn get_qc_review_queue(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
) -> Response {
    let user = match require_user(State(state.clone()), headers).await {
        Ok(user) => user,
        Err(response) => return response,
    };
    if let Err(error) = authorize(&user, "qc.review_queue") {
        return err(error);
    }
    let rows = sqlx::query(
        "SELECT * FROM receiving_visits WHERE qc_status = 'submitted' AND NOT kpmpl_grn_exception_blocks(id, NULL) ORDER BY created_at ASC",
    )
    .fetch_all(&state.pool)
    .await
    .unwrap_or_default();

    let mut items = Vec::new();
    for r in &rows {
        if let Some(visit) = row_to_visit(r) {
            let latest_revision: Option<i64> = sqlx::query_scalar(
                "SELECT MAX(revision)::bigint FROM qc_revisions qr JOIN qc_inspections qi ON qr.inspection_id = qi.id WHERE qi.visit_id = $1",
            )
            .bind(&visit.id)
            .fetch_optional(&state.pool)
            .await
            .ok()
            .flatten();
            let last_return_reason: Option<String> = sqlx::query_scalar(
                "SELECT reason FROM qc_reviews qr JOIN qc_inspections qi ON qr.inspection_id = qi.id WHERE qi.visit_id = $1 AND qr.outcome = 'returned' ORDER BY qr.recorded_at DESC LIMIT 1",
            )
            .bind(&visit.id)
            .fetch_optional(&state.pool)
            .await
            .ok()
            .flatten();
            items.push(QcQueueItem {
                visit,
                latest_revision,
                last_return_reason,
            });
        }
    }
    ok(items)
}

/// POST /qc-inspections/{inspectionId}/decisions
pub async fn review_qc(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Path(inspection_id): Path<String>,
    ApiJson(input): ApiJson<QcReviewInput>,
) -> Response {
    let user = match require_user(State(state.clone()), headers.clone()).await {
        Ok(u) => u,
        Err(r) => return r,
    };
    if let Err(error) = authorize(&user, "qc.decide") {
        return err(error);
    }
    let (path, key) = match check_write_headers(&Method::POST, &headers) {
        Ok(pk) => pk,
        Err(e) => return err(e),
    };
    if let Some(ref key_str) = key {
        match idempotency_check(&state.pool, &user.id, "POST", &path, key_str).await {
            Ok(Some((status, body))) => return replay_idempotent_response(status, &body),
            Ok(None) => {}
            Err(e) => return err(e),
        }
    }

    let inspection_id_uuid = match Uuid::parse_str(&inspection_id) {
        Ok(u) => u,
        Err(_) => return err(not_found()),
    };

    // V-2: every decision other than a plain accept needs a real reason
    // (10-500 characters, no control characters).
    let reason_ok = clean_text(&input.reason, 10, 500, false).is_ok();
    let new_status = match input.outcome.as_str() {
        "accepted" => "accepted",
        "returned" | "accepted_with_deduction" | "rejected" if reason_ok => input.outcome.as_str(),
        "returned" | "accepted_with_deduction" | "rejected" => return err(validation(
            "A reason is required for this QC decision.",
            HashMap::from([("reason".to_owned(), "Enter the reason for this decision (10 to 500 characters).".to_owned())]),
        )),
        _ => return err(validation(
            "Choose a valid QC decision.",
            HashMap::from([("outcome".to_owned(), "Unknown QC decision.".to_owned())]),
        )),
    };

    let mut tx = match state.pool.begin().await {
        Ok(tx) => tx,
        Err(_) => return err(ApiError::new("SERVER_ERROR", "Something went wrong. Nothing was saved.", 500)),
    };
    let row = sqlx::query(
        "SELECT qi.visit_id, rv.version::bigint AS version, rv.qc_status
         FROM qc_inspections qi JOIN receiving_visits rv ON rv.id = qi.visit_id
         WHERE qi.id = $1 FOR UPDATE OF rv, qi",
    )
    .bind(&inspection_id_uuid)
    .fetch_optional(&mut *tx)
    .await
    .ok()
    .flatten();
    let (visit_id_uuid, visit_version) = match row {
        Some(r) if r.get::<String, _>("qc_status") == "submitted" => (
            r.get::<Uuid, _>("visit_id"),
            r.try_get::<i64, _>("version").ok()
                .unwrap_or(0),
        ),
        Some(_) => return err(ApiError::new("DOMAIN_RULE", "Only submitted QC readings can be reviewed.", 409)),
        None => return err(not_found()),
    };

    match grn_exception_blocks(&mut tx, visit_id_uuid, None).await {
        Ok(false) => {}
        Ok(true) => return err(grn_exception_error()),
        Err(error) => return err(error),
    }
    // If-Match carries the VISIT version
    let expected_version = headers.get("If-Match").and_then(|v| v.to_str().ok()).and_then(|v| v.parse::<i64>().ok());
    if let Some(ev) = expected_version {
        if ev != visit_version { return err(version_conflict()); }
    }

    let now = chrono::Utc::now();
    let actor_id = match Uuid::parse_str(&user.id) {
        Ok(actor_id) => actor_id,
        Err(_) => return err(accounting_database_error()),
    };
    let submitted: (i32, Option<Uuid>, String, String) = match sqlx::query_as(
        "SELECT revision, recorded_by_user_id, recorded_by, measurements_json::text FROM qc_revisions
         WHERE inspection_id = $1 AND state = 'submitted' ORDER BY revision DESC LIMIT 1",
    ).bind(inspection_id_uuid).fetch_optional(&mut *tx).await {
        Ok(Some(submitted)) => submitted,
        Ok(None) => return err(gate_rule("No submitted QC revision is available to review.")),
        Err(_) => return err(accounting_database_error()),
    };
    let (for_revision, recorded_by_user, recorded_by_name, readings_json) = submitted;

    let self_review = match recorded_by_user {
        Some(submitter) => submitter == actor_id,
        // Legacy revisions carry only the recorded display name.
        None => recorded_by_name.trim().eq_ignore_ascii_case(user.display_name.trim()),
    };
    if self_review {
        return err(forbidden());
    }

    if new_status.starts_with("accepted") {
        let decoded = serde_json::from_str::<serde_json::Value>(&readings_json).and_then(|value| match value {
            serde_json::Value::String(inner) => serde_json::from_str::<Vec<Measurement>>(&inner),
            other => serde_json::from_value(other),
        });
        let readings = match decoded { Ok(r) => r, Err(_) => return err(accounting_database_error()) };
        let above = !QcLimits::from_env().above_limit(&readings).is_empty();
        if let Err(error) = check_qc_acceptance(&user, above, reason_ok) { return err(error); }
    }

    // Insert review inside the transaction
    let insert_result = sqlx::query(
        "INSERT INTO qc_reviews (id, inspection_id, outcome, reason, recorded_by, recorded_at, for_revision) VALUES ($1, $2, $3, $4, $5, $6, $7)",
    )
    .bind(uuid::Uuid::now_v7())
    .bind(&inspection_id_uuid)
    .bind(&input.outcome)
    .bind(&input.reason)
    .bind(&user.display_name)
    .bind(&now)
    .bind(for_revision)
    .execute(&mut *tx)
    .await;

    if insert_result.is_err() {
        let _ = tx.rollback().await;
        return err(ApiError::new("SERVER_ERROR", "Something went wrong. Nothing was saved.", 500));
    }

    let update_visit = sqlx::query("UPDATE receiving_visits SET qc_status = $1, updated_at = $2, version = version + 1 WHERE id = $3")
        .bind(new_status)
        .bind(&now)
        .bind(&visit_id_uuid)
        .execute(&mut *tx)
        .await;

    if update_visit.is_err() {
        let _ = tx.rollback().await;
        return err(ApiError::new("SERVER_ERROR", "Something went wrong. Nothing was saved.", 500));
    }

    let update_insp = sqlx::query("UPDATE qc_inspections SET qc_status = $1, updated_at = $2 WHERE id = $3")
        .bind(new_status)
        .bind(&now)
        .bind(&inspection_id_uuid)
        .execute(&mut *tx)
        .await;

    if update_insp.is_err() {
        let _ = tx.rollback().await;
        return err(ApiError::new("SERVER_ERROR", "Something went wrong. Nothing was saved.", 500));
    }

    if let Err(error) = add_timeline_event_tx(&mut *tx, Some(&visit_id_uuid), None, &user.display_name, "qc_reviewed", Some(&format!("outcome={}", input.outcome)), "app").await {
        tracing::error!(%error, "Timeline write failed");
        return err(accounting_database_error());
    }

    if tx.commit().await.is_err() {
        return err(ApiError::new("SERVER_ERROR", "Something went wrong. Nothing was saved.", 500));
    }

    let response = match get_inspection_for_visit(&state.pool, &visit_id_uuid).await {
        Some(insp) => ok(insp),
        None => err(not_found()),
    };
    store_idempotency_response(&state.pool, &user.id, &Method::POST, &path, key.as_deref().unwrap_or(""), response).await
}

// ============================================================================
// REPORTS (§5.5)
// ============================================================================

/// GET /reports/overview
pub async fn get_overview(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
) -> Response {
    let user = match require_user(State(state.clone()), headers).await {
        Ok(user) => user,
        Err(response) => return response,
    };
    if user.must_change_password == Some(true) {
        return err(ApiError::new("PASSWORD_CHANGE_REQUIRED", "Change your temporary password before continuing.", 403));
    }
    if !overview_allowed(&user, &state) {
        return err(forbidden());
    }
    let worklist_start = ist_window_start(chrono::Utc::now(), WORKLIST_DAYS);

    let total: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM receiving_visits").fetch_one(&state.pool).await.unwrap_or(0);
    let today: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM receiving_visits WHERE DATE(arrived_at) = CURRENT_DATE").fetch_one(&state.pool).await.unwrap_or(0);
    let on_premises: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM receiving_visits WHERE exit_status = 'on_premises'").fetch_one(&state.pool).await.unwrap_or(0);

    let awaiting_inspection: i64 = sqlx::query_scalar(&format!("SELECT COUNT(*) FROM receiving_visits v
        WHERE {QC_WAITING_PREDICATE}
          AND COALESCE(v.arrived_at, v.created_at) >= $1"))
        .bind(worklist_start).fetch_one(&state.pool).await.unwrap_or(0);
    let in_progress: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM receiving_visits WHERE qc_status = 'in_progress'").fetch_one(&state.pool).await.unwrap_or(0);
    let returned: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM receiving_visits WHERE qc_status = 'returned'").fetch_one(&state.pool).await.unwrap_or(0);
    let awaiting_review: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM receiving_visits WHERE qc_status = 'submitted'").fetch_one(&state.pool).await.unwrap_or(0);
    let decided: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM receiving_visits WHERE qc_status IN ('accepted', 'accepted_with_deduction', 'rejected')").fetch_one(&state.pool).await.unwrap_or(0);

    let needs_tare: i64 = sqlx::query_scalar(&format!("SELECT COUNT(*) FROM receiving_visits
        WHERE {TARE_PENDING_PREDICATE}
          AND COALESCE(arrived_at, created_at) >= $1"))
        .bind(worklist_start).fetch_one(&state.pool).await.unwrap_or(0);
    let ready_to_exit: i64 = sqlx::query_scalar(&format!("SELECT COUNT(*) FROM receiving_visits
        WHERE {EXIT_READY_PREDICATE}
          AND COALESCE(arrived_at, created_at) >= $1"))
        .bind(worklist_start).fetch_one(&state.pool).await.unwrap_or(0);
    let exited_today: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM receiving_visits WHERE exit_status = 'exited' AND DATE(physical_exit_at) = CURRENT_DATE").fetch_one(&state.pool).await.unwrap_or(0);
    let grn_pending: i64 = sqlx::query_scalar(&format!("SELECT COUNT(*) FROM receiving_visits
        WHERE {GRN_PENDING_PREDICATE}"))
        .fetch_one(&state.pool).await.unwrap_or(0);

    let draft: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM document_packages WHERE status = 'draft'").fetch_one(&state.pool).await.unwrap_or(0);
    let with_ho: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM document_packages WHERE status IN ('submitted_to_ho', 'under_ho_review')").fetch_one(&state.pool).await.unwrap_or(0);
    let correction_requested: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM document_packages WHERE status = 'correction_requested'").fetch_one(&state.pool).await.unwrap_or(0);
    let verified: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM document_packages WHERE status = 'verified'").fetch_one(&state.pool).await.unwrap_or(0);
    let with_accounting: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM document_packages WHERE status IN ('with_accounting', 'with_head_accountant', 'accounting_approved')").fetch_one(&state.pool).await.unwrap_or(0);
    let bill_posted: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM document_packages WHERE status = 'bill_posted'").fetch_one(&state.pool).await.unwrap_or(0);

    let approval_pending: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM erp_milestones WHERE milestone_type = 'plant_head_grn_approval' AND status = 'pending'").fetch_one(&state.pool).await.unwrap_or(0);
    let voucher_pending: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM erp_milestones WHERE milestone_type = 'purchase_voucher' AND status = 'pending'").fetch_one(&state.pool).await.unwrap_or(0);
    let posting_pending: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM erp_milestones WHERE milestone_type = 'final_posting' AND status = 'pending'").fetch_one(&state.pool).await.unwrap_or(0);
    let posted: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM erp_milestones WHERE milestone_type = 'final_posting' AND status = 'confirmed'").fetch_one(&state.pool).await.unwrap_or(0);

    let oldest_awaiting_qc = sqlx::query(&format!("SELECT * FROM receiving_visits v
        WHERE {QC_WAITING_PREDICATE}
          AND COALESCE(v.arrived_at, v.created_at) >= $1
        ORDER BY COALESCE(v.arrived_at, v.created_at) ASC LIMIT 5"))
        .bind(worklist_start)
        .fetch_all(&state.pool).await.unwrap_or_default().iter().filter_map(row_to_visit).collect();
    let longest_on_premises = sqlx::query("SELECT * FROM receiving_visits WHERE exit_status = 'on_premises' ORDER BY arrived_at ASC LIMIT 5")
        .fetch_all(&state.pool)
        .await
        .unwrap_or_default()
        .iter()
        .filter_map(row_to_visit)
        .collect();
    let grn_pending_list = sqlx::query(&format!("SELECT * FROM receiving_visits
        WHERE {GRN_PENDING_PREDICATE}
        ORDER BY COALESCE(arrived_at, created_at) ASC LIMIT 5"))
        .fetch_all(&state.pool)
        .await
        .unwrap_or_default()
        .iter()
        .filter_map(row_to_visit)
        .collect();

    ok(OverviewData {
        generated_at: fmt_time(chrono::Utc::now()),
        receiving: OverviewReceiving { total, today, on_premises },
        qc: OverviewQc { awaiting_inspection, in_progress, returned, awaiting_review, decided },
        gate: OverviewGate { needs_tare, ready_to_exit, exited_today, grn_pending },
        documents: OverviewDocuments { draft, with_ho, correction_requested, verified, with_accounting, bill_posted },
        erp: OverviewErp { approval_pending, voucher_pending, posting_pending, posted },
        oldest_awaiting_qc,
        longest_on_premises,
        grn_pending_list,
    })
}

fn append_csv_field(csv: &mut String, value: &str) {
    let formula = value.starts_with(['\t', '\r', '\n'])
        || value.trim_start().starts_with(['=', '+', '-', '@']);
    let quoted = value.contains([',', '"', '\r', '\n']);
    if quoted {
        csv.push('"');
    }
    if formula {
        csv.push('\'');
    }
    for character in value.chars() {
        if character == '"' {
            csv.push('"');
        }
        csv.push(character);
    }
    if quoted {
        csv.push('"');
    }
}

/// GET /reports/receiving.csv
pub async fn export_receiving_csv(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
) -> Response {
    let user = match require_user(State(state.clone()), headers).await {
        Ok(user) => user,
        Err(response) => return response,
    };
    if let Err(error) = authorize(&user, "receiving.csv") {
        return err(error);
    }

    let rows = match sqlx::query(
        "SELECT official_gate_entry_ref, vehicle_number, supplier_display_name, material_display_name,
                qc_status, exit_status, grn_status, created_at
         FROM receiving_visits ORDER BY created_at DESC",
    )
    .fetch_all(&state.pool)
    .await
    {
        Ok(rows) => rows,
        Err(error) => {
            tracing::error!(%error, "Receiving export failed");
            return err(accounting_database_error());
        }
    };

    let mut csv = String::new();
    csv.push_str("officialGateEntryRef,vehicleNumber,supplierDisplayName,materialDisplayName,qcStatus,exitStatus,grnStatus,createdAt\r\n");
    for r in &rows {
        let ref_: String = r.try_get("official_gate_entry_ref").unwrap_or_default();
        let vehicle: String = r.try_get("vehicle_number").unwrap_or_default();
        let supplier: String = r.try_get("supplier_display_name").unwrap_or_default();
        let material: String = r.try_get("material_display_name").unwrap_or_default();
        let qc: String = r.try_get("qc_status").unwrap_or_default();
        let exit: String = r.try_get("exit_status").unwrap_or_default();
        let grn: String = r.try_get("grn_status").unwrap_or_default();
        let created: chrono::DateTime<chrono::Utc> = r.get("created_at");
        let created = created.to_rfc3339_opts(chrono::SecondsFormat::AutoSi, true);
        for (index, field) in [ref_, vehicle, supplier, material, qc, exit, grn, created].iter().enumerate() {
            if index > 0 {
                csv.push(',');
            }
            append_csv_field(&mut csv, field);
        }
        csv.push_str("\r\n");
    }

    let filename = format!("kpmpl-receiving-{}.csv", chrono::Utc::now().format("%Y-%m-%d"));
    let body = csv;
    let response = Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, "text/csv; charset=utf-8")
        .header(header::CONTENT_DISPOSITION, format!("attachment; filename=\"{}\"", filename))
        .body(body)
        .unwrap_or_default()
    .into_response();
    response
}

// ============================================================================
// ADMIN (§5.6)
// ============================================================================

pub async fn list_master_items(State(state): State<Arc<AppState>>, headers: HeaderMap) -> Response {
    let user = match require_user(State(state.clone()), headers).await { Ok(u) => u, Err(r) => return r };
    if let Err(e) = authorize(&user, "admin.users") { return err(e); }
    match sqlx::query_scalar::<_, serde_json::Value>("SELECT to_jsonb(m) FROM master_items m ORDER BY kind, normalized_value")
        .fetch_all(&state.pool).await {
        Ok(items) => ok(items), Err(_) => err(accounting_database_error())
    }
}

#[derive(serde::Deserialize)]
#[serde(rename_all="camelCase",deny_unknown_fields)]
pub struct MasterDecision { approved: bool, active: bool, item_group: Option<String> }

pub async fn review_master_item(State(state): State<Arc<AppState>>, headers: HeaderMap, Path(id): Path<Uuid>,
    ApiJson(input): ApiJson<MasterDecision>) -> Response {
    let user = match require_user(State(state.clone()), headers.clone()).await { Ok(u) => u, Err(r) => return r };
    if let Err(e) = authorize(&user, "admin.users") { return err(e); }
    if let Err(e) = check_write_headers(&Method::PATCH, &headers) { return err(e); }
    match sqlx::query("UPDATE master_items SET approved=$1, active=$2, item_group=coalesce($3,item_group),
        approved_by=CASE WHEN $1 THEN $4 END WHERE id=$5")
        .bind(input.approved).bind(input.active).bind(input.item_group).bind(user.id).bind(id).execute(&state.pool).await {
        Ok(result) if result.rows_affected()==1 => ok(json!({"id":id})),
        Ok(_) => err(not_found()), Err(_) => err(accounting_database_error())
    }
}

/// GET /admin/users
pub async fn list_users(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
) -> Response {
    let user = match require_user(State(state.clone()), headers).await {
        Ok(u) => u,
        Err(r) => return r,
    };
    if let Err(error) = authorize(&user, "admin.users") {
        return err(error);
    }
    let rows = sqlx::query("SELECT * FROM users ORDER BY username").fetch_all(&state.pool).await.unwrap_or_default();
    let users: Vec<User> = rows.iter().filter_map(user_row_to_user).collect();
    ok(users)
}

/// POST /admin/users
pub async fn create_user(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    ApiJson(input): ApiJson<CreateUserInput>,
) -> Response {
    let user = match require_user(State(state.clone()), headers.clone()).await {
        Ok(u) => u,
        Err(r) => return r,
    };
    if let Err(error) = authorize(&user, "admin.users") {
        return err(error);
    }
    if let Err(e) = check_write_headers(&Method::POST, &headers) {
        return err(e);
    }

    let exists: Option<i64> = sqlx::query_scalar("SELECT COUNT(*) FROM users WHERE username = $1")
        .bind(&input.username)
        .fetch_optional(&state.pool)
        .await
        .ok()
        .flatten();
    if exists.unwrap_or(0) > 0 {
        let mut fields = HashMap::new();
        fields.insert("username".to_string(), "Username already exists.".to_string());
        return err(validation("Username already exists.", fields));
    }

    let now = chrono::Utc::now();
    let id = uuid::Uuid::now_v7();
    let temp_pw = random_password(12);
    let salt = uuid::Uuid::now_v7().to_string();
    let pw_hash = match auth::hash_password(&temp_pw, &salt) {
        Ok(h) => h,
        Err(e) => {
            tracing::error!("hash_password failed: {e:?}");
            return err(ApiError::new("SERVER_ERROR", "Something went wrong. Nothing was saved.", 500));
        }
    };

    if let Err(e) = sqlx::query(
        "INSERT INTO users (id, username, password_hash, password_salt, display_name, roles_json, synthetic, active, must_change_password, created_at, updated_at) VALUES ($1, $2, $3, $4, $5, $6, false, true, true, $7, $8)",
    )
    .bind(&id)
    .bind(&input.username)
    .bind(&pw_hash)
    .bind(&salt)
    .bind(&input.display_name)
    .bind(serde_json::to_string(&input.roles).unwrap_or_else(|_| "[]".to_string()))
    .bind(&now)
    .bind(&now)
    .execute(&state.pool)
    .await {
        tracing::error!("database write failed: {e:?}");
        return err(ApiError::new("SERVER_ERROR", "Something went wrong. Nothing was saved.", 500));
    }

    let created_user = CreatedUser {
        user: User {
            id: id.to_string(),
            username: input.username,
            display_name: input.display_name,
            roles_json: serde_json::to_string(&input.roles).unwrap_or_else(|_| "[]".to_string()),
            synthetic: false,
            active: true,
            must_change_password: Some(true),
        },
        temporary_password: Some(temp_pw),
    };
    created(created_user)
}

/// PATCH /admin/users/{id}
pub async fn update_user(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Path(id): Path<String>,
    ApiJson(input): ApiJson<UpdateUserInput>,
) -> Response {
    let user = match require_user(State(state.clone()), headers.clone()).await {
        Ok(u) => u,
        Err(r) => return r,
    };
    if let Err(error) = authorize(&user, "admin.users") {
        return err(error);
    }
    if let Err(e) = check_write_headers(&Method::PATCH, &headers) {
        return err(e);
    }

    let id_uuid = match Uuid::parse_str(&id) {
        Ok(u) => u,
        Err(_) => return err(not_found()),
    };
    if let Some(target) = sqlx::query_scalar::<_, String>("SELECT username FROM users WHERE id = $1")
        .bind(id_uuid).fetch_optional(&state.pool).await.ok().flatten()
    {
        let demotes = input.roles.as_ref().is_some_and(|r| !r.iter().any(|x| x == "admin"));
        if is_breakglass(&target) && (input.active == Some(false) || demotes) {
            return err(ApiError::new("CONFLICT", "The break-glass admin can't be disabled or lose the admin role here. Unset KPMPL_BREAKGLASS_USER first.", 409));
        }
    }
    let now = chrono::Utc::now();
    if let Some(display_name) = &input.display_name {
        if let Err(e) = sqlx::query("UPDATE users SET display_name = $1, updated_at = $2 WHERE id = $3")
            .bind(display_name)
            .bind(&now)
            .bind(&id_uuid)
            .execute(&state.pool)
            .await {
            tracing::error!("database write failed: {e:?}");
            return err(ApiError::new("SERVER_ERROR", "Something went wrong. Nothing was saved.", 500));
        }
    }
    if let Some(roles) = &input.roles {
        if let Err(e) = sqlx::query("UPDATE users SET roles_json = $1, updated_at = $2 WHERE id = $3")
            .bind(serde_json::to_string(roles).unwrap_or_else(|_| "[]".to_string()))
            .bind(&now)
            .bind(&id_uuid)
            .execute(&state.pool)
            .await {
            tracing::error!("database write failed: {e:?}");
            return err(ApiError::new("SERVER_ERROR", "Something went wrong. Nothing was saved.", 500));
        }
    }
    if let Some(active) = input.active {
        if let Err(e) = sqlx::query("UPDATE users SET active = $1, updated_at = $2 WHERE id = $3")
            .bind(active)
            .bind(&now)
            .bind(&id_uuid)
            .execute(&state.pool)
            .await {
            tracing::error!("database write failed: {e:?}");
            return err(ApiError::new("SERVER_ERROR", "Something went wrong. Nothing was saved.", 500));
        }
        if !active {
            let _ = auth::revoke_all_sessions(&state.pool, &id).await;
        }
    }

    let row: Option<sqlx::postgres::PgRow> = sqlx::query("SELECT * FROM users WHERE id = $1").bind(&id_uuid).fetch_optional(&state.pool).await.ok().flatten();
    match row.and_then(|r| user_row_to_user(&r)) {
        Some(u) => ok(u),
        None => err(not_found()),
    }
}

/// POST /admin/users/{id}/reset-password
pub async fn admin_reset_password(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Response {
    let user = match require_user(State(state.clone()), headers.clone()).await {
        Ok(u) => u,
        Err(r) => return r,
    };
    if let Err(error) = authorize(&user, "admin.users") {
        return err(error);
    }
    let (path, key) = match check_write_headers(&Method::POST, &headers) {
        Ok(pk) => pk,
        Err(e) => return err(e),
    };
    if let Some(ref key_str) = key {
        match idempotency_check(&state.pool, &user.id, "POST", &path, key_str).await {
            Ok(Some((status, body))) => return replay_idempotent_response(status, &body),
            Ok(None) => {}
            Err(e) => return err(e),
        }
    }

    let id_uuid = match Uuid::parse_str(&id) {
        Ok(u) => u,
        Err(_) => return err(not_found()),
    };
    let temp_pw = random_password(12);
    let salt = uuid::Uuid::now_v7().to_string();
    let pw_hash = match auth::hash_password(&temp_pw, &salt) {
        Ok(h) => h,
        Err(e) => {
            tracing::error!("hash_password failed: {e:?}");
            return err(ApiError::new("SERVER_ERROR", "Something went wrong. Nothing was saved.", 500));
        }
    };
    let now = chrono::Utc::now();

    let mut tx = match state.pool.begin().await {
        Ok(t) => t,
        Err(_) => return err(ApiError::new("SERVER_ERROR", "Something went wrong. Nothing was saved.", 500)),
    };

    if let Err(e) = sqlx::query("UPDATE users SET password_hash = $1, password_salt = $2, must_change_password = true, updated_at = $3 WHERE id = $4")
        .bind(&pw_hash)
        .bind(&salt)
        .bind(&now)
        .bind(&id_uuid)
        .execute(&mut *tx)
        .await {
        tracing::error!("database write failed: {e:?}");
        return err(ApiError::new("SERVER_ERROR", "Something went wrong. Nothing was saved.", 500));
    }

    if auth::revoke_all_sessions(&mut *tx, &id).await.is_err() || tx.commit().await.is_err() {
        return err(accounting_database_error());
    }

    let response = ok(TemporaryPasswordResult { temporary_password: temp_pw });
    store_idempotency_response(&state.pool, &user.id, &Method::POST, &path, key.as_deref().unwrap_or(""), response).await
}

// ============================================================================
// DOCUMENT PACKAGES (§5.7)
// ============================================================================

/// GET /document-packages
pub async fn list_packages(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Query(q): Query<WorkListQuery>,
) -> Response {
    let offset = match q.offset() { Ok(n) => n, Err(e) => return err(e) };
    let user = match require_user(State(state.clone()), headers).await {
        Ok(user) => user,
        Err(response) => return response,
    };
    if let Err(error) = authorize(&user, "docs.view") {
        return err(error);
    }
    let search = q.search.as_deref().unwrap_or("").split_whitespace().collect::<Vec<_>>().join(" ");
    const MATCH: &str = "($1 = '' OR strpos(lower(regexp_replace(concat_ws(' ',p.package_ref,p.invoice_ref,p.supplier_display_name),'[[:space:]]+',' ','g')),lower($1)) > 0)";
    let since = q.since_days.filter(|days| *days > 0)
        .map(|days| ist_window_start(chrono::Utc::now(), days));
    let count_sql = format!("SELECT status, count(*) FROM document_packages p WHERE {MATCH} AND ($2::timestamptz IS NULL OR p.created_at >= $2) GROUP BY status");
    let counts = match sqlx::query_as::<_, (String, i64)>(&count_sql).bind(&search).bind(since).fetch_all(&state.pool).await {
        Ok(rows) => rows.into_iter().collect(),
        Err(_) => return err(ApiError::new("SERVER_ERROR", "Unable to count packages.", 500)),
    };
    let sort = match q.sort.as_deref() {
        Some("oldest") => "p.created_at ASC",
        Some("gateEntry") => "(SELECT min(v.official_gate_entry_ref) FROM package_visits pv JOIN receiving_visits v ON v.id=pv.visit_id WHERE pv.package_id=p.id) ASC",
        Some("vehicle") => "(SELECT min(v.vehicle_number) FROM package_visits pv JOIN receiving_visits v ON v.id=pv.visit_id WHERE pv.package_id=p.id) ASC",
        Some("supplier") => "lower(p.supplier_display_name) ASC",
        _ => "p.created_at DESC",
    };
    let sql = format!("SELECT p.* FROM document_packages p WHERE {MATCH} AND ($2::timestamptz IS NULL OR p.created_at >= $2) AND (cardinality($3::text[])=0 OR p.status=ANY($3)) ORDER BY {sort}, p.id LIMIT $4 OFFSET $5");
    let rows = match sqlx::query(&sql).bind(&search).bind(since).bind(q.statuses()).bind(q.limit()).bind(offset).fetch_all(&state.pool).await {
        Ok(rows) => rows,
        Err(_) => return err(ApiError::new("SERVER_ERROR", "Unable to load packages.", 500)),
    };
    let mut packages = Vec::new();
    for r in &rows {
        if let Some(p) = row_to_package_view(&state.pool, r).await.map(|package| package_for_user(package, &user)) {
            packages.push(p);
        }
    }
    q.response(packages, counts)
}

fn package_for_user(mut package: DocumentPackageView, user: &User) -> DocumentPackageView {
    if authorize(user, "accounting.read").is_err() {
        package.package_data.accounting = None;
        package.package_data.accounting_checks = None;
    }
    package
}

/// GET /head-office/cases
pub async fn list_ho_cases(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
) -> Response {
    let user = match require_user(State(state.clone()), headers).await {
        Ok(user) => user,
        Err(response) => return response,
    };
    if let Err(error) = authorize(&user, "ho.inbox") {
        return err(error);
    }
    let rows = sqlx::query("SELECT * FROM document_packages WHERE status IN ('submitted_to_ho', 'under_ho_review', 'correction_requested', 'verified', 'resubmitted', 'returned_to_ho') ORDER BY created_at DESC").fetch_all(&state.pool).await.unwrap_or_default();
    let mut packages = Vec::new();
    for r in &rows {
        if let Some(p) = row_to_package_view(&state.pool, r).await.map(|package| package_for_user(package, &user)) {
            packages.push(p);
        }
    }
    ok(packages)
}

/// GET /accounting/queue
pub async fn list_accounting_queue(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
) -> Response {
    let user = match require_user(State(state.clone()), headers).await {
        Ok(user) => user,
        Err(response) => return response,
    };
    if let Err(error) = authorize(&user, "accounting.inbox") {
        return err(error);
    }
    let rows = match sqlx::query(
        "SELECT * FROM document_packages
         WHERE status IN ('verified', 'with_accounting', 'with_head_accountant', 'accounting_approved', 'bill_posted', 'returned_to_ho')
         ORDER BY created_at DESC",
    ).fetch_all(&state.pool).await {
        Ok(rows) => rows,
        Err(error) => {
            tracing::error!(%error, "Accounting queue lookup failed");
            return err(ApiError::new("SERVER_ERROR", "The accounting queue could not be loaded.", 500));
        }
    };
    let mut packages = Vec::new();
    for row in &rows {
        if let Some(package) = row_to_package_view(&state.pool, row).await.map(|package| package_for_user(package, &user)) {
            packages.push(package);
        }
    }
    ok(packages)
}

/// GET /document-packages/{id}
pub async fn list_head_accountant_cases(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
) -> Response {
    let user = match require_user(State(state.clone()), headers).await {
        Ok(user) => user,
        Err(response) => return response,
    };
    if let Err(error) = authorize(&user, "accounting.head_inbox") {
        return err(error);
    }
    let rows = sqlx::query(
        "SELECT * FROM document_packages WHERE status IN ('with_head_accountant', 'accounting_approved') ORDER BY updated_at",
    ).fetch_all(&state.pool).await;
    let Ok(rows) = rows else { return err(accounting_database_error()) };
    let mut packages = Vec::new();
    for row in &rows {
        if let Some(package) = row_to_package_view(&state.pool, row).await.map(|package| package_for_user(package, &user)) {
            packages.push(package);
        }
    }
    ok(packages)
}

pub async fn accounting_action(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
    ApiJson(input): ApiJson<serde_json::Value>,
) -> Response {
    update_accounting(state, headers, id, input, false).await
}

pub async fn record_accounting_checks(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
    ApiJson(input): ApiJson<serde_json::Value>,
) -> Response {
    update_accounting(state, headers, id, input, true).await
}

fn accounting_database_error() -> ApiError {
    ApiError::new("SERVER_ERROR", "The accounting update could not be saved.", 500)
}

fn accounting_field_error(field: &str, message: &str) -> ApiError {
    validation(message, HashMap::from([(field.to_owned(), message.to_owned())]))
}

fn rupees_to_paise(text: &str) -> Option<i64> {
    let (rupees, decimal) = text.split_once('.').unwrap_or((text, ""));
    if rupees.is_empty() || rupees.len() > 12 || decimal.len() > 2
        || !rupees.bytes().chain(decimal.bytes()).all(|b| b.is_ascii_digit())
    {
        return None;
    }
    let whole = rupees.parse::<i64>().ok()?;
    let fractions = match decimal.len() {
        0 => 0,
        1 => decimal.parse::<i64>().ok()? * 10,
        _ => decimal.parse::<i64>().ok()?,
    };
    Some(whole * 100 + fractions)
}

async fn update_accounting(
    state: Arc<AppState>,
    headers: HeaderMap,
    id: Uuid,
    input: serde_json::Value,
    recording_checks: bool,
) -> Response {
    let user = match require_user(State(state.clone()), headers.clone()).await {
        Ok(user) => user,
        Err(response) => return response,
    };
    let is_head = authorize(&user, "accounting.approve").is_ok();
    let action = if recording_checks {
        "record_checks"
    } else {
        input["kind"].as_str().unwrap_or("")
    };
    let capability = match action {
        "record_checks" => "accounting.checks",
        "approve_accounting" | "return_to_ho" | "return_to_accountant" | "post_bill" => "accounting.approve",
        "start_accounting" | "submit_to_head_accountant" | "record_amounts" | "correct_accounting" => "accounting.review",
        _ => return err(accounting_field_error("kind", "Unknown accounting action.")),
    };
    if let Err(error) = authorize(&user, capability) {
        return err(error);
    }
    let (_, key) = match check_write_headers(&Method::POST, &headers) {
        Ok(result) => result,
        Err(error) => return err(error),
    };
    let path = if recording_checks {
        format!("/accounting/cases/{id}/checks")
    } else {
        format!("/document-packages/{id}/accounting")
    };
    if let Some(ref key) = key {
        match idempotency_check(&state.pool, &user.id, "POST", &path, key).await {
            Ok(Some((status, body))) => return replay_idempotent_response(status, &body),
            Ok(None) => {}
            Err(error) => return err(error),
        }
    }
    let expected_version = headers.get(header::IF_MATCH).and_then(|value| value.to_str().ok())
        .and_then(|value| value.parse::<i32>().ok());
    let Ok(mut tx) = state.pool.begin().await else { return err(accounting_database_error()) };
    let row = sqlx::query(
        "SELECT status, version, accounting_state, accounting_checks FROM document_packages WHERE id = $1 FOR UPDATE",
    ).bind(id).fetch_optional(&mut *tx).await;
    let row = match row {
        Ok(Some(row)) => row,
        Ok(None) => return err(not_found()),
        Err(_) => return err(accounting_database_error()),
    };
    if expected_version != Some(row.get::<i32, _>("version")) {
        return err(version_conflict());
    }
    let mut status = row.get::<String, _>("status");
    let mut account: serde_json::Value = row.get::<Option<serde_json::Value>, _>("accounting_state").unwrap_or_default();
    let mut checks: serde_json::Value = row.get("accounting_checks");
    let now = chrono::Utc::now();
    let user_id = user.id.as_str();
    let text = |key: &str| input[key].as_str().map(str::trim).unwrap_or("");
    let rule = |message: &str| err(ApiError::new("DOMAIN_RULE", message, 409));
    let check_kinds = ["bill_passed", "gst_checked", "tds_checked"];
    let valid_checks = |passed: bool| check_kinds.iter().all(|kind| {
        checks[0]["checks"].as_array().into_iter().flatten()
            .any(|check| check["type"] == *kind &&
                (check["status"] == "ok" || (!passed && check["status"] == "issue")))
    });
    let prepared_by_user = account["startedUserId"] == user_id || account["submittedUserId"] == user_id;
    let writable_details = status == "with_accounting" || (status == "with_head_accountant" && is_head);
    match action {
        "start_accounting" if status == "verified" => {
            account = json!({
                "stage": "with_accountant", "accountingRef": account["accountingRef"],
                "accountantNote": account["accountantNote"], "headAccountantNote": account["headAccountantNote"],
                "startedBy": user.display_name, "startedAt": now, "startedUserId": user_id,
                "submittedBy": null, "submittedAt": null, "approvedBy": null, "approvedAt": null,
                "postedBy": null, "postedAt": null, "amounts": account["amounts"],
                "corrections": account["corrections"].as_array().cloned().unwrap_or_default(),
            });
            checks = json!([]);
            status = "with_accounting".to_owned();
        }
        "record_checks" if status == "with_accounting" && account.is_object() => {
            let Some(entries) = input["checks"].as_array().filter(|entries| entries.len() == 3) else {
                return err(accounting_field_error("checks", "Provide the three accounting checks."));
            };
            let mut recorded = Vec::new();
            for kind in check_kinds {
                let Some(entry) = entries.iter().find(|entry| entry["type"] == kind) else {
                    return err(accounting_field_error("checks", "Each accounting check must be present once."));
                };
                let outcome = entry["status"].as_str().unwrap_or("");
                let note = entry["note"].as_str().map(str::trim).filter(|note| !note.is_empty());
                if !matches!(outcome, "pending" | "ok" | "issue") || (outcome == "issue" && note.is_none())
                    || note.is_some_and(|note| note.len() > 500)
                {
                    return err(accounting_field_error(kind, "Select a valid check result and give a short note for an issue."));
                }
                recorded.push(json!({
                    "type": kind, "status": outcome, "note": note.filter(|_| outcome == "issue"),
                    "checkedBy": (outcome != "pending").then_some(&user.display_name),
                    "checkedAt": (outcome != "pending").then_some(now),
                }));
            }
            checks = json!([{ "id": Uuid::now_v7(), "checks": recorded, "checkedBy": user.display_name, "checkedAt": now }]);
        }
        "record_amounts" if writable_details && account.is_object() => {
            let keys = ["invoiceAmount", "gstAmount", "tdsAmount"];
            let mut values = Vec::new();
            for key in keys {
                let Some(value) = rupees_to_paise(text(key)) else {
                    return err(accounting_field_error(key, "Enter a non-negative rupee amount with at most two decimal places."));
                };
                values.push(value);
            }
            let net = values[0] + values[1] - values[2];
            if net < 0 {
                return err(accounting_field_error("tdsAmount", "TDS cannot exceed the invoice amount plus GST."));
            }
            let previous = account["amounts"].clone();
            let mut amounts = json!({});
            for (key, value) in keys.into_iter().chain(["netPayable"]).zip(values.into_iter().chain([net])) {
                amounts[key] = json!(format!("{}.{:02}", value / 100, value % 100));
            }
            if previous.is_object() && previous != amounts {
                if text("reason").is_empty() || text("reason").len() > 500 {
                    return err(accounting_field_error("reason", "Enter a reason for the amount correction."));
                }
                if let Some(corrections) = account["corrections"].as_array_mut() {
                    corrections.extend(keys.into_iter().filter(|key| previous[*key] != amounts[*key]).map(|key| json!({
                        "id": Uuid::now_v7(), "field": key, "oldValue": previous[key], "newValue": amounts[key],
                        "reason": text("reason"), "correctedBy": user.display_name, "correctedAt": now,
                    })));
                }
            }
            account["amounts"] = amounts;
        }
        "correct_accounting" if writable_details && account.is_object() => {
            let field = text("field");
            let value = text("value");
            if !matches!(field, "accountingRef" | "accountantNote" | "headAccountantNote")
                || (field == "headAccountantNote" && !is_head) {
                return err(forbidden());
            }
            if (field == "accountingRef" && (value.is_empty() || value.len() > 40)) || value.len() > 1000 {
                return err(accounting_field_error("value", "Enter a valid accounting value."));
            }
            let previous = account[field].clone();
            if previous.as_str() == Some(value) {
                return rule("The value is already recorded.");
            }
            if previous.as_str().is_some_and(|old| !old.trim().is_empty()) {
                if text("reason").is_empty() || text("reason").len() > 500 {
                    return err(accounting_field_error("reason", "Enter a reason for the correction."));
                }
                if let Some(corrections) = account["corrections"].as_array_mut() {
                    corrections.push(json!({
                        "id": Uuid::now_v7(), "field": field, "oldValue": previous, "newValue": value,
                        "reason": text("reason"), "correctedBy": user.display_name, "correctedAt": now,
                    }));
                }
            }
            account[field] = json!(value);
        }
        "submit_to_head_accountant" if status == "with_accounting" && account.is_object() => {
            if !valid_checks(false) || !account["amounts"].is_object() {
                return rule("Record all accounting checks and amounts before handing over.");
            }
            if input["confirmComplete"] != true || text("accountantNote").len() > 1000 {
                return err(accounting_field_error("confirmComplete", "Confirm that the accounting entries are complete."));
            }
            if !text("accountantNote").is_empty() {
                account["accountantNote"] = json!(text("accountantNote"));
            }
            account["stage"] = json!("with_head_accountant");
            account["submittedBy"] = json!(user.display_name);
            account["submittedAt"] = json!(now);
            account["submittedUserId"] = json!(user_id);
            status = "with_head_accountant".to_owned();
        }
        "return_to_accountant" | "return_to_ho" if account.is_object() &&
            (status == "with_head_accountant" || (action == "return_to_ho" && status == "accounting_approved")) => {
            if text("reason").is_empty() || text("reason").len() > 500 {
                return err(accounting_field_error("reason", "Enter a reason for returning this package."));
            }
            if action == "return_to_ho" && !input["failedChecks"].as_array().is_some_and(|entries| !entries.is_empty()) {
                return err(accounting_field_error("failedChecks", "Choose at least one failed check."));
            }
            account["stage"] = json!("with_accountant");
            for field in ["submittedBy", "submittedAt", "submittedUserId", "approvedBy", "approvedAt"] {
                account[field] = serde_json::Value::Null;
            }
            status = if action == "return_to_ho" { "returned_to_ho" } else { "with_accounting" }.to_owned();
        }
        "approve_accounting" if status == "with_head_accountant" && account.is_object() => {
            if prepared_by_user {
                return err(forbidden());
            }
            if !valid_checks(true) || !account["amounts"].is_object() {
                return rule("All accounting checks must pass before approval.");
            }
            if text("headAccountantNote").len() > 1000 {
                return err(accounting_field_error("headAccountantNote", "Keep the note within 1000 characters."));
            }
            if !text("headAccountantNote").is_empty() {
                account["headAccountantNote"] = json!(text("headAccountantNote"));
            }
            account["stage"] = json!("approved");
            account["approvedBy"] = json!(user.display_name);
            account["approvedAt"] = json!(now);
            status = "accounting_approved".to_owned();
        }
        "post_bill" if status == "accounting_approved" && account.is_object() => {
            if prepared_by_user {
                return err(forbidden());
            }
            if !valid_checks(true) {
                return rule("All accounting checks must pass before recording posting.");
            }
            let reference = text("billRef");
            if reference.is_empty() || reference.len() > 40 || text("note").len() > 500 {
                return err(accounting_field_error("billRef", "Enter a valid bill reference and optional short note."));
            }
            let normalized = reference.to_lowercase();
            if sqlx::query("SELECT pg_advisory_xact_lock(hashtext($1))").bind(&normalized).execute(&mut *tx).await.is_err() {
                return err(accounting_database_error());
            }
            match sqlx::query_scalar::<_, bool>(
                "SELECT EXISTS (SELECT 1 FROM document_packages WHERE status = 'bill_posted' AND lower(btrim(accounting_state->>'accountingRef')) = $1)",
            ).bind(&normalized).fetch_one(&mut *tx).await {
                Ok(false) => {}
                Ok(true) => return rule("That bill reference is already recorded as posted."),
                Err(_) => return err(accounting_database_error()),
            }
            account["stage"] = json!("posted");
            account["accountingRef"] = json!(reference);
            account["postedBy"] = json!(user.display_name);
            account["postedAt"] = json!(now);
            status = "bill_posted".to_owned();
        }
        _ => return rule("This action is unavailable at the current accounting step."),
    }
    let saved = sqlx::query(
        "UPDATE document_packages SET status = $1, accounting_state = $2, accounting_checks = $3,
         updated_at = $4, version = version + 1 WHERE id = $5 RETURNING *",
    ).bind(status).bind(account).bind(checks).bind(now).bind(id).fetch_one(&mut *tx).await;
    let Ok(saved) = saved else { return err(accounting_database_error()) };
    let detail = [text("reason"), text("note")].into_iter().find(|value| !value.is_empty());
    if let Err(error) = add_timeline_event_tx(&mut *tx, None, Some(&id), &user.display_name, action, detail, "app").await {
        tracing::error!(%error, "Timeline write failed");
        return err(accounting_database_error());
    }
    if tx.commit().await.is_err() { return err(accounting_database_error()); }
    let response = match row_to_package_view(&state.pool, &saved).await.map(|package| package_for_user(package, &user)) {
        Some(package) => ok(package),
        None => err(accounting_database_error()),
    };
    store_idempotency_response(&state.pool, &user.id, &Method::POST, &path, key.as_deref().unwrap_or(""), response).await
}

/// GET /document-packages/{id} — `?fresh=1` reads DataMan again instead of the last good read.
pub async fn get_package(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Query(params): Query<HashMap<String, String>>,
) -> Response {
    let user = match require_user(State(state.clone()), headers).await {
        Ok(user) => user,
        Err(response) => return response,
    };
    if let Err(error) = authorize(&user, "docs.view") {
        return err(error);
    }
    let id_uuid = match Uuid::parse_str(&id) {
        Ok(u) => u,
        Err(_) => return err(not_found()),
    };
    let row: Option<sqlx::postgres::PgRow> = sqlx::query("SELECT * FROM document_packages WHERE id = $1").bind(&id_uuid).fetch_optional(&state.pool).await.ok().flatten();
    match row {
        Some(r) => match row_to_package_view(&state.pool, &r).await.map(|package| package_for_user(package, &user)) {
            Some(package) => {
                if params.get("local").is_some_and(|value| value == "1") {
                    return ok(package);
                }
                let fresh = params.get("fresh").is_some_and(|value| value == "1" || value == "true");
                let gate_ids: Vec<String> = package.visits.iter().map(|visit| visit.official_gate_entry_ref.clone()).collect();
                // The last good read is kept for two minutes: this page re-loads every minute
                // while it is open, and each load waited on DataMan for 2–10 s.
                let read = match &state.erp {
                    Some(erp) => erp.package_sources(&gate_ids, fresh).await,
                    None => crate::erp::PackageSources { links: Vec::new(), read_at: chrono::Utc::now(), stale: false },
                };
                let mut response = json!(package);
                response["dataManSources"] = json!(read.links);
                response["dataManReadAt"] = json!(read.read_at.to_rfc3339());
                response["dataManStale"] = json!(read.stale);
                ok(response)
            }
            None => err(not_found()),
        },
        None => err(not_found()),
    }
}

const DOCUMENT_CATEGORIES: [&str; 6] = [
    "supplier_invoice", "factory_grn", "weighbridge_slip", "qc_slip", "supporting_bill", "eway_bill",
];

const REQUIRED_DOCUMENT_CATEGORIES: &[&str] = &["supplier_invoice", "factory_grn", "weighbridge_slip"];

/// U4: history shows document names, not their internal codes.
fn document_labels(text: &str) -> String {
    const LABELS: [(&str, &str); 6] = [
        ("supplier_invoice", "Supplier invoice"), ("factory_grn", "Factory GRN"),
        ("weighbridge_slip", "Weighbridge slip"), ("qc_slip", "QC slip"),
        ("supporting_bill", "Supporting bill"), ("eway_bill", "E-way bill"),
    ];
    // Older rows carried " user_id=<uuid>"; the actor column already names the person.
    let cleaned: String = text.split(' ').filter(|w| !w.starts_with("user_id=")).collect::<Vec<_>>().join(" ");
    LABELS.iter().fold(cleaned, |acc, (code, label)| acc.replace(code, label))
}

#[cfg(test)]
mod finding_tests {
    use super::*;
    #[ignore = "requires disposable PostgreSQL"]
    #[sqlx::test(migrations = "../../migrations")]
    async fn synced_spare_is_unapproved(pool: PgPool) -> sqlx::Result<()> {
        let spare = "QA-R63-BEARING 6206";
        sqlx::query("INSERT INTO reference_data (kind,value) VALUES ('material',$1)")
            .bind(spare).execute(&pool).await?;
        assert!(!known_master_value(&pool, "material", spare).await.unwrap());
        let approved: bool = sqlx::query_scalar("SELECT approved FROM master_items WHERE value=$1").bind(spare).fetch_one(&pool).await?;
        assert!(!approved);
        for (active, group, expected) in [(true,"stores",false),(true,"raw material",true),(false,"raw material",false)] {
            sqlx::query("UPDATE master_items SET approved=true,active=$1,item_group=$2 WHERE value=$3")
                .bind(active).bind(group).bind(spare).execute(&pool).await?;
            assert_eq!(approved_master_values(&pool,"material").await.unwrap().iter().any(|v| v==spare),expected);
            assert_eq!(known_master_value(&pool,"material",spare).await.unwrap(),expected);
        }
        Ok(())
    }

    #[test]
    fn master_list_is_cleaned() {
        let raw = vec!["".into(), "\tSuction Couch Tube".into(), "  SS MESH 40".into(), "ss mesh 40".into(), "A\u{202E}B".into(), "Kraft  Waste".into()];
        assert_eq!(clean_master_list(raw), vec!["Kraft Waste", "SS MESH 40", "Suction Couch Tube"]);
    }
    #[test]
    fn qc_roles_against_each_outcome() {
        for role in ROLE_MATRIX.as_ref().unwrap().roles.keys() {
            let user = User { id: "QA-R63-user".into(), username: "QA-R63-user".into(), display_name: "QA-R63-user".into(),
                roles_json: json!([role]).to_string(), active: true, synthetic: true, must_change_password: None };
            if role == "qc_manager" {
                let error = check_qc_acceptance(&user,true,true).unwrap_err();
                assert_eq!(error.status, 403);
                assert_eq!(error.code, "ABOVE_LIMIT_NEEDS_PLANT_HEAD");
                assert_eq!(error.message, "This load is above the limit. Plant Head must accept it.");
            }
            for outcome in ["accepted", "accepted_with_deduction", "returned", "rejected"] {
                for above in [false,true] {
                    let allowed = authorize(&user,"qc.decide").is_ok() && (!outcome.starts_with("accepted") || check_qc_acceptance(&user,above,true).is_ok());
                    let expected = role == "plant_head" || (matches!(role.as_str(),"qc_manager"|"qc_reviewer") && (!above || !outcome.starts_with("accepted")));
                    assert_eq!(allowed, expected, "{role} {outcome} {above}");
                }
            }
            assert!(check_qc_acceptance(&user,true,false).is_err());
        }
    }
    #[test]
    fn history_hides_user_ids() {
        let d = document_labels("type=plant_head_grn_approval action=confirm ref=QA-PH user_id=17c0839a-92d9-4966-9623-b495267ebba1");
        assert!(!d.contains("user_id"));
        assert!(document_labels("missing qc_slip").contains("QC slip"));
    }
    #[test]
    fn picker_materials_drop_stores_markers() {
        // Round 6.2 check 1: ". Power Contactor" / "=V BELT" style stores items are not offered.
        let raw = vec![". Power Contactor(3RT1036-1A)".into(), "= V BELT SPA-4000".into(), "WASTE PAPER".into(), "0.5HP PUMP".into()];
        assert_eq!(picker_materials(raw), vec!["WASTE PAPER", "0.5HP PUMP"]);
    }
    #[test]
    fn plate_sort_alias_matches_vehicle() {
        let mut q = VisitListQuery { gate_entry_no: None, gate_work: None, search: None, exit_status: None, grn_status: None, page: None, page_size: None, since_days: None, sort: Some("plate".into()) };
        assert!(check_visit_list_query(&q, &[]).is_ok());
        assert_eq!(visit_sort_order("plate"), visit_sort_order("vehicle"));
        q.sort = Some("unknown".into());
        let error = check_visit_list_query(&q, &[]).unwrap_err();
        assert!(error.contains("plate") && error.contains("vehicle"));
    }

    #[test]
    fn receiving_date_windows_use_ist_calendar_midnight() {
        let now = chrono::DateTime::parse_from_rfc3339("2026-12-09T01:00:00Z").unwrap().to_utc();
        let today = chrono::DateTime::parse_from_rfc3339("2026-12-08T18:30:00Z").unwrap().to_utc();
        let week = chrono::DateTime::parse_from_rfc3339("2026-12-02T18:30:00Z").unwrap().to_utc();
        assert_eq!(ist_window_start(now, 1), today);
        assert_eq!(ist_window_start(now, 7), week);
    }

    #[test]
    fn visit_sort_is_allow_listed() {
        // Round 6.2 check 18: only fixed sort keys; anything else is a 400.
        let mut q = VisitListQuery { gate_entry_no: None, gate_work: None, search: None, exit_status: None, grn_status: None, page: None, page_size: None, since_days: None, sort: Some("supplier".into()) };
        assert!(check_visit_list_query(&q, &[]).is_ok());
        assert_eq!(visit_sort_order("oldest"), "COALESCE(arrived_at, created_at) ASC, id ASC");
        assert_eq!(visit_sort_order("newest"), "COALESCE(arrived_at, created_at) DESC, official_gate_entry_ref ASC");
        q.sort = Some("created_at; DROP TABLE x".into());
        assert!(check_visit_list_query(&q, &[]).is_err());
        q.sort = None;
        assert!(check_visit_list_query(&q, &[]).is_ok());
    }
}

fn editable_package_status(status: &str) -> Result<(), ApiError> {
    if matches!(status, "draft" | "ready_for_gate_check" | "correction_requested") {
        Ok(())
    } else {
        Err(ApiError::new("CONFLICT", "This package is no longer editable.", 409))
    }
}

// Lock selected visits in a stable order before checking for an existing package link.
async fn eligible_package_supplier(
    tx: &mut sqlx::PgConnection,
    visit_ids: &[String],
    package_id: Uuid,
    allow_handwritten: bool,
) -> Result<String, ApiError> {
    let ids = visit_ids.iter().map(|id| Uuid::parse_str(id)).collect::<Result<Vec<_>, _>>()
        .map_err(|_| gate_rule("Every linked visit must be a valid receiving visit."))?;
    if ids.is_empty() || ids.iter().collect::<std::collections::HashSet<_>>().len() != ids.len() {
        return Err(gate_rule("Choose one or more distinct receiving visits."));
    }
    let visits: Vec<(String, String, String, bool, bool)> = sqlx::query_as(
        "SELECT supplier_display_name, qc_status, exit_status,
            grn_status='reference_recorded' AND NULLIF(trim(official_grn_ref),'') IS NOT NULL
              AND NOT kpmpl_grn_exception_blocks(id,official_grn_ref),
            grn_status='handwritten_recorded' AND NULLIF(trim(handwritten_grn_ref),'') IS NOT NULL
              AND NOT kpmpl_grn_exception_blocks(id,handwritten_grn_ref)
         FROM receiving_visits WHERE id = ANY($1) ORDER BY id FOR UPDATE",
    ).bind(&ids).fetch_all(&mut *tx).await.map_err(|_| accounting_database_error())?;
    if visits.len() != ids.len() || visits.iter().any(|(_, qc, exit, ..)|
        !matches!(qc.as_str(), "accepted" | "accepted_with_deduction") || exit != "exited") {
        return Err(gate_rule("Every linked visit needs QC acceptance and exit."));
    }
    if visits.iter().any(|(_, _, _, official, paper)| !official && !(allow_handwritten && *paper)) {
        return Err(gate_rule(if allow_handwritten { "Record a GRN for every truck before making a package." }
            else { "Record the official GRN No. from DataMan for every truck before making a package." }));
    }
    let Some((supplier, ..)) = visits.first() else {
        return Err(gate_rule("Choose at least one receiving visit."));
    };
    if supplier.trim().is_empty() || visits.iter().any(|(name, ..)| {
        !name.trim().eq_ignore_ascii_case(supplier.trim())
    }) {
        return Err(gate_rule("Every linked visit must have the same supplier."));
    }
    let already_linked: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM package_visits WHERE package_id <> $1 AND visit_id = ANY($2))",
    ).bind(package_id).bind(ids).fetch_one(tx).await.map_err(|_| accounting_database_error())?;
    if already_linked {
        return Err(gate_rule("A selected visit is already linked to another package."));
    }
    Ok(supplier.clone())
}

/// V-3 (R3-M1): supplier invoice number. Trimmed; 1-50 characters of
/// A-Z a-z 0-9 / - _ . and inner spaces; NUL, control and bidi characters
/// are refused with 422 (never a 500).
pub(crate) fn validate_invoice_ref(raw: &str) -> Result<String, ApiError> {
    let v = raw.trim();
    let bad = |msg: &str| accounting_field_error("invoiceRef", msg);
    if v.is_empty() {
        return Err(bad("Enter the supplier invoice number."));
    }
    if v.chars().count() > 50 {
        return Err(bad("Keep the invoice number to 50 characters or fewer."));
    }
    if !v.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '/' | '-' | '_' | '.' | ' ')) {
        return Err(bad("Use only letters, numbers, spaces and / - _ . in the invoice number."));
    }
    if !v.chars().any(|c| c.is_ascii_alphanumeric()) {
        return Err(bad("The invoice number must contain a letter or number."));
    }
    Ok(v.to_string())
}

/// V-3: the same invoice number can't be used twice for one supplier in one
/// financial year (1 April to 31 March, IST).
async fn invoice_ref_taken(
    tx: &mut sqlx::PgConnection,
    supplier: &str,
    invoice: &str,
    exclude: Uuid,
) -> Result<bool, ApiError> {
    sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS (SELECT 1 FROM document_packages
          WHERE id <> $3 AND lower(trim(coalesce(supplier_display_name, ''))) = lower(trim($1))
            AND upper(trim(invoice_ref)) = upper($2)
            AND date_trunc('year', (created_at AT TIME ZONE 'Asia/Kolkata') - interval '3 months')
              = date_trunc('year', (now() AT TIME ZONE 'Asia/Kolkata') - interval '3 months'))",
    )
    .bind(supplier).bind(invoice).bind(exclude)
    .fetch_one(&mut *tx).await
    .map_err(|_| accounting_database_error())
}

/// POST /document-packages
pub async fn create_package(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    ApiJson(input): ApiJson<CreatePackageInput>,
) -> Response {
    let user = match require_user(State(state.clone()), headers.clone()).await {
        Ok(u) => u,
        Err(r) => return r,
    };
    if let Err(error) = authorize(&user, "docs.prepare") {
        return err(error);
    }
    let (path, key) = match check_write_headers(&Method::POST, &headers) {
        Ok(pk) => pk,
        Err(e) => return err(e),
    };
    if let Some(ref key_str) = key {
        match idempotency_check(&state.pool, &user.id, "POST", &path, key_str).await {
            Ok(Some((status, body))) => return replay_idempotent_response(status, &body),
            Ok(None) => {}
            Err(e) => return err(e),
        }
    }

    if input.visit_ids.is_empty() {
        let mut fields = HashMap::new();
        fields.insert("visitIds".to_string(), "At least one visit is required.".to_string());
        return err(validation("At least one visit is required.", fields));
    }

    let now = chrono::Utc::now();
    let id = uuid::Uuid::now_v7();
    let package_ref = format!("PKG-{:04}", chrono::Utc::now().timestamp() % 10000);
    let mut tx = match state.pool.begin().await {
        Ok(tx) => tx,
        Err(_) => return err(accounting_database_error()),
    };
    let supplier = match eligible_package_supplier(&mut tx, &input.visit_ids, id, state.package_allows_handwritten_grn).await {
        Ok(supplier) => supplier,
        Err(error) => return err(error),
    };
    let visit_ids = json!(&input.visit_ids).to_string();
    let invoice_ref = match input.invoice_ref.as_deref().map(validate_invoice_ref).transpose() {
        Ok(v) => v,
        Err(e) => return err(e),
    };
    if let Some(inv) = &invoice_ref {
        let supplier_name: String = supplier.clone();
        match invoice_ref_taken(&mut tx, &supplier_name, inv, id).await {
            Ok(true) => return err(ApiError::new("INVOICE_DUPLICATE", "This invoice number is already used for this supplier in this financial year.", 409)),
            Ok(false) => {}
            Err(e) => return err(e),
        }
    }

    let insert_result = sqlx::query(
        "INSERT INTO document_packages (id, package_ref, visit_ids_json, invoice_ref, supplier_display_name, status, checklist_version, created_by, created_at, updated_at, version) VALUES ($1, $2, $3, $4, $5, 'draft', '1', $6, $7, $8, 1)",
    )
    .bind(&id)
    .bind(&package_ref)
    .bind(visit_ids)
    .bind(&invoice_ref)
    .bind(&supplier)
    .bind(&user.id)
    .bind(&now)
    .bind(&now)
    .execute(&mut *tx)
    .await;

    if insert_result.is_err() {
        return err(ApiError::new("SERVER_ERROR", "Something went wrong. Nothing was saved.", 500));
    }

    // Create checklist items for all 6 categories

    for cat in &DOCUMENT_CATEGORIES {
        if sqlx::query("INSERT INTO package_items (id, package_id, category, state, ho_check) VALUES ($1, $2, $3, 'missing', 'unchecked')")
            .bind(uuid::Uuid::now_v7())
            .bind(&id)
            .bind(*cat)
            .execute(&mut *tx)
            .await.is_err() {
            return err(accounting_database_error());
        }
    }

    // Create 3 ERP milestones
    for mt in &["plant_head_grn_approval", "purchase_voucher", "final_posting"] {
        if sqlx::query("INSERT INTO erp_milestones (id, package_id, milestone_type, status, source) VALUES ($1, $2, $3, 'pending', 'manual_staff_confirmation')")
            .bind(uuid::Uuid::now_v7())
            .bind(&id)
            .bind(*mt)
            .execute(&mut *tx)
            .await.is_err() {
            return err(accounting_database_error());
        }
    }

    if let Err(error) = add_timeline_event_tx(&mut *tx, None, Some(&id), &user.display_name, "package_created", None, "app").await {
        tracing::error!(%error, "Timeline write failed");
        return err(accounting_database_error());
    }

    if tx.commit().await.is_err() {
        return err(ApiError::new("SERVER_ERROR", "Something went wrong. Nothing was saved.", 500));
    }

    let row: Option<sqlx::postgres::PgRow> = sqlx::query("SELECT * FROM document_packages WHERE id = $1").bind(&id).fetch_optional(&state.pool).await.ok().flatten();
    let response = match row {
        Some(r) => match row_to_package_view(&state.pool, &r).await.map(|package| package_for_user(package, &user)) {
            Some(p) => created(p),
            None => err(not_found()),
        },
        None => err(not_found()),
    };
    store_idempotency_response(&state.pool, &user.id, &Method::POST, &path, key.as_deref().unwrap_or(""), response).await
}

/// PATCH /document-packages/{id}
pub async fn update_package(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Path(id): Path<String>,
    ApiJson(input): ApiJson<UpdatePackageInput>,
) -> Response {
    let user = match require_user(State(state.clone()), headers.clone()).await {
        Ok(u) => u,
        Err(r) => return r,
    };
    if let Err(error) = authorize(&user, "docs.prepare") {
        return err(error);
    }
    let (path, key) = match check_write_headers(&Method::PATCH, &headers) {
        Ok(pk) => pk,
        Err(e) => return err(e),
    };
    if let Some(ref key_str) = key {
        match idempotency_check(&state.pool, &user.id, "PATCH", &path, key_str).await {
            Ok(Some((status, body))) => return replay_idempotent_response(status, &body),
            Ok(None) => {}
            Err(e) => return err(e),
        }
    }

    let expected_version = headers.get("If-Match").and_then(|v| v.to_str().ok()).and_then(|v| v.parse::<i64>().ok());
    let id_uuid = match Uuid::parse_str(&id) {
        Ok(u) => u,
        Err(_) => return err(not_found()),
    };
    let mut tx = match state.pool.begin().await {
        Ok(tx) => tx,
        Err(_) => return err(accounting_database_error()),
    };
    let row = match sqlx::query("SELECT status, version FROM document_packages WHERE id = $1 FOR UPDATE")
        .bind(id_uuid).fetch_optional(&mut *tx).await
    {
        Ok(Some(row)) => row,
        Ok(None) => return err(not_found()),
        Err(_) => return err(accounting_database_error()),
    };
    if let Err(error) = editable_package_status(row.get("status")) {
        return err(error);
    }
    let current_version = i64::from(row.get::<i32, _>("version"));
    if expected_version.is_some_and(|version| version != current_version) {
        return err(version_conflict());
    }
    let now = chrono::Utc::now();

    if let Some(visit_ids) = &input.visit_ids {
        let supplier = match eligible_package_supplier(&mut tx, visit_ids, id_uuid, state.package_allows_handwritten_grn).await {
            Ok(supplier) => supplier,
            Err(error) => return err(error),
        };
        if sqlx::query("UPDATE document_packages SET visit_ids_json = $1, updated_at = $2, version = version + 1, supplier_display_name = $4 WHERE id = $3")
            .bind(json!(visit_ids).to_string())
            .bind(&now)
            .bind(&id_uuid)
            .bind(supplier)
            .execute(&mut *tx)
            .await.is_err() {
            return err(accounting_database_error());
        }
    }
    if let Some(raw_invoice) = &input.invoice_ref {
        let invoice_ref = match validate_invoice_ref(raw_invoice) {
            Ok(v) => v,
            Err(e) => return err(e),
        };
        let supplier_name: String = sqlx::query_scalar("SELECT coalesce(supplier_display_name, '') FROM document_packages WHERE id = $1")
            .bind(id_uuid).fetch_one(&mut *tx).await.unwrap_or_default();
        match invoice_ref_taken(&mut tx, &supplier_name, &invoice_ref, id_uuid).await {
            Ok(true) => return err(ApiError::new("INVOICE_DUPLICATE", "This invoice number is already used for this supplier in this financial year.", 409)),
            Ok(false) => {}
            Err(e) => return err(e),
        }
        let invoice_ref = &invoice_ref;
        if sqlx::query("UPDATE document_packages SET invoice_ref = $1, updated_at = $2, version = version + 1 WHERE id = $3")
            .bind(invoice_ref)
            .bind(&now)
            .bind(&id_uuid)
            .execute(&mut *tx)
            .await.is_err() {
            return err(accounting_database_error());
        }
    }

    if let Err(error) = add_timeline_event_tx(&mut *tx, None, Some(&id_uuid), &user.display_name, "package_updated", None, "app").await {
        tracing::error!(%error, "Timeline write failed");
        return err(accounting_database_error());
    }

    if tx.commit().await.is_err() {
        return err(ApiError::new("SERVER_ERROR", "Something went wrong. Nothing was saved.", 500));
    }

    let row = match sqlx::query("SELECT * FROM document_packages WHERE id = $1").bind(&id_uuid).fetch_optional(&state.pool).await {
        Ok(row) => row,
        Err(_) => return err(accounting_database_error()),
    };
    let response = match row {
        Some(r) => match row_to_package_view(&state.pool, &r).await.map(|package| package_for_user(package, &user)) {
            Some(p) => ok(p),
            None => err(not_found()),
        },
        None => err(not_found()),
    };
    store_idempotency_response(&state.pool, &user.id, &Method::PATCH, &path, key.as_deref().unwrap_or(""), response).await
}

async fn lock_editable_package(
    connection: &mut sqlx::PgConnection,
    package_id: Uuid,
) -> Result<(), ApiError> {
    let status: String = sqlx::query_scalar("SELECT status FROM document_packages WHERE id = $1 FOR UPDATE")
        .bind(package_id)
        .fetch_optional(connection)
        .await
        .map_err(|_| accounting_database_error())?
        .ok_or_else(not_found)?;
    editable_package_status(&status)
}

/// R9-1: one 413 for every "file too big" path, naming the real limit.
fn file_too_large(max_upload_bytes: usize) -> ApiError {
    let message = format!("File is larger than {} MB.", max_upload_bytes / (1024 * 1024));
    let mut error = ApiError::new("PAYLOAD_TOO_LARGE", &message, 413);
    error.fields = Some(HashMap::from([("file".to_string(), message)]));
    error
}

/// POST /document-packages/{id}/files — multipart upload
pub async fn attach_file(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Path(id): Path<String>,
    mut multipart: axum::extract::Multipart,
) -> Response {
    let user = match require_user(State(state.clone()), headers.clone()).await {
        Ok(u) => u,
        Err(r) => return r,
    };
    if let Err(error) = authorize(&user, "docs.prepare") {
        return err(error);
    }
    let (path, key) = match check_write_headers(&Method::POST, &headers) {
        Ok(pk) => pk,
        Err(e) => return err(e),
    };
    if let Some(ref key_str) = key {
        match idempotency_check(&state.pool, &user.id, "POST", &path, key_str).await {
            Ok(Some((status, body))) => return replay_idempotent_response(status, &body),
            Ok(None) => {}
            Err(e) => return err(e),
        }
    }

    let mut category = String::new();
    let mut file_name = String::new();
    let mut file_data: Vec<u8> = Vec::new();

    loop {
        let field = match multipart.next_field().await {
            Ok(Some(f)) => f,
            Ok(None) => break,
            Err(e) => {
                if e.status() == StatusCode::PAYLOAD_TOO_LARGE { return err(file_too_large(state.max_upload_bytes)); }
                let mut fields = HashMap::new();
                fields.insert("file".to_string(), "The upload could not be read. Try again.".to_string());
                return err(validation("The upload could not be read.", fields));
            }
        };
        let name = field.name().unwrap_or("").to_string();
        match name.as_str() {
            "category" => {
                category = field.text().await.unwrap_or_default();
            }
            "file" => {
                file_name = safe_pdf_filename(field.file_name().unwrap_or("file.pdf"));
                match field.bytes().await {
                    Ok(b) => file_data = b.to_vec(),
                    Err(e) => {
                        if e.status() == StatusCode::PAYLOAD_TOO_LARGE { return err(file_too_large(state.max_upload_bytes)); }
                        let mut fields = HashMap::new();
                        fields.insert("file".to_string(), "The upload could not be read. Try again.".to_string());
                        return err(validation("The upload could not be read.", fields));
                    }
                }
            }
            _ => {}
        }
    }

    if file_data.len() > state.max_upload_bytes {
        return err(file_too_large(state.max_upload_bytes));
    }

    if category.is_empty() || file_data.is_empty() {
        let mut fields = HashMap::new();
        fields.insert("file".to_string(), "File and category are required.".to_string());
        return err(validation("File and category are required.", fields));
    }

    if !DOCUMENT_CATEGORIES.contains(&category.as_str()) {
        return err(accounting_field_error("category", "Choose a valid document category."));
    }

    // Magic byte check (%PDF-)
    if !file_data.starts_with(b"%PDF-") {
        let mut fields = HashMap::new();
        fields.insert("file".to_string(), "Only PDF files are allowed.".to_string());
        return err(validation("Only PDF files are allowed.", fields));
    }

    let now = chrono::Utc::now();
    let file_id = uuid::Uuid::now_v7();
    let package_id_uuid = match Uuid::parse_str(&id) {
        Ok(u) => u,
        Err(_) => return err(not_found()),
    };
    let (status, current_version): (String, i32) = match sqlx::query_as("SELECT status, version FROM document_packages WHERE id = $1")
        .bind(package_id_uuid).fetch_optional(&state.pool).await
    {
        Ok(Some(row)) => row,
        Ok(None) => return err(not_found()),
        Err(_) => return err(accounting_database_error()),
    };
    if current_version != if_match_version(&headers) {
        return err(version_conflict());
    }
    if let Err(error) = editable_package_status(&status) {
        return err(error);
    }

    // V-1: the app's own checks run first, so a scanner that misses EICAR inside
    // a PDF, or active content, still can't let the file in.
    if kpmpl_infra::clamav::contains_eicar(&file_data) {
        tracing::warn!(package = %package_id_uuid, "upload rejected: EICAR test signature inside file");
        let mut fields = HashMap::new();
        fields.insert("file".to_string(), "This file failed the virus scan and was not saved.".to_string());
        return err(validation("This file failed the virus scan.", fields));
    }
    if let Some(what) = kpmpl_infra::clamav::pdf_active_content(&file_data) {
        tracing::warn!(package = %package_id_uuid, "upload rejected: PDF contains {what}");
        let mut fields = HashMap::new();
        fields.insert("file".to_string(), format!("This PDF contains {what}, which is not allowed. Scan the paper again as a plain PDF."));
        return err(validation("This PDF contains active content.", fields));
    }

    // ClamAV 1.4: scan every PDF. Fail closed: scanner down => upload refused.
    match state.clamav.scan(&file_data).await {
        Ok(kpmpl_infra::clamav::ScanVerdict::Clean) => {}
        Ok(kpmpl_infra::clamav::ScanVerdict::Infected(sig)) => {
            tracing::warn!(signature = %sig, package = %package_id_uuid, "upload rejected: malware detected");
            let mut fields = HashMap::new();
            fields.insert("file".to_string(), "This file failed the virus scan and was not saved.".to_string());
            return err(validation("This file failed the virus scan.", fields));
        }
        Err(e) => {
            tracing::error!("virus scanner unavailable, upload refused: {e}");
            return err(ApiError::new("SERVICE_UNAVAILABLE", "Virus scanner is not available, so the upload was refused. Nothing was saved.", 503));
        }
    }

    let mut tx = match state.pool.begin().await {
        Ok(tx) => tx,
        Err(_) => return err(accounting_database_error()),
    };
    if let Err(error) = lock_editable_package(&mut tx, package_id_uuid).await {
        return err(error);
    }

    // Local NTFS store: bytes go to disk, the row keeps key + SHA-256.
    let stored = match state.docs.put(&file_data).await {
        Ok(f) => f,
        Err(e) => {
            tracing::error!("document store write failed: {e}");
            return err(ApiError::new("SERVER_ERROR", "Something went wrong. Nothing was saved.", 500));
        }
    };

    let saved = async {
        sqlx::query(
            "INSERT INTO document_files (id, package_id, category, name, size_bytes, mime_type, uploaded_by, uploaded_at, synthetic, content, storage_key, sha256, scan_status, scan_result) VALUES ($1, $2, $3, $4, $5, 'application/pdf', $6, $7, false, NULL, $8, $9, 'clean', 'clean')",
        )
        .bind(file_id).bind(package_id_uuid).bind(&category).bind(&file_name)
        .bind(stored.size_bytes).bind(&user.display_name).bind(now)
        .bind(&stored.storage_key).bind(&stored.sha256).execute(&mut *tx).await?;

        sqlx::query("UPDATE package_items SET state = 'attached', not_applicable_reason = NULL, na_approval = NULL, na_marked_by = NULL, ho_check = 'unchecked', ho_note = NULL WHERE package_id = $1 AND category = $2")
            .bind(package_id_uuid).bind(&category).execute(&mut *tx).await?;
        let bumped = sqlx::query("UPDATE document_packages SET updated_at = $1, version = version + 1 WHERE id = $2 AND version = $3")
            .bind(now).bind(package_id_uuid).bind(current_version).execute(&mut *tx).await?;
        if bumped.rows_affected() != 1 {
            return Err(sqlx::Error::RowNotFound);
        }
        add_timeline_event_tx(&mut tx, None, Some(&package_id_uuid), &user.display_name, "file_attached", Some(&category), "app").await
    }.await;
    if let Err(error) = saved {
        tracing::error!(%error, "Document upload could not be recorded");
        if let Err(error) = state.docs.delete(&stored.storage_key).await {
            tracing::error!(%error, "Uncommitted document could not be removed");
        }
        return err(accounting_database_error());
    }
    if let Err(error) = tx.commit().await {
        // A lost connection can make the commit result ambiguous. Keep the bytes
        // so a row that did commit can still serve its file.
        tracing::error!(%error, "Document upload commit could not be confirmed");
        return err(accounting_database_error());
    }

    let row: Option<sqlx::postgres::PgRow> = sqlx::query("SELECT * FROM document_packages WHERE id = $1").bind(&package_id_uuid).fetch_optional(&state.pool).await.ok().flatten();
    let response = match row {
        Some(r) => match row_to_package_view(&state.pool, &r).await.map(|package| package_for_user(package, &user)) {
            Some(p) => ok(p),
            None => err(not_found()),
        },
        None => err(not_found()),
    };
    store_idempotency_response(&state.pool, &user.id, &Method::POST, &path, key.as_deref().unwrap_or(""), response).await
}

/// DELETE /document-packages/{id}/files/{fileId}
pub async fn remove_file(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Path((id, file_id)): Path<(String, String)>,
    payload: Option<Json<serde_json::Value>>,
) -> Response {
    let user = match require_user(State(state.clone()), headers.clone()).await {
        Ok(u) => u,
        Err(r) => return r,
    };
    if let Err(error) = authorize(&user, "docs.prepare") {
        return err(error);
    }
    let (path, key) = match check_write_headers(&Method::DELETE, &headers) {
        Ok(pk) => pk,
        Err(e) => return err(e),
    };
    if let Some(ref key_str) = key {
        match idempotency_check(&state.pool, &user.id, "DELETE", &path, key_str).await {
            Ok(Some((status, body))) => return replay_idempotent_response(status, &body),
            Ok(None) => {}
            Err(e) => return err(e),
        }
    }

    let package_id_uuid = match Uuid::parse_str(&id) {
        Ok(u) => u,
        Err(_) => return err(not_found()),
    };
    let file_id_uuid = match Uuid::parse_str(&file_id) {
        Ok(u) => u,
        Err(_) => return err(not_found()),
    };

    let mut tx = match state.pool.begin().await {
        Ok(t) => t,
        Err(_) => return err(ApiError::new("SERVER_ERROR", "Something went wrong. Nothing was saved.", 500)),
    };

    if let Err(error) = lock_editable_package(&mut tx, package_id_uuid).await {
        return err(error);
    }

    let reason = payload.as_ref().and_then(|body| body["reason"].as_str())
        .map(str::trim).filter(|reason| !reason.is_empty() && reason.chars().count() <= 500);
    let Some(reason) = reason else {
        return err(accounting_field_error("reason", "Enter a removal reason of 1 to 500 characters."));
    };

    let now = chrono::Utc::now();
    let category: String = match sqlx::query_scalar(
        "UPDATE document_files SET deleted_at = $1 WHERE id = $2 AND package_id = $3 AND deleted_at IS NULL RETURNING category",
    ).bind(now).bind(file_id_uuid).bind(package_id_uuid).fetch_optional(&mut *tx).await {
        Ok(Some(category)) => category,
        Ok(None) => return err(not_found()),
        Err(_) => return err(accounting_database_error()),
    };

    if sqlx::query(
        "UPDATE package_items SET state = CASE WHEN EXISTS (
            SELECT 1 FROM document_files WHERE package_id = $1 AND category = $2
                AND deleted_at IS NULL AND coalesce(scan_status, 'clean') = 'clean'
         ) THEN 'attached' ELSE 'missing' END, ho_check = 'unchecked', ho_note = NULL,
         not_applicable_reason = NULL, na_approval = NULL, na_marked_by = NULL WHERE package_id = $1 AND category = $2",
    ).bind(package_id_uuid).bind(&category).execute(&mut *tx).await.is_err() {
        return err(accounting_database_error());
    }
    match sqlx::query("UPDATE document_packages SET updated_at = $1, version = version + 1 WHERE id = $2 AND version = $3")
        .bind(now).bind(package_id_uuid).bind(if_match_version(&headers)).execute(&mut *tx).await
    {
        Ok(r) if r.rows_affected() == 1 => {}
        Ok(_) => return err(version_conflict()),
        Err(_) => return err(accounting_database_error()),
    }

    if let Err(error) = add_timeline_event_tx(&mut *tx, None, Some(&package_id_uuid), &user.display_name, "file_removed", Some(reason), "app").await {
        tracing::error!(%error, "Timeline write failed");
        return err(accounting_database_error());
    }

    if tx.commit().await.is_err() {
        return err(ApiError::new("SERVER_ERROR", "Something went wrong. Nothing was saved.", 500));
    }

    let row: Option<sqlx::postgres::PgRow> = sqlx::query("SELECT * FROM document_packages WHERE id = $1").bind(&package_id_uuid).fetch_optional(&state.pool).await.ok().flatten();
    let response = match row {
        Some(r) => match row_to_package_view(&state.pool, &r).await.map(|package| package_for_user(package, &user)) {
            Some(p) => ok(p),
            None => err(not_found()),
        },
        None => err(not_found()),
    };
    store_idempotency_response(&state.pool, &user.id, &Method::DELETE, &path, key.as_deref().unwrap_or(""), response).await
}

/// PUT /document-packages/{id}/items/{category}/applicability
pub async fn set_not_applicable(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Path((id, category)): Path<(String, String)>,
    ApiJson(input): ApiJson<serde_json::Value>,
) -> Response {
    let user = match require_user(State(state.clone()), headers.clone()).await {
        Ok(u) => u,
        Err(r) => return r,
    };
    if let Err(error) = authorize(&user, "docs.prepare") {
        return err(error);
    }
    let (path, key) = match check_write_headers(&Method::PUT, &headers) {
        Ok(pk) => pk,
        Err(e) => return err(e),
    };
    if let Some(ref key_str) = key {
        match idempotency_check(&state.pool, &user.id, "PUT", &path, key_str).await {
            Ok(Some((status, body))) => return replay_idempotent_response(status, &body),
            Ok(None) => {}
            Err(e) => return err(e),
        }
    }

    if !DOCUMENT_CATEGORIES.contains(&category.as_str()) {
        return err(accounting_field_error("category", "Choose a valid document category."));
    }
    let reason = match input.get("notApplicableReason") {
        Some(serde_json::Value::Null) => None,
        Some(serde_json::Value::String(reason)) if !reason.trim().is_empty() => {
            if REQUIRED_DOCUMENT_CATEGORIES.contains(&category.as_str()) {
                return err(accounting_field_error("category", "Attach a PDF for this required document."));
            }
            // R3-C1: a real reason, 10-300 characters, no hidden characters.
            if let Err(message) = clean_text(reason, 10, 300, true) {
                return err(accounting_field_error("notApplicableReason", &format!("Reason for not applicable: {message}")));
            }
            Some(reason.trim())
        }
        _ => return err(accounting_field_error("notApplicableReason", "Enter a reason of up to 300 characters for marking this document not applicable.")),
    };
    let now = chrono::Utc::now();
    let package_id_uuid = match Uuid::parse_str(&id) {
        Ok(u) => u,
        Err(_) => return err(not_found()),
    };

    let mut tx = match state.pool.begin().await {
        Ok(t) => t,
        Err(_) => return err(ApiError::new("SERVER_ERROR", "Something went wrong. Nothing was saved.", 500)),
    };

    let status: String = match sqlx::query_scalar("SELECT status FROM document_packages WHERE id = $1 FOR UPDATE")
        .bind(package_id_uuid).fetch_optional(&mut *tx).await
    {
        Ok(Some(status)) => status,
        Ok(None) => return err(not_found()),
        Err(_) => return err(accounting_database_error()),
    };
    if let Err(error) = editable_package_status(&status) {
        return err(error);
    }

    let changed = sqlx::query(
        "WITH files AS (
            SELECT EXISTS (
                SELECT 1 FROM document_files
                WHERE package_id = $2 AND category = $3 AND deleted_at IS NULL
                  AND coalesce(scan_status, 'clean') = 'clean'
            ) AS has_attachment
         )
         UPDATE package_items
         SET state = CASE WHEN $1::text IS NOT NULL THEN 'not_applicable'
                          WHEN files.has_attachment THEN 'attached' ELSE 'missing' END,
             not_applicable_reason = $1, ho_check = 'unchecked', ho_note = NULL,
             na_approval = CASE WHEN $1::text IS NOT NULL THEN 'pending_approval' END,
             na_marked_by = CASE WHEN $1::text IS NOT NULL THEN $4::uuid END,
             na_decided_by = NULL, na_decided_at = NULL, na_decision_note = NULL
         FROM files
         WHERE package_id = $2 AND category = $3 AND ($1 IS NULL OR NOT files.has_attachment)",
    )
    .bind(reason)
    .bind(package_id_uuid)
    .bind(&category)
    .bind(Uuid::parse_str(&user.id).ok())
    .execute(&mut *tx)
    .await;
    match changed {
        Ok(result) if result.rows_affected() == 1 => {}
        Ok(_) => return err(gate_rule("Remove the attached PDFs before marking this document not applicable.")),
        Err(_) => return err(accounting_database_error()),
    }

    match sqlx::query("UPDATE document_packages SET updated_at = $1, version = version + 1 WHERE id = $2 AND version = $3")
        .bind(&now).bind(&package_id_uuid).bind(if_match_version(&headers)).execute(&mut *tx).await
    {
        Ok(r) if r.rows_affected() == 1 => {}
        Ok(_) => return err(version_conflict()),
        Err(_) => return err(accounting_database_error()),
    }

    let event = if reason.is_some() { "item_not_applicable" } else { "item_applicability_restored" };
    if let Err(error) = add_timeline_event_tx(&mut *tx, None, Some(&package_id_uuid), &user.display_name, event, Some(&category), "app").await {
        tracing::error!(%error, "Timeline write failed");
        return err(accounting_database_error());
    }

    if tx.commit().await.is_err() {
        return err(ApiError::new("SERVER_ERROR", "Something went wrong. Nothing was saved.", 500));
    }

    let row = match sqlx::query("SELECT * FROM document_packages WHERE id = $1").bind(&package_id_uuid).fetch_optional(&state.pool).await {
        Ok(row) => row,
        Err(_) => return err(accounting_database_error()),
    };
    let response = match row {
        Some(r) => match row_to_package_view(&state.pool, &r).await.map(|package| package_for_user(package, &user)) {
            Some(p) => ok(p),
            None => err(not_found()),
        },
        None => err(not_found()),
    };
    store_idempotency_response(&state.pool, &user.id, &Method::PUT, &path, key.as_deref().unwrap_or(""), response).await
}

/// POST /document-packages/{id}/items/{category}/na-decision
/// Round 5: a Document Authority approves or rejects a "not applicable" mark.
/// Body: {"decision":"approve"|"reject","note":"..."}; reject needs a 10-300 char note.
/// The person who marked the document N/A can't decide it (maker-checker flag).
pub async fn na_decision(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Path((id, category)): Path<(String, String)>,
    ApiJson(input): ApiJson<serde_json::Value>,
) -> Response {
    let user = match require_user(State(state.clone()), headers.clone()).await {
        Ok(u) => u,
        Err(r) => return r,
    };
    if let Err(error) = authorize(&user, "docs.submit") {
        return err(error);
    }
    let (path, key) = match check_write_headers(&Method::POST, &headers) {
        Ok(pk) => pk,
        Err(e) => return err(e),
    };
    if let Some(ref key_str) = key {
        match idempotency_check(&state.pool, &user.id, "POST", &path, key_str).await {
            Ok(Some((status, body))) => return replay_idempotent_response(status, &body),
            Ok(None) => {}
            Err(e) => return err(e),
        }
    }
    if !DOCUMENT_CATEGORIES.contains(&category.as_str()) {
        return err(accounting_field_error("category", "Choose a valid document category."));
    }
    let approve = match input.get("decision").and_then(|v| v.as_str()) {
        Some("approve") => true,
        Some("reject") => false,
        _ => return err(accounting_field_error("decision", "Choose approve or reject.")),
    };
    let note = match input.get("note") {
        None | Some(serde_json::Value::Null) => None,
        Some(serde_json::Value::String(n)) if n.trim().is_empty() => None,
        Some(serde_json::Value::String(n)) => match clean_text(n, 1, 300, true) {
            Ok(n) => Some(n),
            Err(message) => return err(accounting_field_error("note", &format!("Note: {message}"))),
        },
        Some(_) => return err(accounting_field_error("note", "Enter the note as text.")),
    };
    // V-6: approving an N/A needs a note too, so the file shows why it was accepted.
    if note.as_deref().is_none_or(|n| n.chars().count() < 10) {
        return err(accounting_field_error("note", if approve { "Enter a note of 10 to 300 characters saying why this paper is not needed." } else { "Enter a reason of 10 to 300 characters for rejecting." }));
    }
    let Ok(package_id) = Uuid::parse_str(&id) else { return err(not_found()) };
    let Ok(user_uuid) = Uuid::parse_str(&user.id) else { return err(unauthenticated()) };
    let Ok(mut tx) = state.pool.begin().await else { return err(accounting_database_error()) };
    let status: String = match sqlx::query_scalar("SELECT status FROM document_packages WHERE id = $1 FOR UPDATE")
        .bind(package_id).fetch_optional(&mut *tx).await
    {
        Ok(Some(status)) => status,
        Ok(None) => return err(not_found()),
        Err(_) => return err(accounting_database_error()),
    };
    if let Err(error) = editable_package_status(&status) {
        return err(error);
    }
    let item = sqlx::query_as::<_, (String, Option<String>, Option<Uuid>)>(
        "SELECT state, na_approval, na_marked_by FROM package_items WHERE package_id = $1 AND category = $2 FOR UPDATE",
    ).bind(package_id).bind(&category).fetch_optional(&mut *tx).await;
    let marked_by = match item {
        Ok(Some((state, Some(approval), marked_by))) if state == "not_applicable" && approval == "pending_approval" => marked_by,
        Ok(Some(_)) => return err(ApiError::new("CONFLICT", "This document has no not-applicable mark waiting for a decision.", 409)),
        Ok(None) => return err(not_found()),
        Err(_) => return err(accounting_database_error()),
    };
    if env_flag("KPMPL_MAKER_CHECKER", true) && marked_by == Some(user_uuid) {
        return err(gate_rule("You marked this document not applicable. Another Document Authority must decide it."));
    }
    let now = chrono::Utc::now();
    let updated = if approve {
        sqlx::query(
            "UPDATE package_items SET na_approval = 'approved', na_decided_by = $3, na_decided_at = $4, na_decision_note = $5
             WHERE package_id = $1 AND category = $2",
        )
    } else {
        sqlx::query(
            "UPDATE package_items SET state = 'missing', not_applicable_reason = NULL, na_approval = NULL, na_marked_by = NULL,
                 na_decided_by = $3, na_decided_at = $4, na_decision_note = $5, ho_check = 'unchecked', ho_note = NULL
             WHERE package_id = $1 AND category = $2",
        )
    }
    .bind(package_id).bind(&category).bind(user_uuid).bind(now).bind(note.as_deref())
    .execute(&mut *tx).await;
    if updated.is_err() {
        return err(accounting_database_error());
    }
    // A rejection changes the checklist, so a package marked ready goes back to draft.
    let back_to_draft = !approve && status == "ready_for_gate_check";
    match sqlx::query(
        "UPDATE document_packages SET updated_at = $1, version = version + 1,
             status = CASE WHEN $4 THEN 'draft' ELSE status END
         WHERE id = $2 AND version = $3",
    ).bind(now).bind(package_id).bind(if_match_version(&headers)).bind(back_to_draft).execute(&mut *tx).await
    {
        Ok(r) if r.rows_affected() == 1 => {}
        Ok(_) => return err(version_conflict()),
        Err(_) => return err(accounting_database_error()),
    }
    let event = if approve { "item_na_approved" } else { "item_na_rejected" };
    let detail = match &note { Some(n) => format!("{category}: {n}"), None => category.clone() };
    if add_timeline_event_tx(&mut *tx, None, Some(&package_id), &user.display_name, event, Some(&detail), "app").await.is_err() {
        return err(accounting_database_error());
    }
    if tx.commit().await.is_err() {
        return err(accounting_database_error());
    }
    let row = match sqlx::query("SELECT * FROM document_packages WHERE id = $1").bind(package_id).fetch_optional(&state.pool).await {
        Ok(row) => row,
        Err(_) => return err(accounting_database_error()),
    };
    let response = match row {
        Some(r) => match row_to_package_view(&state.pool, &r).await.map(|package| package_for_user(package, &user)) {
            Some(p) => ok(p),
            None => err(not_found()),
        },
        None => err(not_found()),
    };
    store_idempotency_response(&state.pool, &user.id, &Method::POST, &path, key.as_deref().unwrap_or(""), response).await
}

/// POST /document-packages/{id}/actions
pub async fn package_action(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Path(id): Path<String>,
    ApiJson(input): ApiJson<serde_json::Value>,
) -> Response {
    let user = match require_user(State(state.clone()), headers.clone()).await {
        Ok(u) => u,
        Err(r) => return r,
    };
    let action = input["kind"].as_str().or_else(|| input["action"].as_str()).unwrap_or("");
    let capability = match action {
        "mark_ready" => "docs.prepare",
        "back_to_draft" => "docs.return",
        "submit_to_ho" => "docs.submit",
        "start_review" | "request_correction" | "verify" => "ho.review",
        _ => return err(validation("Unknown action.", HashMap::new())),
    };
    if let Err(error) = authorize(&user, capability) { return err(error); }
    let (path, key) = match check_write_headers(&Method::POST, &headers) {
        Ok(pk) => pk,
        Err(e) => return err(e),
    };
    if let Some(ref key_str) = key {
        match idempotency_check(&state.pool, &user.id, "POST", &path, key_str).await {
            Ok(Some((status, body))) => return replay_idempotent_response(status, &body),
            Ok(None) => {}
            Err(e) => return err(e),
        }
    }

    let expected_version = headers.get(header::IF_MATCH).and_then(|value| value.to_str().ok())
        .and_then(|value| value.parse::<i32>().ok());
    let Ok(package_id_uuid) = Uuid::parse_str(&id) else { return err(not_found()) };
    let Ok(mut tx) = state.pool.begin().await else { return err(accounting_database_error()) };
    let row = sqlx::query("SELECT status, version, visit_ids_json FROM document_packages WHERE id = $1 FOR UPDATE")
        .bind(package_id_uuid).fetch_optional(&mut *tx).await;
    let row = match row {
        Ok(Some(row)) => row,
        Ok(None) => return err(not_found()),
        Err(_) => return err(accounting_database_error()),
    };
    if expected_version != Some(row.get::<i32, _>("version")) { return err(version_conflict()); }
    let current = row.get::<String, _>("status");
    let target = match (action, current.as_str()) {
        ("mark_ready", "draft") => "ready_for_gate_check",
        ("back_to_draft", "ready_for_gate_check") => "draft",
        ("submit_to_ho", "ready_for_gate_check") => "submitted_to_ho",
        ("submit_to_ho", "correction_requested") => "resubmitted",
        ("start_review", "submitted_to_ho" | "resubmitted") => "under_ho_review",
        ("request_correction", "under_ho_review" | "returned_to_ho") => "correction_requested",
        ("verify", "under_ho_review" | "returned_to_ho") => "verified",
        _ => return err(invalid_state_transition()),
    };
    let now = chrono::Utc::now();
    let reason = input["reason"].as_str().unwrap_or("").trim();
    let response_note = input["responseNote"].as_str().unwrap_or("").trim();
    if matches!(action, "submit_to_ho" | "verify") {
        let raw_ids: String = row.get("visit_ids_json");
        let visit_ids = match serde_json::from_str::<Vec<String>>(&raw_ids) {
            Ok(visit_ids) => visit_ids,
            Err(_) => return err(gate_rule("Correct the linked visits before continuing.")),
        };
        if let Err(error) = eligible_package_supplier(&mut tx, &visit_ids, package_id_uuid, state.package_allows_handwritten_grn).await {
            return err(error);
        }
    }
    if matches!(action, "mark_ready" | "submit_to_ho" | "verify") {
        let missing = sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS (
                 SELECT 1 FROM unnest($3::text[]) AS checklist(category)
                 LEFT JOIN package_items i ON i.package_id = $1 AND i.category = checklist.category
                 WHERE CASE i.state
                     WHEN 'attached' THEN ($2 AND i.ho_check IS DISTINCT FROM 'ok') OR NOT EXISTS (
                         SELECT 1 FROM document_files f WHERE f.package_id = $1
                         AND f.category = checklist.category AND f.deleted_at IS NULL
                         AND coalesce(f.scan_status, 'clean') = 'clean'
                     )
                     WHEN 'not_applicable' THEN checklist.category = ANY($4::text[])
                         OR coalesce(i.not_applicable_reason, '') !~ '[^[:space:]]'
                     ELSE true
                 END
             )",
        )
        .bind(package_id_uuid)
        .bind(action == "verify")
        .bind(DOCUMENT_CATEGORIES.as_slice())
        .bind(REQUIRED_DOCUMENT_CATEGORIES)
        .fetch_one(&mut *tx).await;
        match missing {
            Ok(false) => {}
            Ok(true) => return err(ApiError::new("DOMAIN_RULE", "Complete the document checklist before continuing.", 409)),
            Err(_) => return err(accounting_database_error()),
        }
    }
    // R3-C2 / R4-N1: the authority who submits must not be the person who prepared the package,
    // marked it ready, or marked any document not applicable. Submitting is the N/A sign-off.
    if action == "submit_to_ho" && env_flag("KPMPL_MAKER_CHECKER", true) {
        let own_work = sqlx::query_scalar::<_, bool>(
            "SELECT p.created_by = $2 OR EXISTS (
                 SELECT 1 FROM timeline_events t
                 WHERE t.package_id = p.id AND t.actor = $3
                   AND t.action IN ('mark_ready', 'item_not_applicable'))
             FROM document_packages p WHERE p.id = $1",
        ).bind(package_id_uuid).bind(&user.id).bind(&user.display_name).fetch_one(&mut *tx).await;
        match own_work {
            Ok(false) => {}
            Ok(true) => return err(gate_rule(
                "You prepared this package, marked it ready or marked a document not applicable. Another Document Authority must check and send it.",
            )),
            Err(_) => return err(accounting_database_error()),
        }
    }
    // Round 5: every "not applicable" mark needs an Authority decision before submission.
    if action == "submit_to_ho" {
        match sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS (SELECT 1 FROM package_items WHERE package_id = $1 AND na_approval = 'pending_approval')",
        ).bind(package_id_uuid).fetch_one(&mut *tx).await {
            Ok(false) => {}
            Ok(true) => return err(ApiError::new(
                "NA_PENDING_APPROVAL",
                "A Document Authority must approve or reject every not-applicable document before this package is sent.",
                409,
            )),
            Err(_) => return err(accounting_database_error()),
        }
    }
    if action == "submit_to_ho" && input["confirmComplete"] != true {
        return err(accounting_field_error("confirmComplete", "Confirm that the document package is complete."));
    }
    if matches!(action, "request_correction" | "back_to_draft") && (reason.is_empty() || reason.len() > 1000) {
        return err(accounting_field_error("reason", "Enter a reason for the correction."));
    }
    if target == "resubmitted" {
        if response_note.is_empty() || response_note.len() > 1000 {
            return err(accounting_field_error("responseNote", "Describe what was corrected."));
        }
        if sqlx::query("UPDATE corrections SET resolved_at = $1, response_note = $2 WHERE package_id = $3 AND resolved_at IS NULL")
            .bind(now).bind(response_note).bind(package_id_uuid).execute(&mut *tx).await.is_err()
        {
            return err(accounting_database_error());
        }
    }
    if action == "request_correction" {
        let categories: Vec<String> = input["categories"].as_array().into_iter().flatten()
            .filter_map(|value| value.as_str().map(str::to_owned)).collect();
        if categories.is_empty() {
            return err(accounting_field_error("categories", "Choose at least one document that needs correction."));
        }
        let updated = sqlx::query(
            "UPDATE package_items SET ho_check = 'issue', ho_note = COALESCE(ho_note, $1)
             WHERE package_id = $2 AND category = ANY($3)",
        ).bind(reason).bind(package_id_uuid).bind(&categories).execute(&mut *tx).await;
        match updated {
            Ok(result) if result.rows_affected() == categories.len() as u64 => {}
            Ok(_) => return err(accounting_field_error("categories", "Choose valid, distinct document categories.")),
            Err(_) => return err(accounting_database_error()),
        }
        if sqlx::query("INSERT INTO corrections (id, package_id, reason, categories_json, requested_by, requested_at) VALUES ($1,$2,$3,$4,$5,$6)")
            .bind(Uuid::now_v7()).bind(package_id_uuid).bind(reason).bind(json!(categories).to_string())
            .bind(&user.display_name).bind(now).execute(&mut *tx).await.is_err()
        {
            return err(accounting_database_error());
        }
    }
    if sqlx::query(
        "UPDATE document_packages SET status = $1, updated_at = $2, version = version + 1,
         submitted_by = CASE WHEN $3 THEN $4 ELSE submitted_by END,
         submitted_at = CASE WHEN $3 THEN $2 ELSE submitted_at END WHERE id = $5",
    ).bind(target).bind(now).bind(action == "submit_to_ho").bind(&user.display_name)
        .bind(package_id_uuid).execute(&mut *tx).await.is_err()
    {
        return err(accounting_database_error());
    }
    let detail = [reason, response_note].into_iter().find(|value| !value.is_empty());
    if let Err(error) = add_timeline_event_tx(&mut *tx, None, Some(&package_id_uuid), &user.display_name, action, detail, "app").await {
        tracing::error!(%error, "Timeline write failed");
        return err(accounting_database_error());
    }

    if tx.commit().await.is_err() {
        return err(ApiError::new("SERVER_ERROR", "Something went wrong. Nothing was saved.", 500));
    }

    let row: Option<sqlx::postgres::PgRow> = sqlx::query("SELECT * FROM document_packages WHERE id = $1").bind(&package_id_uuid).fetch_optional(&state.pool).await.ok().flatten();
    let response = match row {
        Some(r) => match row_to_package_view(&state.pool, &r).await.map(|package| package_for_user(package, &user)) {
            Some(p) => ok(p),
            None => err(not_found()),
        },
        None => err(not_found()),
    };
    store_idempotency_response(&state.pool, &user.id, &Method::POST, &path, key.as_deref().unwrap_or(""), response).await
}

/// GET /document-files/{fileId}/content
pub async fn file_content(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Path(file_id): Path<String>,
) -> Response {
    let user = match require_user(State(state.clone()), headers).await {
        Ok(u) => u,
        Err(r) => return r,
    };
    // S7-3: downloading a document file follows the rule for opening its
    // package (docs.view). A role that gets 403 on the package gets 403 here.
    if let Err(error) = authorize(&user, "docs.view") {
        return err(error);
    }
    let file_id_uuid = match Uuid::parse_str(&file_id) {
        Ok(u) => u,
        Err(_) => return err(not_found()),
    };
    let row: Option<sqlx::postgres::PgRow> = match sqlx::query(
        "SELECT name, content, storage_key, sha256 FROM document_files WHERE id = $1 AND deleted_at IS NULL AND coalesce(scan_status, 'clean') = 'clean'",
    )
    .bind(file_id_uuid)
    .fetch_optional(&state.pool)
    .await
    {
        Ok(r) => r,
        Err(e) => {
            tracing::error!("file_content lookup failed: {e:?}");
            return err(ApiError::new("SERVER_ERROR", "Something went wrong.", 500));
        }
    };
    let Some(r) = row else {
        return err(not_found());
    };
    let name: String = r.try_get("name").unwrap_or_else(|_| "document.pdf".to_string());
    let storage_key: Option<String> = r.try_get("storage_key").ok().flatten();
    let sha256: Option<String> = r.try_get("sha256").ok().flatten();

    let bytes: Vec<u8> = match (storage_key, sha256) {
        (Some(key), Some(sum)) => match state.docs.get_verified(&key, sum.trim()).await {
            Ok(b) => b,
            Err(kpmpl_infra::docstore::DocStoreError::IntegrityMismatch) => {
                tracing::error!(file = %file_id_uuid, "stored document failed SHA-256 verification; not served");
                return err(ApiError::new("INTEGRITY_ERROR", "This document failed its integrity check and cannot be shown. Contact the System Admin.", 500));
            }
            Err(e) => {
                tracing::error!(file = %file_id_uuid, "document store read failed: {e}");
                return err(not_found());
            }
        },
        // Legacy rows uploaded before the NTFS store still carry bytes in PG.
        _ => match r.try_get::<Option<Vec<u8>>, _>("content").ok().flatten() {
            Some(c) => c,
            None => return err(not_found()),
        },
    };

    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, "application/pdf")
        .header(header::CONTENT_DISPOSITION, format!("inline; filename=\"{}\"", safe_pdf_filename(&name)))
        .header("X-Content-Type-Options", "nosniff")
        .header(header::CACHE_CONTROL, "private, no-store")
        .body(axum::body::Body::from(Bytes::from(bytes)))
        .unwrap_or_default()
}

// ============================================================================
// HEAD OFFICE (§5.8)
// ============================================================================

/// POST /head-office/reviews
pub async fn ho_check_item(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    ApiJson(input): ApiJson<HoCheckInput>,
) -> Response {
    let user = match require_user(State(state.clone()), headers.clone()).await {
        Ok(u) => u,
        Err(r) => return r,
    };
    if let Err(error) = authorize(&user, "ho.review") {
        return err(error);
    }
    if !matches!(input.check.as_str(), "ok" | "issue" | "unchecked") {
        return err(accounting_field_error("check", "Choose a valid document check result."));
    }
    let (path, key) = match check_write_headers(&Method::POST, &headers) {
        Ok(pk) => pk,
        Err(e) => return err(e),
    };
    if let Some(ref key_str) = key {
        match idempotency_check(&state.pool, &user.id, "POST", &path, key_str).await {
            Ok(Some((status, body))) => return replay_idempotent_response(status, &body),
            Ok(None) => {}
            Err(e) => return err(e),
        }
    }

    let expected_version = headers.get("If-Match").and_then(|v| v.to_str().ok()).and_then(|v| v.parse::<i64>().ok());
    let package_id_uuid = match Uuid::parse_str(&input.package_id) {
        Ok(u) => u,
        Err(_) => return err(not_found()),
    };
    let row: Option<sqlx::postgres::PgRow> = sqlx::query("SELECT * FROM document_packages WHERE id = $1").bind(&package_id_uuid).fetch_optional(&state.pool).await.ok().flatten();
    let row = match row { Some(r) => r, None => return err(not_found()) };
    let current_version = i64::from(row.get::<i32, _>("version"));
    if !matches!(row.get::<String, _>("status").as_str(), "under_ho_review" | "returned_to_ho") { return err(invalid_state_transition()); }
    if let Some(ev) = expected_version {
        if ev != current_version { return err(version_conflict()); }
    }

    let now = chrono::Utc::now();

    let mut tx = match state.pool.begin().await {
        Ok(t) => t,
        Err(_) => return err(ApiError::new("SERVER_ERROR", "Something went wrong. Nothing was saved.", 500)),
    };

    sqlx::query("UPDATE package_items SET ho_check = $1, ho_note = $2 WHERE package_id = $3 AND category = $4")
        .bind(&input.check)
        .bind(input.note.as_deref())
        .bind(&package_id_uuid)
        .bind(&input.category)
        .execute(&mut *tx)
        .await
        .ok();

    sqlx::query("UPDATE document_packages SET updated_at = $1, version = version + 1 WHERE id = $2")
        .bind(&now)
        .bind(&package_id_uuid)
        .execute(&mut *tx)
        .await
        .ok();

    if let Err(error) = add_timeline_event_tx(&mut *tx, None, Some(&package_id_uuid), &user.display_name, "ho_check", Some(&format!("category={} check={}", input.category, input.check)), "app").await {
        tracing::error!(%error, "Timeline write failed");
        return err(accounting_database_error());
    }

    if tx.commit().await.is_err() {
        return err(ApiError::new("SERVER_ERROR", "Something went wrong. Nothing was saved.", 500));
    }

    let row: Option<sqlx::postgres::PgRow> = sqlx::query("SELECT * FROM document_packages WHERE id = $1").bind(&package_id_uuid).fetch_optional(&state.pool).await.ok().flatten();
    let response = match row {
        Some(r) => match row_to_package_view(&state.pool, &r).await.map(|package| package_for_user(package, &user)) {
            Some(p) => ok(p),
            None => err(not_found()),
        },
        None => err(not_found()),
    };
    store_idempotency_response(&state.pool, &user.id, &Method::POST, &path, key.as_deref().unwrap_or(""), response).await
}

/// POST /head-office/cases/{id}/erp-milestones
pub async fn record_erp_milestone(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Path(id): Path<String>,
    ApiJson(input): ApiJson<ErpMilestoneInput>,
) -> Response {
    let user = match require_user(State(state.clone()), headers.clone()).await {
        Ok(u) => u,
        Err(r) => return r,
    };
    let capability = match input.milestone_type.as_str() {
        "plant_head_grn_approval" => "erp.plant_head_approval",
        "purchase_voucher" => "erp.purchase_voucher",
        "final_posting" => "erp.final_posting",
        _ => return err(not_found()),
    };
    if let Err(error) = authorize(&user, capability) {
        return err(error);
    }
    if !matches!(input.action.as_str(), "confirm" | "reverse") {
        return err(validation("Choose a valid milestone action.", HashMap::new()));
    }
    if input.action == "confirm" && !input.verified_in_data_man_by_staff {
        return err(validation("Confirm that you checked this in DataMan.", HashMap::new()));
    }
    let (path, key) = match check_write_headers(&Method::POST, &headers) {
        Ok(pk) => pk,
        Err(e) => return err(e),
    };
    if let Some(ref key_str) = key {
        match idempotency_check(&state.pool, &user.id, "POST", &path, key_str).await {
            Ok(Some((status, body))) => return replay_idempotent_response(status, &body),
            Ok(None) => {}
            Err(e) => return err(e),
        }
    }

    let expected_version = headers.get("If-Match").and_then(|v| v.to_str().ok()).and_then(|v| v.parse::<i64>().ok());
    let package_id_uuid = match Uuid::parse_str(&id) {
        Ok(u) => u,
        Err(_) => return err(not_found()),
    };
    let now = chrono::Utc::now();
    let new_status = if input.action == "confirm" { "confirmed" } else { "pending" };
    // R3-C3: validate the reference, the time and the note before touching the database.
    let confirming = input.action == "confirm";
    let erp_occurred_at = match input.erp_occurred_at.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        None => None,
        Some(text) => match chrono::DateTime::parse_from_rfc3339(text) {
            Ok(dt) => Some(dt.with_timezone(&chrono::Utc)),
            Err(_) => return err(accounting_field_error("erpOccurredAt", "Enter a valid date and time.")),
        },
    };
    if confirming && erp_occurred_at.is_some_and(|at| at > now + chrono::Duration::minutes(5)) {
        return err(accounting_field_error("erpOccurredAt", "This time cannot be in the future."));
    }
    let data_man_ref: Option<String> = if !confirming {
        None
    } else {
        match input.data_man_ref.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            None if input.milestone_type == "final_posting" => None,
            None => return err(accounting_field_error("dataManRef", "Enter the DataMan reference.")),
            Some(_) => {
                // R8-2: format, formula-prefix and DataMan look-alike checks (422).
                let raw = input.data_man_ref.as_deref().unwrap_or_default();
                let text = match crate::dataman_checks::manual_ref_check("dataManRef", raw) {
                    Ok(text) => text,
                    Err(error) => return err(error),
                };
                // A DataMan gate-entry number given as the reference must exist in DataMan.
                if crate::dataman_checks::is_dataman_gate_ref(&text) {
                    let lookup = dataman_gate_prefill(&state, &text).await;
                    if let Err(mut error) = crate::dataman_checks::gate_entry_check(&text, lookup) {
                        error.fields = Some(HashMap::from([("dataManRef".to_string(), error.message.clone())]));
                        return err(error);
                    }
                }
                Some(text)
            }
        }
    };
    let note: Option<String> = if confirming {
        match input.note.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            None => None,
            Some(text) => match clean_text(text, 1, 500, false) {
                Ok(v) => Some(v),
                Err(message) => return err(accounting_field_error("note", &message)),
            },
        }
    } else {
        match clean_text(input.note.as_deref().unwrap_or(""), 10, 500, false) {
            Ok(v) => Some(v),
            Err(message) => return err(accounting_field_error("note", &format!("Reason for reversing: {message}"))),
        }
    };
    let Ok(mut tx) = state.pool.begin().await else {
        return err(accounting_database_error());
    };
    // Serialize approval changes and voucher confirmation on the same package.
    let locked = sqlx::query_as::<_, (i32, String)>("SELECT version, status FROM document_packages WHERE id = $1 FOR UPDATE")
        .bind(package_id_uuid).fetch_optional(&mut *tx).await;
    let (version, package_status) = match locked {
        Ok(Some((version, status))) => (i64::from(version), status),
        Ok(None) => return err(not_found()),
        Err(_) => return err(accounting_database_error()),
    };
    if expected_version.is_some_and(|expected| expected != version) {
        return err(version_conflict());
    }
    // R3-C3: DataMan milestones are tracked only once the package is with Head Office.
    if !HO_VISIBLE_STATUSES.contains(&package_status.as_str()) {
        return err(gate_rule("DataMan milestones can be recorded only after the package is sent to Head Office."));
    }
    if !confirming && package_status == "bill_posted" {
        return err(gate_rule("The bill is posted. DataMan milestones can no longer be reversed on this package."));
    }
    // V-5: a Plant Head GRN approval can't be dated before the truck arrived
    // (or before a handwritten GRN date), nor in the future.
    if confirming && input.milestone_type == "plant_head_grn_approval" {
        let Some(at) = erp_occurred_at else {
            return err(accounting_field_error("erpOccurredAt", "Enter the date and time of the Plant Head approval in DataMan."));
        };
        let earliest: Option<chrono::DateTime<chrono::Utc>> = match sqlx::query_scalar(
            "SELECT max(greatest(
                 date_trunc('day', rv.arrived_at AT TIME ZONE 'Asia/Kolkata') AT TIME ZONE 'Asia/Kolkata',
                 rv.handwritten_grn_date::timestamp AT TIME ZONE 'Asia/Kolkata'))
             FROM document_packages p
             JOIN receiving_visits rv ON rv.id::text IN (SELECT jsonb_array_elements_text(p.visit_ids_json::jsonb))
             WHERE p.id = $1",
        ).bind(package_id_uuid).fetch_one(&mut *tx).await {
            Ok(v) => v,
            Err(_) => return err(accounting_database_error()),
        };
        if earliest.is_some_and(|earliest| at < earliest) {
            return err(accounting_field_error("erpOccurredAt", "The approval date can't be before the truck arrived or the GRN date."));
        }
    }
    let existing = sqlx::query_as::<_, (String, Option<String>)>(
        "SELECT status, data_man_ref FROM erp_milestones WHERE package_id = $1 AND milestone_type = $2",
    ).bind(package_id_uuid).bind(&input.milestone_type).fetch_optional(&mut *tx).await;
    let (was_confirmed, old_ref) = match existing {
        Ok(Some((status, r))) => (status == "confirmed", r),
        Ok(None) => (false, None),
        Err(_) => return err(accounting_database_error()),
    };
    if confirming && was_confirmed {
        return err(gate_rule("This milestone is already confirmed. Reverse it first to change it."));
    }
    if !confirming && !was_confirmed {
        return err(gate_rule("Only a confirmed milestone can be reversed."));
    }

    let prerequisite = match (input.milestone_type.as_str(), input.action.as_str()) {
        ("purchase_voucher", "confirm") => Some((
            "plant_head_grn_approval", true, "Confirm Plant Head GRN approval before confirming the purchase voucher.",
        )),
        ("plant_head_grn_approval", "reverse") => Some((
            "purchase_voucher", false, "Reverse the purchase voucher before reversing Plant Head GRN approval.",
        )),
        ("final_posting", "confirm") => Some((
            "purchase_voucher", true, "Confirm the purchase voucher before confirming final posting.",
        )),
        ("purchase_voucher", "reverse") => Some((
            "final_posting", false, "Reverse final posting before reversing the purchase voucher.",
        )),
        _ => None,
    };
    if let Some((milestone, required, message)) = prerequisite {
        let confirmed = sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS (SELECT 1 FROM erp_milestones
                           WHERE package_id = $1 AND milestone_type = $2 AND status = 'confirmed')",
        ).bind(package_id_uuid).bind(milestone).fetch_one(&mut *tx).await;
        match confirmed {
            Ok(confirmed) if confirmed == required => {}
            Ok(_) => return err(gate_rule(message)),
            Err(_) => return err(accounting_database_error()),
        }
    }

    let saved = sqlx::query(
        "INSERT INTO erp_milestones (id, package_id, milestone_type, status, data_man_ref, erp_occurred_at,
            note, confirmed_by, confirmed_at, source)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, 'manual_staff_confirmation')
         ON CONFLICT (package_id, milestone_type) DO UPDATE SET
            status = excluded.status, data_man_ref = excluded.data_man_ref, erp_occurred_at = excluded.erp_occurred_at,
            note = excluded.note, confirmed_by = excluded.confirmed_by, confirmed_at = excluded.confirmed_at",
    )
    .bind(Uuid::now_v7()).bind(package_id_uuid).bind(&input.milestone_type)
    .bind(new_status).bind(&data_man_ref).bind(if confirming { erp_occurred_at } else { None })
    .bind(&note).bind(&user.display_name).bind(now)
    .execute(&mut *tx).await;
    if saved.is_err() || sqlx::query("UPDATE document_packages SET updated_at = $1, version = version + 1 WHERE id = $2")
        .bind(now).bind(package_id_uuid).execute(&mut *tx).await.is_err()
    {
        return err(accounting_database_error());
    }

    if let Err(error) = add_timeline_event_tx(&mut *tx, None, Some(&package_id_uuid), &user.display_name, "erp_milestone", Some(&format!("type={} action={} ref={}{}", input.milestone_type, input.action,
        if confirming { data_man_ref.as_deref().unwrap_or("-") } else { old_ref.as_deref().unwrap_or("-") },
        if confirming { String::new() } else { format!(" reason={}", note.as_deref().unwrap_or("")) })), "manual_staff_confirmation").await {
        tracing::error!(%error, "Timeline write failed");
        return err(accounting_database_error());
    }

    if tx.commit().await.is_err() {
        return err(ApiError::new("SERVER_ERROR", "Something went wrong. Nothing was saved.", 500));
    }

    let row: Option<sqlx::postgres::PgRow> = sqlx::query("SELECT * FROM document_packages WHERE id = $1").bind(&package_id_uuid).fetch_optional(&state.pool).await.ok().flatten();
    let response = match row {
        Some(r) => match row_to_package_view(&state.pool, &r).await.map(|package| package_for_user(package, &user)) {
            Some(p) => ok(p),
            None => err(not_found()),
        },
        None => err(not_found()),
    };
    store_idempotency_response(&state.pool, &user.id, &Method::POST, &path, key.as_deref().unwrap_or(""), response).await
}

/// POST /head-office/cases/{id}/reminders
pub async fn send_reminder(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Path(id): Path<String>,
    ApiJson(input): ApiJson<ReminderInput>,
) -> Response {
    let user = match require_user(State(state.clone()), headers.clone()).await {
        Ok(u) => u,
        Err(r) => return r,
    };
    if let Err(error) = authorize(&user, "erp.reminder") {
        return err(error);
    }
    let (path, key) = match check_write_headers(&Method::POST, &headers) {
        Ok(pk) => pk,
        Err(e) => return err(e),
    };
    if let Some(ref key_str) = key {
        match idempotency_check(&state.pool, &user.id, "POST", &path, key_str).await {
            Ok(Some((status, body))) => return replay_idempotent_response(status, &body),
            Ok(None) => {}
            Err(e) => return err(e),
        }
    }

    let expected_version = headers.get("If-Match").and_then(|v| v.to_str().ok()).and_then(|v| v.parse::<i64>().ok());
    let package_id_uuid = match Uuid::parse_str(&id) {
        Ok(u) => u,
        Err(_) => return err(not_found()),
    };
    let row = match sqlx::query("SELECT * FROM document_packages WHERE id = $1")
        .bind(package_id_uuid).fetch_optional(&state.pool).await
    {
        Ok(row) => row,
        Err(_) => return err(accounting_database_error()),
    };
    let row = match row { Some(r) => r, None => return err(not_found()) };
    let current_version = i64::from(row.get::<i32, _>("version"));
    if let Some(ev) = expected_version {
        if ev != current_version { return err(version_conflict()); }
    }
    // R3-H3: reminders chase the Plant Head only while the package is with Head Office and not yet approved.
    if !HO_VISIBLE_STATUSES.contains(&row.get::<String, _>("status").as_str()) {
        return err(gate_rule("Reminders can be logged only after the package is sent to Head Office."));
    }
    let note_text = input.note.trim();
    let note_clean: Option<String> = if note_text.is_empty() { None } else {
        match clean_text(note_text, 1, 300, false) {
            Ok(v) => Some(v),
            Err(message) => return err(accounting_field_error("note", &message)),
        }
    };
    let gate = sqlx::query_as::<_, (bool, i64, i64)>(
        "SELECT EXISTS (SELECT 1 FROM erp_milestones WHERE package_id = $1 AND milestone_type = 'plant_head_grn_approval' AND status = 'confirmed'),
                (SELECT COUNT(*) FROM reminders WHERE package_id = $1 AND sent_at > now() - interval '1 hour'),
                (SELECT COUNT(*) FROM reminders WHERE sent_by = $2 AND sent_at > now() - interval '1 day')",
    ).bind(package_id_uuid).bind(&user.display_name).fetch_one(&state.pool).await;
    match gate {
        Ok((true, _, _)) => return err(gate_rule("Plant Head approval is already confirmed for this package.")),
        Ok((_, per_package, per_user)) if per_package >= 3 || per_user >= 20 => {
            return err(ApiError::new("RATE_LIMITED", "Too many reminders. Try again later.", 429));
        }
        Ok(_) => {}
        Err(_) => return err(accounting_database_error()),
    }

    let now = chrono::Utc::now();

    let mut tx = match state.pool.begin().await {
        Ok(t) => t,
        Err(_) => return err(ApiError::new("SERVER_ERROR", "Something went wrong. Nothing was saved.", 500)),
    };

    if let Err(e) = sqlx::query("INSERT INTO reminders (id, package_id, recipient, note, sent_by, sent_at) VALUES ($1, $2, $3, $4, $5, $6)")
        .bind(uuid::Uuid::now_v7())
        .bind(&package_id_uuid)
        .bind("ho")
        .bind(note_clean.as_deref().unwrap_or(""))
        .bind(&user.display_name)
        .bind(&now)
        .execute(&mut *tx)
        .await {
        tracing::error!("database write failed: {e:?}");
        return err(ApiError::new("SERVER_ERROR", "Something went wrong. Nothing was saved.", 500));
    }

    if sqlx::query("UPDATE document_packages SET updated_at = $1, version = version + 1 WHERE id = $2")
        .bind(&now)
        .bind(&package_id_uuid)
        .execute(&mut *tx)
        .await.is_err() {
        return err(accounting_database_error());
    }

    if let Err(error) = add_timeline_event_tx(&mut *tx, None, Some(&package_id_uuid), &user.display_name, "reminder_sent", None, "app").await {
        tracing::error!(%error, "Timeline write failed");
        return err(accounting_database_error());
    }

    if tx.commit().await.is_err() {
        return err(ApiError::new("SERVER_ERROR", "Something went wrong. Nothing was saved.", 500));
    }

    let row = match sqlx::query("SELECT * FROM document_packages WHERE id = $1")
        .bind(package_id_uuid).fetch_optional(&state.pool).await
    {
        Ok(row) => row,
        Err(_) => return err(accounting_database_error()),
    };
    let response = match row {
        Some(r) => match row_to_package_view(&state.pool, &r).await.map(|package| package_for_user(package, &user)) {
            Some(p) => ok(p),
            None => err(not_found()),
        },
        None => err(not_found()),
    };
    store_idempotency_response(&state.pool, &user.id, &Method::POST, &path, key.as_deref().unwrap_or(""), response).await
}

// ============================================================================
// ERP AUTOMATION (§9) — sync status, log, reconciliation queue, manual trigger

pub async fn live_gate_register(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Path((kind, page)): Path<(String, i64)>,
) -> Response {
    let user = match require_user(State(state.clone()), headers).await {
        Ok(user) => user,
        Err(response) => return response,
    };
    if let Err(error) = authorize(&user, "erp.gate.register") {
        return err(error);
    }
    if !matches!(kind.as_str(), "entries" | "weights" | "exits" | "grns") || !(1..=100_000).contains(&page) {
        return err(not_found());
    }
    let Some(erp) = &state.erp else {
        return err(ApiError::new("ERP_UNAVAILABLE", "DataMan is unavailable.", 503));
    };
    match erp.gate_register(&kind, (page - 1) * 50).await {
        Ok(rows) => ok(rows),
        Err(error) => {
            tracing::warn!(%error, %kind, "DataMan gate register read failed");
            err(ApiError::new("ERP_UNAVAILABLE", "DataMan could not load this register.", 503))
        }
    }
}

pub async fn live_gate_visit(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Path(doc_id): Path<String>,
) -> Response {
    let user = match require_user(State(state.clone()), headers).await {
        Ok(user) => user,
        Err(response) => return response,
    };
    if let Err(error) = authorize(&user, "erp.gate.visit") {
        return err(error);
    }
    let Some(erp) = &state.erp else {
        return err(ApiError::new("ERP_UNAVAILABLE", "DataMan is unavailable.", 503));
    };
    match erp.gate_visit(&doc_id).await {
        Ok(Some(visit)) => ok(visit),
        Ok(None) => err(not_found()),
        Err(error) => {
            tracing::warn!(%error, "DataMan linked gate read failed");
            err(ApiError::new("ERP_UNAVAILABLE", "DataMan could not load this gate entry.", 503))
        }
    }
}
// ============================================================================

/// GET /erp/sync/status — current sync state per ERP table.
pub async fn get_erp_sync_status(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
) -> Response {
    let user = match require_user(State(state.clone()), headers).await {
        Ok(user) => user,
        Err(response) => return response,
    };
    if let Err(error) = authorize(&user, "erp.sync.audit") {
        return err(error);
    }
    let rows = sqlx::query(
        "SELECT table_name, last_cursor_value, last_cursor_type, records_synced, last_sync_at, last_sync_status, last_error FROM erp_sync_state ORDER BY table_name",
    )
    .fetch_all(&state.pool)
    .await
    .unwrap_or_default();

    let states: Vec<ErpSyncState> = rows.iter().filter_map(|r| {
        Some(ErpSyncState {
            table_name: r.try_get("table_name").ok()?,
            last_cursor_value: r.try_get("last_cursor_value").ok().flatten(),
            last_cursor_type: r.try_get("last_cursor_type").ok().unwrap_or("timestamp".to_string()),
            records_synced: r.try_get::<i32, _>("records_synced").ok().unwrap_or(0),
            last_sync_at: r.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("last_sync_at").ok().flatten().map(|dt| dt.to_rfc3339()),
            last_sync_status: r.try_get("last_sync_status").ok().unwrap_or("pending".to_string()),
            last_error: r.try_get("last_error").ok().flatten(),
        })
    }).collect();
    ok(states)
}

/// GET /erp/sync/summary
pub async fn get_erp_sync_summary(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
) -> Response {
    let user = match require_user(State(state.clone()), headers).await {
        Ok(user) => user,
        Err(response) => return response,
    };
    if let Err(error) = authorize(&user, "admin.users") {
        return err(error);
    }
    let rows = sqlx::query(
        "SELECT DISTINCT ON (table_name) table_name, status, records_found, records_processed,
                records_skipped, completed_at
         FROM erp_sync_log ORDER BY table_name, started_at DESC",
    )
    .fetch_all(&state.pool)
    .await;
    let rows = match rows {
        Ok(rows) => rows,
        Err(error) => {
            tracing::warn!(%error, "DataMan sync status lookup failed");
            return err(ApiError::new("SERVER_ERROR", "DataMan sync status is unavailable.", 500));
        }
    };
    let states: Vec<_> = rows.iter().map(|row| json!({
        "tableName": row.get::<String, _>("table_name"),
        "status": row.get::<String, _>("status"),
        "found": row.get::<i32, _>("records_found"),
        "processed": row.get::<i32, _>("records_processed"),
        "skipped": row.get::<i32, _>("records_skipped"),
        "completedAt": row.get::<Option<chrono::DateTime<chrono::Utc>>, _>("completed_at"),
    })).collect();
    ok(states)
}

/// GET /erp/sync/log — audit log of sync operations (latest 50).
pub async fn get_erp_sync_log(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
) -> Response {
    let user = match require_user(State(state.clone()), headers).await {
        Ok(user) => user,
        Err(response) => return response,
    };
    if let Err(error) = authorize(&user, "erp.sync.audit") {
        return err(error);
    }
    let rows = sqlx::query(
        "SELECT id, table_name, operation_type, records_found, records_processed, records_created, records_updated, records_skipped, status, error_message, started_at, completed_at, duration_ms FROM erp_sync_log ORDER BY started_at DESC LIMIT 50",
    )
    .fetch_all(&state.pool)
    .await
    .unwrap_or_default();

    let entries: Vec<ErpSyncLogEntry> = rows.iter().filter_map(|r| {
        Some(ErpSyncLogEntry {
            id: r.try_get::<uuid::Uuid, _>("id").ok()?.to_string(),
            table_name: r.try_get("table_name").ok()?,
            operation_type: r.try_get("operation_type").ok()?,
            records_found: r.try_get::<i32, _>("records_found").ok().unwrap_or(0),
            records_processed: r.try_get::<i32, _>("records_processed").ok().unwrap_or(0),
            records_created: r.try_get::<i32, _>("records_created").ok().unwrap_or(0),
            records_updated: r.try_get::<i32, _>("records_updated").ok().unwrap_or(0),
            records_skipped: r.try_get::<i32, _>("records_skipped").ok().unwrap_or(0),
            status: r.try_get("status").ok()?,
            error_message: r.try_get("error_message").ok().flatten(),
            started_at: r.try_get::<chrono::DateTime<chrono::Utc>, _>("started_at").ok()?.to_rfc3339(),
            completed_at: r.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("completed_at").ok().flatten().map(|dt| dt.to_rfc3339()),
            duration_ms: r.try_get::<Option<i32>, _>("duration_ms").ok().flatten(),
        })
    }).collect();
    ok(entries)
}

/// GET /erp/reconciliation/queue — open reconciliation items for manual review.
pub async fn get_erp_reconciliation_queue(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
) -> Response {
    let user = match require_user(State(state.clone()), headers).await {
        Ok(user) => user,
        Err(response) => return response,
    };
    if let Err(error) = authorize(&user, "erp.sync.audit") {
        return err(error);
    }
    let rows = sqlx::query(
        "SELECT id, table_name, erp_ref, local_ref, discrepancy_type, discrepancy_detail, status, resolved_at, resolved_by, created_at, updated_at FROM erp_reconciliation_queue WHERE status = 'open' ORDER BY created_at DESC",
    )
    .fetch_all(&state.pool)
    .await
    .unwrap_or_default();

    let items: Vec<ErpReconciliationItem> = rows.iter().filter_map(|r| {
        Some(ErpReconciliationItem {
            id: r.try_get::<uuid::Uuid, _>("id").ok()?.to_string(),
            table_name: r.try_get("table_name").ok()?,
            erp_ref: r.try_get("erp_ref").ok()?,
            local_ref: r.try_get("local_ref").ok().flatten(),
            discrepancy_type: r.try_get("discrepancy_type").ok()?,
            discrepancy_detail: r.try_get("discrepancy_detail").ok()?,
            status: r.try_get("status").ok()?,
            resolved_at: r.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("resolved_at").ok().flatten().map(|dt| dt.to_rfc3339()),
            resolved_by: r.try_get("resolved_by").ok().flatten(),
            created_at: r.try_get::<chrono::DateTime<chrono::Utc>, _>("created_at").ok()?.to_rfc3339(),
            updated_at: r.try_get::<chrono::DateTime<chrono::Utc>, _>("updated_at").ok()?.to_rfc3339(),
        })
    }).collect();
    ok(items)
}

/// POST /erp/sync/trigger — manually trigger an ERP sync cycle.
pub async fn trigger_erp_manual_sync(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
) -> Response {
    let user = match require_user(State(state.clone()), headers.clone()).await {
        Ok(u) => u,
        Err(r) => return r,
    };
    if let Err(error) = authorize(&user, "erp.sync.trigger") {
        return err(error);
    }
    let (path, key) = match check_write_headers(&Method::POST, &headers) {
        Ok(pk) => pk,
        Err(e) => return err(e),
    };
    if let Some(ref key_str) = key {
        match idempotency_check(&state.pool, &user.id, "POST", &path, key_str).await {
            Ok(Some((status, body))) => return replay_idempotent_response(status, &body),
            Ok(None) => {}
            Err(e) => return err(e),
        }
    }

    if let Some(automation) = &state.erp_automation {
        ErpAutomation::trigger_manual_sync(automation).await;
        let now = chrono::Utc::now();
        let _ = sqlx::query(
            "INSERT INTO timeline_events (id, visit_id, package_id, at, actor, action, detail, source) VALUES ($1, NULL, NULL, $2, $3, 'erp_manual_sync', $4, 'erp_automation')",
        )
        .bind(uuid::Uuid::now_v7())
        .bind(&now)
        .bind(&user.display_name)
        .bind("Manual ERP sync triggered by staff")
        .execute(&state.pool)
        .await
        .ok();
        ok(json!({"status": "sync_triggered"}))
    } else {
        err(ApiError::new("ERP_ERROR", "ERP automation engine not available.", 503))
    }
}

/// GET /erp/discover-columns?table=X
/// Diagnostic: discover column names for a DataMan table via INFORMATION_SCHEMA.
pub async fn discover_erp_columns(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    axum::extract::Query(params): axum::extract::Query<HashMap<String, String>>,
) -> Response {
    let user = match require_user(State(state.clone()), headers.clone()).await {
        Ok(u) => u,
        Err(r) => return r,
    };
    if let Err(error) = authorize(&user, "erp.discover") {
        return err(error);
    }

    let table = match params.get("table") {
        Some(t) => t.clone(),
        None => return err(ApiError::new("BAD_REQUEST", "Missing 'table' query parameter", 400)),
    };

    if let Some(erp) = &state.erp {
        match erp.discover_columns(&table).await {
            Ok(columns) => ok(json!({"table": table, "columns": columns})),
            Err(e) => err(ApiError::new("ERP_ERROR", &format!("{e}"), 503)),
        }
    } else {
        err(ApiError::new("ERP_ERROR", "ERP reads enabled but no DataMan config available", 503))
    }
}

// ============================================================================
// HEALTH / CONFIG
// ============================================================================

/// GET /healthz
pub async fn healthz() -> Response {
    ok(json!({"status": "ok"}))
}

/// GET /readyz
pub async fn readyz() -> Response {
    ok(json!({"status": "ok"}))
}

fn build_info() -> serde_json::Value {
    json!({
        "sha": env!("KPMPL_BUILD_SHA"),
        "builtAt": env!("KPMPL_BUILD_TIME"),
    })
}

fn health_status(database_ok: bool, scanner: &str, document_store_ok: bool, dataman: &str) -> &'static str {
    if database_ok && scanner == "ok" && document_store_ok && dataman == "ok" {
        "ok"
    } else {
        "degraded"
    }
}

fn dataman_health_status(cycle_status: Option<&str>) -> &'static str {
    if cycle_status == Some("ok") {
        "ok"
    } else {
        "degraded"
    }
}

/// GET /api/v1/health (R3-L4): no sign-in, no secrets. 200 when the database,
/// the document store and the virus scanner (incl. its EICAR self-test) are
/// all fine, 503 otherwise, so an uptime monitor can alert on it.
pub async fn health(State(state): State<Arc<AppState>>) -> Response {
    let db = sqlx::query_scalar::<_, i32>("SELECT 1").fetch_one(&state.pool).await.is_ok();
    let scanner = match state.clamav.self_test().await {
        Ok(()) => "ok",
        Err(kpmpl_infra::clamav::ScanError::BadReply(_)) => "not_detecting",
        Err(_) => "down",
    };
    let docs = state.docs.ensure_ready().await.is_ok();
    let cycle = sqlx::query_as::<_, (String, chrono::DateTime<chrono::Utc>)>(
        "SELECT status, completed_at FROM dataman_cycle_health WHERE singleton"
    ).fetch_optional(&state.pool).await.ok().flatten();
    let dataman = dataman_health_status(cycle.as_ref().map(|(status, _)| status.as_str()));
    let status = health_status(db, scanner, docs, dataman);
    let body = json!({
        "dataman": dataman,
        "lastSyncAt": cycle.as_ref().map(|(_, at)| at),
        "status": status,
        "database": if db { "ok" } else { "down" },
        "virusScanner": scanner,
        "documentStore": if docs { "ok" } else { "down" },
        "build": build_info(),
        "time": chrono::Utc::now(),
    });
    let mut response = axum::Json(body).into_response();
    if status != "ok" {
        *response.status_mut() = axum::http::StatusCode::SERVICE_UNAVAILABLE;
    }
    response
}

#[cfg(test)]
mod health_status_tests {
    use super::{dataman_health_status, health_status};

    #[test]
    fn reports_degraded_when_any_health_dependency_is_unhealthy() {
        assert_eq!(health_status(true, "ok", true, "ok"), "ok");
        assert_eq!(health_status(true, "ok", true, "degraded"), "degraded");
        assert_eq!(health_status(true, "ok", true, "down"), "degraded");
        assert_eq!(health_status(false, "ok", true, "ok"), "degraded");
        assert_eq!(health_status(true, "not_detecting", true, "ok"), "degraded");
        assert_eq!(health_status(true, "ok", false, "ok"), "degraded");
    }

    #[test]
    fn missing_or_failed_dataman_cycle_is_reported_as_degraded() {
        assert_eq!(dataman_health_status(None), "degraded");
        assert_eq!(dataman_health_status(Some("down")), "degraded");
        assert_eq!(dataman_health_status(Some("failed")), "degraded");
        assert_eq!(dataman_health_status(Some("degraded")), "degraded");
        assert_eq!(dataman_health_status(Some("ok")), "ok");
    }
}

#[cfg(test)]
mod build_info_tests {
    use super::build_info;

    #[test]
    fn build_identity_is_injected_and_utc() {
        let build = build_info();
        assert!(build["sha"].as_str().is_some_and(|sha| {
            (7..=40).contains(&sha.len()) && sha.bytes().all(|byte| byte.is_ascii_hexdigit())
        }));
        let built_at = build["builtAt"].as_str().expect("build time");
        assert!(chrono::DateTime::parse_from_rfc3339(built_at).is_ok());
        assert!(built_at.ends_with('Z'));
    }
}

/// V-2 / U7: QC spec limits. KPMPL (questionnaire A6): the moisture limit is
/// the one written in each Purchase Order. Until PO limits flow in from
/// DataMan, the plant default is configured here (QC_MOISTURE_MAX_PCT,
/// QC_IMPURITY_MAX_PCT; defaults 7.5 and 10).
#[derive(Debug, Clone, Copy)]
pub struct QcLimits {
    pub moisture_max: f64,
    pub impurity_max: f64,
}

fn check_qc_acceptance(user: &User, above: bool, reason_ok: bool) -> Result<(), ApiError> {
    if above {
        if !user.roles().iter().any(|role| role == "plant_head") {
            return Err(ApiError::new("ABOVE_LIMIT_NEEDS_PLANT_HEAD", "This load is above the limit. Plant Head must accept it.", 403));
        }
        if !reason_ok { return Err(accounting_field_error("reason", "Enter a reason of 10 to 500 characters for above-limit acceptance.")); }
    }
    Ok(())
}

impl QcLimits {
    pub fn from_env() -> Self {
        let get = |k: &str, d: f64| std::env::var(k).ok().and_then(|v| v.trim().parse::<f64>().ok()).filter(|v| (0.0..=100.0).contains(v)).unwrap_or(d);
        Self { moisture_max: get("QC_MOISTURE_MAX_PCT", 7.5), impurity_max: get("QC_IMPURITY_MAX_PCT", 10.0) }
    }
    /// Names of the readings above their limit ("Moisture 12.5%").
    pub fn above_limit(&self, readings: &[Measurement]) -> Vec<String> {
        readings.iter().filter_map(|r| {
            let value = r.value.trim().parse::<f64>().ok()?;
            let (label, max) = match r.code.as_str() {
                "moisture" => ("Moisture", self.moisture_max),
                "impurity" => ("Impurity", self.impurity_max),
                _ => return None,
            };
            (value > max).then(|| format!("{label} {value}% (limit {max}%)"))
        }).collect()
    }
}

/// GET /config/policies
pub async fn config_policies(State(state): State<Arc<AppState>>) -> Response {
    let limits = QcLimits::from_env();
    ok(json!({
        "packageAllowsHandwrittenGrn": state.package_allows_handwritten_grn,
        "qcLimits": {
            "moisture": { "maxPercent": limits.moisture_max },
            "impurity": { "maxPercent": limits.impurity_max },
            "source": "plant_default",
            "note": "The Purchase Order limit applies where it differs."
        }
    }))
}

// ============================================================================
// ROW CONVERTERS
// ============================================================================

fn receiving_weight(value: &str) -> Option<Quantity> {
    let raw = value.trim();
    let decimal = raw.parse::<sqlx::types::Decimal>()
        .or_else(|_| sqlx::types::Decimal::from_scientific(raw))
        .ok()?
        .round_dp(3);
    if decimal <= sqlx::types::Decimal::ZERO {
        return None;
    }
    Some(Quantity { value: decimal.normalize().to_string(), unit: "kg".to_owned() })
}

#[cfg(test)]
mod receiving_weight_tests {
    use super::{parse_positive_weight, receiving_weight};

    #[test]
    fn converts_dataman_weight_to_the_receiving_decimal_format() {
        assert_eq!(receiving_weight("3.6880000000000003e+001").map(|weight| weight.value), Some("36.88".to_owned()));
        assert!(receiving_weight("0.0000000000000000e+000").is_none());
    }

    #[test]
    fn loaded_and_tare_weights_report_negative_zero_precision_and_max_separately() {
        let cases = [
            ("-1", "Loaded truck weight cannot be negative."),
            ("0", "Loaded truck weight must be greater than zero."),
            ("1.2345", "Enter a number with up to 3 decimal places, e.g. 15000.000."),
            ("100000.001", "Loaded truck weight cannot be more than 100,000 kg."),
            ("999999999999999999999999999999999999", "Loaded truck weight cannot be more than 100,000 kg."),
        ];
        for (value, message) in cases {
            let error = parse_positive_weight(value, "grossWeight", "Loaded truck weight").unwrap_err();
            assert_eq!(error.fields.as_ref().and_then(|fields| fields.get("grossWeight")).map(String::as_str), Some(message));
        }
        let tare = parse_positive_weight("-1", "value", "Tare").unwrap_err();
        assert_eq!(tare.fields.as_ref().and_then(|fields| fields.get("value")).map(String::as_str), Some("Tare cannot be negative."));
    }
}

// V-8 / U4: people are shown by name, never by their internal id. A small
// in-memory map of user id -> display name, refreshed every minute.
static USER_NAMES: std::sync::LazyLock<std::sync::RwLock<HashMap<String, String>>> =
    std::sync::LazyLock::new(|| std::sync::RwLock::new(HashMap::new()));

pub async fn refresh_user_names(pool: &PgPool) {
    if let Ok(rows) = sqlx::query_as::<_, (String, String)>("SELECT id::text, display_name FROM users").fetch_all(pool).await {
        if let Ok(mut map) = USER_NAMES.write() {
            *map = rows.into_iter().collect();
        }
    }
}

/// The person's display name when `raw` is a user id; otherwise `raw` as is
/// (system actors such as erp_automation, or names already stored).
pub fn display_user(raw: &str) -> String {
    USER_NAMES.read().ok().and_then(|m| m.get(raw.trim()).cloned()).unwrap_or_else(|| raw.to_string())
}

fn row_to_visit(r: &sqlx::postgres::PgRow) -> Option<ReceivingVisit> {
    let id_uuid: uuid::Uuid = r.try_get("id").ok()?;
    let qc_status: String = r.try_get("qc_status").ok()?;
    let stored_grn_status: String = r.try_get("grn_status").ok()?;
    let official_grn_ref: Option<String> = r.try_get("official_grn_ref").ok().flatten();
    let grn_status = if stored_grn_status == "reference_recorded"
        && !matches!(qc_status.as_str(), "accepted" | "accepted_with_deduction")
        && official_grn_ref.as_deref().is_some_and(|reference| !reference.trim().is_empty())
    {
        "not_recorded".to_owned()
    } else {
        stored_grn_status
    };
    let exit_status: String = r.try_get("exit_status").ok()?;
    let tare_value: Option<String> = r.try_get("tare_weight_value").ok().flatten();
    let has_tare = tare_value.as_deref().is_some_and(|value| kg_weight(value).is_ok());
    let recorded_grn = grn_status == "reference_recorded"
        && official_grn_ref.as_deref().is_some_and(|number| !number.trim().is_empty());
    let accepted = qc_accepted(&qc_status);
    Some(ReceivingVisit {
        grn_qc_exception: r.try_get("grn_qc_exception").ok().flatten(),
        plate_override: r.try_get("plate_override").unwrap_or(false),
        plate_override_needs_review: r.try_get("plate_override_needs_review").unwrap_or(false),
        plate_override_requested_by: r.try_get("plate_override_requested_by").ok().flatten(),
        gate_duplicate_of: r.try_get::<Option<Uuid>, _>("gate_duplicate_of").ok().flatten().map(|id| id.to_string()),
        eligibility: ReceivingEligibility {
            qc_accepted: accepted,
            needs_tare: exit_status == "on_premises" && !has_tare,
            ready_exit: exit_status == "on_premises" && has_tare && accepted
                && !r.try_get::<bool, _>("plate_override_needs_review").unwrap_or(false),
            needs_grn: exit_status == "exited" && accepted && !recorded_grn,
        },
        id: id_uuid.to_string(),
        official_gate_entry_ref: r.try_get("official_gate_entry_ref").ok()?,
        vehicle_number: r.try_get("vehicle_number").ok()?,
        supplier_display_name: r.try_get("supplier_display_name").ok()?,
        material_display_name: r.try_get("material_display_name").ok()?,
        challan_ref: r.try_get("challan_ref").ok().flatten(),
        po_ref: r.try_get("po_ref").ok().flatten(),
        arrived_at: r.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("arrived_at").ok().flatten().map(|dt| dt.to_rfc3339()),
        gross_weight: {
            let v: Option<String> = r.try_get("gross_weight_value").ok().flatten();
            v.as_deref().and_then(receiving_weight)
        },
        tare_weight: {
            let v: Option<String> = r.try_get("tare_weight_value").ok().flatten();
            v.as_deref().and_then(receiving_weight)
        },
        notes: r.try_get("notes").ok().flatten(),
        qc_status,
        exit_status,
        grn_status,
        official_grn_ref,
        handwritten_grn_ref: r.try_get("handwritten_grn_ref").ok().flatten(),
        handwritten_grn_date: r.try_get::<Option<chrono::NaiveDate>, _>("handwritten_grn_date").ok().flatten().map(|date| date.to_string()),
        pending_grn_replacement: r.try_get::<Option<String>, _>("grn_replacement_ref").ok().flatten().map(|official_grn_ref| PendingGrnReplacement {
            official_grn_ref,
            reason: r.try_get::<Option<String>, _>("grn_replacement_reason").ok().flatten().unwrap_or_default(),
            requested_by_id: r.try_get::<Option<String>, _>("grn_replacement_requested_by").ok().flatten().unwrap_or_default(),
            requested_by: r.try_get::<Option<String>, _>("grn_replacement_requested_by_name").ok().flatten().unwrap_or_default(),
            requested_at: r.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("grn_replacement_requested_at").ok().flatten().map(|dt| dt.to_rfc3339()),
        }),
        physical_exit_at: r.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("physical_exit_at").ok().flatten().map(|dt| dt.to_rfc3339()),
        created_at: r.try_get::<chrono::DateTime<chrono::Utc>, _>("created_at").ok()?.to_rfc3339(),
        created_by: display_user(&r.try_get::<String, _>("created_by").ok()?),
        updated_at: r.try_get::<chrono::DateTime<chrono::Utc>, _>("updated_at").ok()?.to_rfc3339(),
        version: r.try_get::<i32, _>("version").ok()? as i64,
    })
}

fn user_row_to_user(r: &sqlx::postgres::PgRow) -> Option<User> {
    Some(User {
        id: r.try_get::<uuid::Uuid, _>("id").ok()?.to_string(),
        username: r.try_get("username").ok()?,
        display_name: r.try_get("display_name").ok()?,
        roles_json: r.try_get("roles_json").ok()?,
        synthetic: r.try_get::<bool, _>("synthetic").ok()?,
        active: r.try_get::<bool, _>("active").ok()?,
        must_change_password: r.try_get::<Option<bool>, _>("must_change_password").ok().flatten(),
    })
}

async fn row_to_package_view(pool: &PgPool, r: &sqlx::postgres::PgRow) -> Option<DocumentPackageView> {
    let id_uuid: uuid::Uuid = r.try_get("id").ok()?;
    let id = id_uuid.to_string();
    let package_ref: String = r.try_get("package_ref").ok()?;
    let visit_ids_json: String = r.try_get("visit_ids_json").ok()?;
    let visit_ids: Vec<String> = serde_json::from_str(&visit_ids_json).unwrap_or_default();
    let invoice_ref: Option<String> = r.try_get("invoice_ref").ok().flatten();
    let supplier: String = r.try_get("supplier_display_name").ok()?;
    let status: String = r.try_get("status").ok()?;
    let checklist_version: String = r.try_get("checklist_version").ok()?;
    let submitted_by: Option<String> = r.try_get::<Option<String>, _>("submitted_by").ok().flatten().map(|v| display_user(&v));
    let submitted_at: Option<String> = r.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("submitted_at").ok().flatten().map(|dt| dt.to_rfc3339());
    let created_by: String = display_user(&r.try_get::<String, _>("created_by").ok()?);
    let created_at: String = r.try_get::<chrono::DateTime<chrono::Utc>, _>("created_at").ok()?.to_rfc3339();
    let updated_at: String = r.try_get::<chrono::DateTime<chrono::Utc>, _>("updated_at").ok()?.to_rfc3339();
    let version: i64 = r.try_get::<i32, _>("version").ok()? as i64;

    // Items
    let item_rows = sqlx::query("SELECT * FROM package_items WHERE package_id = $1").bind(&id_uuid).fetch_all(pool).await.ok()?;
    let mut items = Vec::new();
    for ir in &item_rows {
        let cat: String = ir.try_get("category").ok()?;
        let state: String = ir.try_get("state").ok()?;
        let reason: Option<String> = ir.try_get("not_applicable_reason").ok().flatten();
        let ho_check: String = ir.try_get("ho_check").ok()?;
        let ho_note: Option<String> = ir.try_get("ho_note").ok().flatten();
        let na_approval: Option<String> = ir.try_get("na_approval").ok().flatten();
        let na_decision_note: Option<String> = ir.try_get("na_decision_note").ok().flatten();
        let file_rows = sqlx::query("SELECT * FROM document_files WHERE package_id = $1 AND category = $2 AND deleted_at IS NULL").bind(&id_uuid).bind(&cat).fetch_all(pool).await.ok()?;
        let files: Vec<DocumentFile> = file_rows.iter().filter_map(|fr| {
            Some(DocumentFile {
                id: fr.try_get::<uuid::Uuid, _>("id").ok()?.to_string(),
                name: fr.try_get("name").ok()?,
                size_bytes: fr.try_get::<i32, _>("size_bytes").ok()? as i64,
                mime_type: fr.try_get("mime_type").ok()?,
                uploaded_at: fr.try_get::<chrono::DateTime<chrono::Utc>, _>("uploaded_at").ok()?.to_rfc3339(),
                uploaded_by: fr.try_get("uploaded_by").ok()?,
                synthetic: fr.try_get::<bool, _>("synthetic").ok()?,
            })
        }).collect();
        items.push(DocumentItem {
            category: cat,
            state,
            files,
            not_applicable_reason: reason,
            na_approval,
            na_decision_note,
            ho_check,
            ho_note,
        });
    }

    // ERP milestones
    let erp_rows = sqlx::query("SELECT * FROM erp_milestones WHERE package_id = $1").bind(&id_uuid).fetch_all(pool).await.ok()?;
    let erp: Vec<ErpMilestone> = erp_rows.iter().filter_map(|er| {
        Some(ErpMilestone {
            milestone_type: er.try_get("milestone_type").ok()?,
            status: er.try_get("status").ok()?,
            data_man_ref: er.try_get("data_man_ref").ok().flatten(),
            erp_occurred_at: er.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("erp_occurred_at").ok().flatten().map(|dt| dt.to_rfc3339()),
            note: er.try_get("note").ok().flatten(),
            confirmed_by: er.try_get("confirmed_by").ok().flatten(),
            confirmed_at: er.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("confirmed_at").ok().flatten().map(|dt| dt.to_rfc3339()),
            source: er.try_get("source").ok().unwrap_or("manual_staff_confirmation".to_string()),
        })
    }).collect();

    // Reminders
    let rem_rows = sqlx::query("SELECT * FROM reminders WHERE package_id = $1").bind(&id_uuid).fetch_all(pool).await.ok()?;
    let reminders: Vec<Reminder> = rem_rows.iter().filter_map(|rr| {
        Some(Reminder {
            id: rr.try_get::<uuid::Uuid, _>("id").ok()?.to_string(),
            recipient: rr.try_get("recipient").ok()?,
            note: rr.try_get("note").ok()?,
            sent_by: rr.try_get("sent_by").ok()?,
            sent_at: rr.try_get::<chrono::DateTime<chrono::Utc>, _>("sent_at").ok()?.to_rfc3339(),
        })
    }).collect();

    // Corrections
    let corr_rows = sqlx::query("SELECT * FROM corrections WHERE package_id = $1").bind(&id_uuid).fetch_all(pool).await.ok()?;
    let corrections: Vec<CorrectionRequest> = corr_rows.iter().filter_map(|cr| {
        Some(CorrectionRequest {
            id: cr.try_get::<uuid::Uuid, _>("id").ok()?.to_string(),
            reason: cr.try_get("reason").ok()?,
            categories: serde_json::from_str(&cr.try_get::<String, _>("categories_json").ok()?).unwrap_or_default(),
            requested_by: cr.try_get("requested_by").ok()?,
            requested_at: cr.try_get::<chrono::DateTime<chrono::Utc>, _>("requested_at").ok()?.to_rfc3339(),
            resolved_at: cr.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("resolved_at").ok().flatten().map(|dt| dt.to_rfc3339()),
            response_note: cr.try_get("response_note").ok().flatten(),
        })
    }).collect();

    // History (timeline events for this package)
    let hist_rows = sqlx::query("SELECT * FROM timeline_events WHERE package_id = $1 ORDER BY at DESC").bind(&id_uuid).fetch_all(pool).await.ok()?;
    let history: Vec<TimelineEvent> = hist_rows.iter().filter_map(|hr| {
        Some(TimelineEvent {
            id: hr.try_get::<uuid::Uuid, _>("id").ok()?.to_string(),
            at: hr.try_get::<chrono::DateTime<chrono::Utc>, _>("at").ok()?.to_rfc3339(),
            actor: display_user(&hr.try_get::<String, _>("actor").ok()?),
            action: hr.try_get("action").ok()?,
            detail: hr.try_get::<Option<String>, _>("detail").ok().flatten().map(|d| document_labels(&d)),
            source: hr.try_get("source").ok().unwrap_or("app".to_string()),
        })
    }).collect();

    // Visits
    let mut visits = Vec::new();
    for vid in &visit_ids {
        let vid_uuid = Uuid::parse_str(vid).ok()?;
        if let Some(v) = sqlx::query("SELECT * FROM receiving_visits WHERE id = $1").bind(&vid_uuid).fetch_optional(pool).await.ok().flatten() {
            if let Some(visit) = row_to_visit(&v) {
                visits.push(visit);
            }
        }
    }

    // The supplier saved on the package can be an older DataMan party code; when all its
    // trucks name one supplier (kept current from DataMan), show that name.
    let supplier = match visits.first() {
        Some(first) if !first.supplier_display_name.trim().is_empty()
            && visits.iter().all(|v| v.supplier_display_name == first.supplier_display_name) => first.supplier_display_name.clone(),
        _ => supplier,
    };

    Some(DocumentPackageView {
        package_data: DocumentPackage {
            id,
            package_ref,
            visit_ids,
            invoice_ref,
            supplier_display_name: supplier,
            status,
            checklist_version,
            items,
            submitted_by,
            submitted_at,
            corrections,
            erp,
            reminders,
            history,
            accounting: r.try_get("accounting_state").ok().flatten(),
            accounting_checks: r.try_get("accounting_checks").ok(),
            created_by,
            created_at,
            updated_at,
            version,
        },
        visits,
    })
}

// ============================================================================
// QC HELPERS
// ============================================================================

async fn get_inspection_id_for_visit(pool: &PgPool, visit_id: &uuid::Uuid) -> Option<uuid::Uuid> {
    sqlx::query_scalar("SELECT id FROM qc_inspections WHERE visit_id = $1")
        .bind(visit_id)
        .fetch_optional(pool)
        .await
        .ok()
        .flatten()
}

async fn get_inspection_for_visit(pool: &PgPool, visit_id: &uuid::Uuid) -> Option<QcInspection> {
    let insp_id = get_inspection_id_for_visit(pool, visit_id).await?;
    let mut connection = match pool.acquire().await {
        Ok(connection) => connection,
        Err(error) => {
            tracing::error!(%error, "QC inspection connection unavailable");
            return None;
        }
    };
    load_qc_inspection(&mut connection, insp_id, *visit_id).await
}

async fn load_qc_inspection(connection: &mut sqlx::PgConnection, insp_id: Uuid, visit_id: Uuid) -> Option<QcInspection> {
    let insp_row: Option<sqlx::postgres::PgRow> = sqlx::query("SELECT * FROM qc_inspections WHERE id = $1").bind(&insp_id).fetch_optional(&mut *connection).await.ok().flatten();
    let insp_row = insp_row?;
    let qc_status: String = insp_row.try_get("qc_status").ok()?;

    let rev_rows = sqlx::query("SELECT * FROM qc_revisions WHERE inspection_id = $1 ORDER BY revision ASC").bind(&insp_id).fetch_all(&mut *connection).await.ok()?;
    let revisions: Vec<QcRevision> = rev_rows.iter().filter_map(|rr| {
        Some(QcRevision {
            revision: i64::from(rr.try_get::<i32, _>("revision").ok()?),
            state: rr.try_get("state").ok()?,
            measurements: serde_json::from_str(&rr.try_get::<String, _>("measurements_json").ok()?).unwrap_or_default(),
            remarks: rr.try_get("remarks").ok().flatten(),
            revision_reason: rr.try_get("revision_reason").ok().flatten(),
            recorded_by: rr.try_get("recorded_by").ok()?,
            recorded_at: rr.try_get::<chrono::DateTime<chrono::Utc>, _>("recorded_at").ok()?.to_rfc3339(),
        })
    }).collect();

    let review_rows = sqlx::query("SELECT * FROM qc_reviews WHERE inspection_id = $1 ORDER BY recorded_at ASC").bind(&insp_id).fetch_all(&mut *connection).await.ok()?;
    let reviews: Vec<QcReviewNote> = review_rows.iter().filter_map(|rr| {
        Some(QcReviewNote {
            outcome: rr.try_get("outcome").ok()?,
            reason: rr.try_get("reason").ok()?,
            demonstration_only: false,
            recorded_by: rr.try_get("recorded_by").ok()?,
            recorded_at: rr.try_get::<chrono::DateTime<chrono::Utc>, _>("recorded_at").ok()?.to_rfc3339(),
            for_revision: i64::from(rr.try_get::<i32, _>("for_revision").ok()?),
        })
    }).collect();

    Some(QcInspection {
        inspection_id: insp_id.to_string(),
        visit_id: visit_id.to_string(),
        qc_status,
        revisions,
        reviews,
        deduction_calculation: DeductionCalculation {
            status: "not_configured".to_string(),
            value: None,
        },
    })
}

pub(crate) async fn add_timeline_event(
    pool: &PgPool,
    visit_id: Option<&uuid::Uuid>,
    package_id: Option<&uuid::Uuid>,
    actor: &str,
    action: &str,
    detail: Option<&str>,
    source: &str,
) {
    sqlx::query(
        "INSERT INTO timeline_events (id, visit_id, package_id, at, actor, action, detail, source) VALUES ($1, $2, $3, $4, $5, $6, $7, $8)",
    )
    .bind(uuid::Uuid::now_v7())
    .bind(visit_id)
    .bind(package_id)
    .bind(&chrono::Utc::now())
    .bind(actor)
    .bind(action)
    .bind(detail)
    .bind(source)
    .execute(pool)
    .await
    .ok();
}

/// Record a timeline event inside an active transaction (commit-before-idempotency-storage safety).
async fn add_timeline_event_tx(
    tx: &mut sqlx::postgres::PgConnection,
    visit_id: Option<&uuid::Uuid>,
    package_id: Option<&uuid::Uuid>,
    actor: &str,
    action: &str,
    detail: Option<&str>,
    source: &str,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO timeline_events (id, visit_id, package_id, at, actor, action, detail, source) VALUES ($1, $2, $3, $4, $5, $6, $7, $8)",
    )
    .bind(uuid::Uuid::now_v7())
    .bind(visit_id)
    .bind(package_id)
    .bind(&chrono::Utc::now())
    .bind(actor)
    .bind(action)
    .bind(detail)
    .bind(source)
    .execute(tx)
    .await?;
    Ok(())
}
