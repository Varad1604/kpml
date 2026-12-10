use super::{auth, stamp_request_path, AppState};
use axum::{
    http::{Method, StatusCode},
    middleware, Router,
};
use axum_test::TestServer;
use serde_json::{json, Value};
use sqlx::PgPool;
use std::sync::Arc;
use uuid::Uuid;

const ROLES: &[&str] = &[
    "gate",
    "gate_doc",
    "gate_doc_authority",
    "qc",
    "qc_reviewer",
    "ho",
    "accountant",
    "head_accountant",
    "admin",
];

const R64_MATERIAL_GATE: &str = "DHOGate 2026 QA-R64-MATERIAL";
const R64_SUPPLIER_GATE: &str = "DHOGate 2026 QA-R64-SUPPLIER";
const R64_UNAPPROVED_MATERIAL: &str = "QA-R64-unapproved-material";
const R64_UNAPPROVED_SUPPLIER: &str = "QA-R64-unapproved-supplier";

struct Case {
    method: Method,
    route: &'static str,
    body: Value,
    allowed: &'static [&'static str],
    package: bool,
    initial_status: Option<&'static str>,
}

async fn version_of(pool: &PgPool, id: Uuid, package: bool) -> sqlx::Result<String> {
    let sql = if package { "SELECT version FROM document_packages WHERE id=$1" } else { "SELECT version FROM receiving_visits WHERE id=$1" };
    Ok(sqlx::query_scalar::<_, i32>(sql).bind(id).fetch_one(pool).await?.to_string())
}

async fn snapshot(pool: &PgPool, id: Uuid, package: bool) -> sqlx::Result<Value> {
    let sql = if package {
        "SELECT jsonb_build_object('package', to_jsonb(p), 'items',          (SELECT jsonb_agg(to_jsonb(i) ORDER BY i.id) FROM package_items i WHERE i.package_id=p.id))          FROM document_packages p WHERE p.id=$1"
    } else {
        "SELECT to_jsonb(v) FROM receiving_visits v WHERE v.id=$1"
    };
    sqlx::query_scalar(sql).bind(id).fetch_one(pool).await
}

async fn seed_package_visit(pool: &PgPool) -> sqlx::Result<Uuid> {
    let id = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO receiving_visits (id,official_gate_entry_ref,vehicle_number,supplier_display_name,
         material_display_name,created_by,qc_status,exit_status,grn_status,official_grn_ref)
         VALUES ($1,$2,'MH12AB1234','Supplier','Material','fixture','accepted','exited','reference_recorded','GRN-FIXTURE-' || $1::text)",
    ).bind(id).bind(id.to_string()).execute(pool).await?;
    Ok(id)
}

/// Round 10 R9-1: a second Document Authority to approve an official GRN over a handwritten GRN.
async fn second_approver(server: &TestServer, pool: &PgPool, username: &str) -> Result<String, Box<dyn std::error::Error>> {
    let salt = Uuid::now_v7().to_string();
    let hash = auth::hash_password("Initial role test password", &salt).map_err(|error| error.to_string())?;
    sqlx::query("INSERT INTO users (username,password_hash,password_salt,display_name,roles_json) VALUES ($1,$2,$3,$1,'[\"gate_doc_authority\"]')")
        .bind(username).bind(&hash).bind(&salt).execute(pool).await?;
    let login = server.post("/api/v1/auth/login")
        .add_header("host", "kpmpl.test").add_header("forwarded", "proto=https").add_header("x-requested-with", "kpmpl-web")
        .json(&json!({"username": username, "password": "Initial role test password"})).await;
    login.assert_status_ok();
    let cookie = login.headers().get_all("set-cookie").iter().find_map(|h| match h.to_str() {
        Ok(v) if v.starts_with(auth::COOKIE_NAME) => Some(v.split(';').next().unwrap_or_default().to_string()),
        _ => None,
    });
    Ok(cookie.ok_or("secure session cookie")?)
}

// Requires DATABASE_URL for a disposable PostgreSQL server with CREATE DATABASE permission.
#[sqlx::test(migrations = "../../migrations")]
#[ignore = "requires a disposable PostgreSQL server"]
async fn audited_write_role_matrix(pool: PgPool) -> Result<(), Box<dyn std::error::Error>> {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let scanner = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let scanner_addr = scanner.local_addr()?;
    let scan_task = tokio::spawn(async move {
        for _ in 0..2 {
            let (mut socket, _) = scanner.accept().await?;
            let mut packet = [0; 26];
            socket.read_exact(&mut packet).await?;
            assert_eq!(&packet[..10], b"zINSTREAM\0");
            socket.write_all(b"stream: OK\0").await?;
        }
        Ok::<_, std::io::Error>(())
    });
    let document_root = std::env::temp_dir().join(format!("kpmpl-role-test-{}", Uuid::now_v7()));
    let docs_store = kpmpl_infra::docstore::DocumentStore::new(&document_root);
    docs_store.ensure_ready().await?;
    let (manual_sync_tx, mut manual_sync_rx) = tokio::sync::broadcast::channel(4);
    let state = Arc::new(AppState {
        package_allows_handwritten_grn: false,
        overview_roles: super::handlers::overview_roles(None),
        pool: pool.clone(),
        dataman_url: None,
        erp: None,
        test_gate_prefills: std::collections::HashMap::new(),
        erp_automation: Some(crate::erp_automation::ErpAutomation {
            pool: pool.clone(),
            erp: None,
            poll_interval_secs: 60,
            manual_sync_tx,
        }),
        clamav: kpmpl_infra::clamav::ClamAvClient::new(
            scanner_addr.to_string(),
            std::time::Duration::from_secs(3),
        ),
        docs: docs_store.clone(),
        login_limiter: kpmpl_infra::ratelimit::LoginLimiter::default(),
        max_upload_bytes: 1024 * 1024,
    });
    let override_state = Arc::new(AppState {
        package_allows_handwritten_grn: true,
        overview_roles: super::handlers::overview_roles(Some("ho, qc")),
        ..(*state).clone()
    });
    let override_server = TestServer::new(
        Router::new().nest("/api/v1", crate::guards::guarded_api_routes(override_state.clone())).with_state(override_state)
    );
    let server = TestServer::new(
        Router::new()
            .nest("/api/v1", crate::guards::guarded_api_routes(state.clone()))
            .with_state(state)
            .layer(middleware::from_fn(crate::guards::json_errors))
            .layer(middleware::from_fn(stamp_request_path)),
    );
    // R3-M2: no session -> 401 before the body is parsed. R3-M3: Axum defaults become JSON.
    let unauth = server.post("/api/v1/receiving-visits")
        .add_header("content-type", "application/json")
        .text("{broken")
        .await;
    unauth.assert_status(StatusCode::UNAUTHORIZED);
    assert_eq!(unauth.json::<Value>()["error"]["code"], "UNAUTHENTICATED");
    let missing = server.get("/api/v1/no-such-route").await;
    missing.assert_status(StatusCode::NOT_FOUND);
    assert_eq!(missing.json::<Value>()["error"]["code"], "NOT_FOUND");
    let wrong_method = server.put("/api/v1/auth/login").await;
    wrong_method.assert_status(StatusCode::METHOD_NOT_ALLOWED);
    assert_eq!(wrong_method.json::<Value>()["error"]["code"], "METHOD_NOT_ALLOWED");
    let gate = &["gate", "gate_doc_authority"];
    let docs = &["gate_doc", "gate_doc_authority"];
    let cases = [
        Case {
            method: Method::PATCH,
            route: "/receiving-visits/{id}",
            package: false,
            initial_status: None,
            allowed: &["gate", "gate_doc_authority", "admin"],
            body: json!({"vehicleNumber":"MH12AB1234", "supplierDisplayName":"Supplier",
                "materialDisplayName":"Material", "grossWeight":{"value":"21000","unit":"kg"},
                "reason":"Corrected vehicle reference"}),
        },
        Case {
            method: Method::POST,
            route: "/receiving-visits/{id}/weighments",
            package: false,
            initial_status: None,
            allowed: gate,
            body: json!({"value":"8000","unit":"kg"}),
        },
        Case {
            method: Method::POST,
            route: "/receiving-visits/{id}/exit",
            package: false,
            initial_status: None,
            allowed: gate,
            body: json!({"physicalExitAt":"2026-12-05T09:00:00Z","millChecksConfirmed":true}),
        },
        Case {
            method: Method::POST,
            route: "/receiving-visits/{id}/grn-links",
            package: false,
            initial_status: None,
            allowed: gate,
            body: json!({"officialGrnRef":"GRN-A","verifiedInDataManByStaff":true}),
        },
        Case {
            method: Method::PATCH,
            route: "/document-packages/{id}",
            package: true,
            initial_status: None,
            allowed: docs,
            body: json!({"invoiceRef":"INV-A"}),
        },
        Case {
            method: Method::PUT,
            route: "/document-packages/{id}/items/qc_slip/applicability",
            package: true,
            initial_status: None,
            allowed: docs,
            body: json!({"notApplicableReason":"Supplier exemption"}),
        },
        Case {
            method: Method::POST,
            route: "/document-packages/{id}/actions",
            package: true,
            initial_status: Some("ready_for_gate_check"),
            allowed: &["gate_doc_authority"],
            body: json!({"kind":"submit_to_ho", "confirmComplete":true}),
        },
        Case {
            method: Method::POST,
            route: "/document-packages/{id}/actions",
            package: true,
            initial_status: Some("ready_for_gate_check"),
            allowed: &["gate_doc_authority"],
            body: json!({"kind":"back_to_draft", "reason":"Recheck invoice"}),
        },
        Case {
            method: Method::POST,
            route: "/head-office/cases/{id}/reminders",
            package: true,
            initial_status: Some("under_ho_review"),
            allowed: docs,
            body: json!({"note":"Check Plant Head approval"}),
        },
        Case {
            method: Method::POST,
            route: "/receiving-visits/{id}/qc-inspections",
            package: false,
            initial_status: None,
            allowed: &["qc"],
            body: json!({"intent":"submit","remarks":"QA-R63-wet sample observed","measurements":[
                {"code":"moisture","value":"8.50","unit":"percent"},
                {"code":"impurity","value":"2","unit":"percent"}]}),
        },
        Case {
            method: Method::POST,
            route: "/document-packages/{id}/actions",
            package: true,
            initial_status: Some("submitted_to_ho"),
            allowed: &["ho"],
            body: json!({"kind":"start_review"}),
        },
        Case {
            method: Method::POST,
            route: "/document-packages/{id}/accounting",
            package: true,
            initial_status: Some("verified"),
            allowed: &["accountant", "head_accountant"],
            body: json!({"kind":"start_accounting"}),
        },
        Case {
            method: Method::POST,
            route: "/head-office/cases/{id}/erp-milestones",
            package: true,
            initial_status: Some("under_ho_review"),
            allowed: &["ho"],
            body: json!({"type":"purchase_voucher","action":"confirm","dataManRef":"PV-1001","verifiedInDataManByStaff":true}),
        },
        Case {
            method: Method::POST,
            route: "/document-packages/{id}/erp-milestones/plant-head-approval",
            package: true,
            initial_status: Some("under_ho_review"),
            // V-5: the plain document operator no longer records Plant Head approval.
            allowed: &["gate_doc_authority", "ho"],
            body: json!({"type":"plant_head_grn_approval","action":"confirm","dataManRef":"GRN-1001","erpOccurredAt":"2026-12-01T10:00:00+05:30","verifiedInDataManByStaff":true}),
        },
        Case {
            method: Method::DELETE,
            route: "/document-packages/{id}/files/{id}",
            package: true,
            initial_status: None,
            allowed: docs,
            body: json!({"reason":"Replace the incorrect invoice"}),
        },
        Case {
            method: Method::POST,
            route: "/qc-inspections/{id}/decisions",
            package: false,
            initial_status: None,
            allowed: &["qc_reviewer"],
            body: json!({"outcome":"accepted","reason":""}),
        },
        Case {
            method: Method::POST,
            route: "/head-office/reviews",
            package: true,
            initial_status: Some("under_ho_review"),
            allowed: &["ho"],
            body: json!({"category":"supplier_invoice","check":"ok"}),
        },
        Case {
            method: Method::POST,
            route: "/accounting/cases/{id}/checks",
            package: true,
            initial_status: Some("with_accounting"),
            allowed: &["accountant"],
            body: json!({"checks":[{"type":"bill_passed","status":"ok"},
                {"type":"gst_checked","status":"ok"},{"type":"tds_checked","status":"ok"}]}),
        },
    ];
    let package_id: Uuid = sqlx::query_scalar(
        "INSERT INTO document_packages (package_ref,supplier_display_name,created_by,status,accounting_state)          VALUES ('BILL-TEST','Supplier','fixture','verified',$1) RETURNING id",
    )
    .bind(json!({"amounts":{"invoiceAmount":"123.45"}}))
    .fetch_one(&pool)
    .await?;
    // V-4: manual gate entries pick supplier/material from the known list.
    for (kind, value) in [("supplier", "Paper, \"North\""), ("material", "Recovered paper"), ("supplier", "Supplier"), ("material", "Material")] {
        sqlx::query("INSERT INTO reference_data (id, kind, value) VALUES ($1, $2, $3)")
            .bind(Uuid::now_v7()).bind(kind).bind(value).execute(&pool).await?;
        sqlx::query("UPDATE master_items SET approved=true,item_group='raw material' WHERE kind=$1 AND value=$2")
            .bind(kind).bind(value).execute(&pool).await?;
    }
    let file_id: Uuid = sqlx::query_scalar(
        "INSERT INTO document_files (package_id,category,name,size_bytes,mime_type,uploaded_by,scan_status,content)          VALUES ($1,'supplier_invoice','bill.pdf',8,'application/pdf','fixture','clean',$2) RETURNING id",
    )
    .bind(package_id)
    .bind(b"%PDF-1.7".as_slice())
    .fetch_one(&pool)
    .await?;
    let password_salt = Uuid::now_v7().to_string();
    let password_hash = auth::hash_password("Initial role test password", &password_salt)
        .map_err(|error| error.to_string())?;
    for role in ROLES {
        let user_id: Uuid = sqlx::query_scalar(
            "INSERT INTO users (username,password_hash,password_salt,display_name,roles_json)              VALUES ($1,$3,$4,$1,$2) RETURNING id",
        ).bind(format!("role-test-{role}")).bind(json!([role]).to_string()).bind(&password_hash).bind(&password_salt).fetch_one(&pool).await?;
        if *role == "gate" {
            // Existing installations may still have a lock from the previous policy.
            sqlx::query(
                "UPDATE users SET failed_login_count = 4, locked_until = NOW() + INTERVAL '15 minutes' WHERE id = $1",
            ).bind(user_id).execute(&pool).await?;
        }
        let login = server.post("/api/v1/auth/login")
            .add_header("host", "kpmpl.test")
            .add_header("forwarded", "proto=https")
            .add_header("x-requested-with", "kpmpl-web")
            .json(&json!({"username":format!("role-test-{role}"),"password":"Initial role test password"}))
            .await;
        login.assert_status_ok();
        let cookies = login.headers().get_all("set-cookie");
        let session_header = cookies
            .iter()
            .find_map(|header| match header.to_str() {
                Ok(value) if value.starts_with(auth::COOKIE_NAME) => Some(value),
                _ => None,
            })
            .expect("secure session cookie");
        assert!(session_header.contains("; Secure"));
        assert!(session_header.contains("; HttpOnly"));
        let cookie = session_header
            .split(';')
            .next()
            .expect("session cookie value")
            .to_owned();
        let me = server
            .get("/api/v1/auth/me")
            .add_header("cookie", &cookie)
            .await;
        me.assert_status_ok();
        if *role == "qc" {
            for management_role in ["qc_manager", "plant_head"] {
                sqlx::query("UPDATE users SET roles_json=$2 WHERE id=$1").bind(user_id)
                    .bind(json!([management_role]).to_string()).execute(&pool).await?;
                server.get("/api/v1/reports/overview").add_header("cookie", &cookie).await.assert_status_ok();
            }
            sqlx::query("UPDATE users SET roles_json=$2 WHERE id=$1").bind(user_id)
                .bind(json!([role]).to_string()).execute(&pool).await?;
            override_server.get("/api/v1/reports/overview").add_header("cookie", &cookie).await.assert_status_ok();
            let session = override_server.get("/api/v1/auth/me").add_header("cookie", &cookie).await;
            assert_eq!(session.json::<Value>()["data"]["overviewAllowed"], true);
        }
        assert_eq!(me.json::<Value>()["data"]["roles"], json!([role]));
        if ["gate", "gate_doc_authority"].contains(role) {
            let visit_id = Uuid::now_v7();
            sqlx::query("INSERT INTO receiving_visits
                (id,official_gate_entry_ref,vehicle_number,supplier_display_name,material_display_name,
                 gross_weight_value,gross_weight_unit,qc_status,exit_status,created_by)
                VALUES ($1,$2,'MH12AB1234','Supplier','Material','21000','kg','pending','on_premises','fixture')")
                .bind(visit_id).bind(format!("QA-C2-{role}-{visit_id}"))
                .execute(&pool).await?;
            let tare = server.post(&format!("/api/v1/receiving-visits/{visit_id}/weighments"))
                .add_header("cookie", &cookie)
                .add_header("x-requested-with", "kpmpl-web")
                .add_header("idempotency-key", Uuid::now_v7().to_string())
                .add_header("if-match", "1")
                .json(&json!({"value":"8000","unit":"kg"}))
                .await;
            tare.assert_status_ok();
            let exit = server.post(&format!("/api/v1/receiving-visits/{visit_id}/exit"))
                .add_header("cookie", &cookie)
                .add_header("x-requested-with", "kpmpl-web")
                .add_header("idempotency-key", Uuid::now_v7().to_string())
                .add_header("if-match", "2")
                .json(&json!({"physicalExitAt":chrono::Utc::now().to_rfc3339(),"millChecksConfirmed":true}))
                .await;
            exit.assert_status(StatusCode::CONFLICT);
            assert_eq!(exit.json::<Value>()["error"]["code"], "QC_NOT_ACCEPTED");
            sqlx::query("UPDATE receiving_visits SET qc_status='submitted' WHERE id=$1")
                .bind(visit_id).execute(&pool).await?;
            for (route, body) in [
                ("exit", json!({"physicalExitAt":chrono::Utc::now().to_rfc3339(),"millChecksConfirmed":true})),
                ("grn-links", json!({"officialGrnRef":"QA-R11-UNDECIDED","verifiedInDataManByStaff":true})),
            ] {
                let blocked = server.post(&format!("/api/v1/receiving-visits/{visit_id}/{route}"))
                    .add_header("cookie", &cookie)
                    .add_header("x-requested-with", "kpmpl-web")
                    .add_header("idempotency-key", Uuid::now_v7().to_string())
                    .add_header("if-match", "2").json(&body).await;
                blocked.assert_status(StatusCode::CONFLICT);
                assert_eq!(blocked.json::<Value>()["error"]["code"], "QC_NOT_ACCEPTED");
            }
            sqlx::query("UPDATE receiving_visits SET qc_status='pending' WHERE id=$1")
                .bind(visit_id).execute(&pool).await?;
            if *role == "gate_doc_authority" {
                for (decision, expected) in [("hold", "held"), ("void", "void")] {
                    let id = Uuid::now_v7();
                    sqlx::query("INSERT INTO receiving_visits
                        (id,official_gate_entry_ref,vehicle_number,supplier_display_name,material_display_name,created_by)
                        VALUES ($1,$2,'MH04HD8740','Supplier','Material','fixture')")
                        .bind(id).bind(format!("QA-R11-GRN-{id}")).execute(&pool).await?;
                    sqlx::query("INSERT INTO receiving_grn_exceptions (visit_id,grn_key,grn_ref)
                        VALUES ($1,kpmpl_grn_key('QA-R11-EARLY'),'QA-R11-EARLY')")
                        .bind(id).execute(&pool).await?;
                    let listed = server.get("/api/v1/grn-qc-exceptions").add_header("cookie", &cookie).await;
                    listed.assert_status_ok();
                    assert!(listed.json::<Value>()["data"].as_array().unwrap()
                        .iter().any(|entry| entry["visitId"] == id.to_string()));
                    let resolve = |reason: &str| {
                        server.post("/api/v1/grn-qc-exceptions")
                            .add_header("cookie", &cookie)
                            .add_header("x-requested-with", "kpmpl-web")
                            .add_header("idempotency-key", Uuid::now_v7().to_string())
                            .json(&json!({"visitId":id,"grnRef":"QA-R11-EARLY","decision":decision,"reason":reason}))
                    };
                    resolve("short").await.assert_status(StatusCode::UNPROCESSABLE_ENTITY);
                    let resolved = resolve("Reviewed with the receiving supervisor.").await;
                    resolved.assert_status_ok();
                    assert_eq!(resolved.json::<Value>()["data"]["state"], expected);
                    let block: bool = sqlx::query_scalar("SELECT kpmpl_grn_exception_blocks($1,'QA-R11-EARLY')")
                        .bind(id).fetch_one(&pool).await?;
                    assert_eq!(block, decision == "void");
                }
                let stamp = Uuid::now_v7().simple().to_string();
                let first_ref = format!("QA-R11-{stamp}");
                let second_ref = format!("qa r11 {stamp}");
                let create = |reference: &str, vehicle: &str| {
                    server.post("/api/v1/receiving-visits")
                        .add_header("cookie", &cookie)
                        .add_header("x-requested-with", "kpmpl-web")
                        .add_header("idempotency-key", Uuid::now_v7().to_string())
                        .json(&json!({
                            "officialGateEntryRef":reference,"vehicleNumber":vehicle,
                            "supplierDisplayName":"Supplier","materialDisplayName":"Material",
                            "grossWeight":{"value":"15000","unit":"kg"},"notes":"Manual race fixture for receiving."
                        }))
                };
                let (first, second) = tokio::join!(
                    async { create(&first_ref, "MH04HD8741").await },
                    async { create(&second_ref, "MH04HD8742").await }
                );
                let (winner, loser) = if first.status_code() == StatusCode::CREATED { (first, second) } else { (second, first) };
                winner.assert_status(StatusCode::CREATED);
                loser.assert_status(StatusCode::CONFLICT);
                let duplicate = loser.json::<Value>();
                assert_eq!(duplicate["error"]["code"], "DUPLICATE_GATE_ENTRY");
                assert_eq!(duplicate["error"]["meta"]["existingId"], winner.json::<Value>()["data"]["id"]);

                let pending_id = Uuid::now_v7();
                sqlx::query("INSERT INTO receiving_visits
                    (id, official_gate_entry_ref, vehicle_number, supplier_display_name, material_display_name,
                     created_by, qc_status, exit_status, tare_weight_value, grn_status, arrived_at)
                    VALUES ($1,$2,'MH20AB1234','QA supplier','WASTE KRAFT',
                            'fixture','accepted','on_premises','8000','not_recorded',NOW() - INTERVAL '10 days')")
                    .bind(pending_id).bind(format!("QA-exit-before-grn-{pending_id}")).execute(&pool).await?;
                let exit = server.post(&format!("/api/v1/receiving-visits/{pending_id}/exit"))
                    .add_header("cookie", &cookie)
                    .add_header("x-requested-with", "kpmpl-web")
                    .add_header("idempotency-key", Uuid::now_v7().to_string())
                    .add_header("if-match", "1")
                    .json(&json!({"physicalExitAt":chrono::Utc::now().to_rfc3339(),"millChecksConfirmed":true}))
                    .await;
                exit.assert_status_ok();
                let exited = exit.json::<Value>();
                assert_eq!(exited["data"]["exitStatus"], "exited");
                assert_eq!(exited["data"]["grnStatus"], "not_recorded");
                let pending = server.get("/api/v1/receiving-visits?grnStatus=official_pending")
                    .add_header("cookie", &cookie).await;
                pending.assert_status_ok();
                assert!(pending.json::<Value>()["data"]["data"].as_array().unwrap()
                    .iter().any(|row| row["id"] == pending_id.to_string()));
                for (suffix, qc, tare, grn) in [
                    ("qc-pending", "pending", None, "not_recorded"),
                    ("qc-progress", "in_progress", None, "not_recorded"),
                    ("tare-pending", "accepted", None, "not_recorded"),
                    ("grn-pending", "accepted", Some("8000"), "not_recorded"),
                ] {
                    sqlx::query("INSERT INTO receiving_visits
                        (id, official_gate_entry_ref, vehicle_number, supplier_display_name, material_display_name,
                         created_by, qc_status, exit_status, tare_weight_value, grn_status)
                        VALUES ($1,$2,'QA-R64-COUNT-TRUCK','QA-R64-count-supplier','WASTE KRAFT',
                         'fixture',$3,'on_premises',$4,$5)")
                        .bind(Uuid::now_v7())
                        .bind(format!("QA-R64-count-{suffix}-{}", Uuid::now_v7()))
                        .bind(qc)
                        .bind(tare)
                        .bind(grn)
                        .execute(&pool)
                        .await?;
                }

                let counts = server.get("/api/v1/receiving-visits/counts?days=7")
                    .add_header("cookie", &cookie).await;
                counts.assert_status_ok();
                let counts = counts.json::<Value>()["data"].clone();
                let overview = server.get("/api/v1/reports/overview")
                    .add_header("cookie", &cookie).await;
                overview.assert_status_ok();
                let overview = overview.json::<Value>()["data"].clone();
                assert_eq!(overview["gate"]["needsTare"], counts["needsTare"]);
                assert_eq!(overview["gate"]["grnPending"], counts["grnPending"]);

                let waiting_qc = server.get("/api/v1/receiving-visits?gateWork=waiting_qc&sinceDays=7&pageSize=1")
                    .add_header("cookie", &cookie).await;
                waiting_qc.assert_status_ok();
                assert_eq!(waiting_qc.json::<Value>()["data"]["total"], overview["qc"]["awaitingInspection"]);
                let pending_grn = server.get("/api/v1/receiving-visits?qcStatus=accepted&qcStatus=accepted_with_deduction&grnStatus=official_pending&pageSize=1")
                    .add_header("cookie", &cookie).await;
                pending_grn.assert_status_ok();
                assert_eq!(pending_grn.json::<Value>()["data"]["total"], counts["grnPending"]);

                let recent_id = Uuid::now_v7();
                let older_id = Uuid::now_v7();
                for (id, suffix, age) in [(recent_id, "recent", 0), (older_id, "older", 10)] {
                    sqlx::query("INSERT INTO document_packages (id, package_ref, invoice_ref, supplier_display_name, created_by, created_at, updated_at)
                        VALUES ($1, $2, $3, 'QA-R64-Date-Supplier', 'fixture', NOW() - ($4 * INTERVAL '1 day'), NOW())")
                        .bind(id)
                        .bind(format!("QA-R64-DATE-PKG-{suffix}"))
                        .bind(format!("QA-R64-DATE-INV-{suffix}"))
                        .bind(age)
                        .execute(&pool)
                        .await?;
                }
                let recent_packages = server.get("/api/v1/document-packages?page=1&search=QA-R64-DATE-PKG&sinceDays=1")
                    .add_header("cookie", &cookie).await;
                recent_packages.assert_status_ok();
                assert_eq!(recent_packages.json::<Value>()["data"]["total"], 1);
                let all_packages = server.get("/api/v1/document-packages?page=1&search=QA-R64-DATE-PKG")
                    .add_header("cookie", &cookie).await;
                all_packages.assert_status_ok();
                assert_eq!(all_packages.json::<Value>()["data"]["total"], 2);
                server.get("/api/v1/document-packages?page=1&sinceDays=2")
                    .add_header("cookie", &cookie).await.assert_status(StatusCode::BAD_REQUEST);
            }
        }
        if *role == "gate" {
            let route = "/api/v1/receiving-visits";
            let key = Uuid::now_v7().to_string();
            let input = json!({
                "officialGateEntryRef": "QA receiving test",
                "vehicleNumber": "MH12AB1000",
                "supplierDisplayName": "Paper, \"North\"",
                "materialDisplayName": "Recovered paper",
                "grossWeight": { "value": "21000", "unit": "kg" },
                "notes": "Manual entry: QA test truck not in DataMan"
            });
            let submit = |request_key: String, body: Value| {
                let cookie = cookie.clone();
                let server = &server;
                async move {
                    server.post(route)
                        .add_header("cookie", &cookie)
                        .add_header("x-requested-with", "kpmpl-web")
                        .add_header("idempotency-key", request_key)
                        .json(&body)
                        .await
                }
            };
            let (first, replay) = tokio::join!(submit(key.clone(), input.clone()), submit(key.clone(), input.clone()));
            first.assert_status(StatusCode::CREATED);
            replay.assert_status(StatusCode::CREATED);
            assert_eq!(first.json::<Value>(), replay.json::<Value>());
            let mut edited = input.clone();
            edited["vehicleNumber"] = json!("MH12AB2000");
            submit(key, edited).await.assert_status(StatusCode::UNPROCESSABLE_ENTITY);
            let duplicate = submit(Uuid::now_v7().to_string(), input.clone()).await;
            duplicate.assert_status(StatusCode::CONFLICT);
            assert_eq!(
                duplicate.json::<Value>()["error"]["meta"]["existingId"],
                first.json::<Value>()["data"]["id"]
            );
            let mut arrival_within_skew = input.clone();
            arrival_within_skew["officialGateEntryRef"] = json!(format!("QA-R64-arrival-ok-{}", Uuid::now_v7()));
            arrival_within_skew["vehicleNumber"] = json!("MH12AB3000");
            arrival_within_skew["arrivedAt"] = json!((chrono::Utc::now() + chrono::Duration::minutes(9)).to_rfc3339());
            submit(Uuid::now_v7().to_string(), arrival_within_skew)
                .await
                .assert_status(StatusCode::CREATED);
            let mut arrival_over_skew = input.clone();
            arrival_over_skew["officialGateEntryRef"] = json!(format!("QA-R64-arrival-over-{}", Uuid::now_v7()));
            arrival_over_skew["vehicleNumber"] = json!("MH12AB4000");
            arrival_over_skew["arrivedAt"] = json!((chrono::Utc::now() + chrono::Duration::minutes(11)).to_rfc3339());
            let too_far_in_future = submit(Uuid::now_v7().to_string(), arrival_over_skew).await;
            too_far_in_future.assert_status(StatusCode::UNPROCESSABLE_ENTITY);
            assert!(
                too_far_in_future.text().contains("10 minutes in the future"),
                "{}",
                too_far_in_future.text()
            );
            let mut invalid = input;
            invalid["officialGateEntryRef"] = json!("QA incomplete gate form");
            invalid["grossWeight"]["unit"] = json!("t");
            submit(Uuid::now_v7().to_string(), invalid).await.assert_status(StatusCode::UNPROCESSABLE_ENTITY);
            // R3-M4 (generic): same key, different body on another route -> 422 IDEMPOTENCY_KEY_REUSED.
            let visit_id: Uuid = sqlx::query_scalar("SELECT id FROM receiving_visits WHERE official_gate_entry_ref='QA receiving test'")
                .fetch_one(&pool).await?;
            let tare_key = Uuid::now_v7().to_string();
            let tare = |value: &'static str, version: String| {
                let cookie = cookie.clone();
                let server = &server;
                let tare_key = tare_key.clone();
                async move {
                    server.post(&format!("/api/v1/receiving-visits/{visit_id}/weighments"))
                        .add_header("cookie", &cookie)
                        .add_header("x-requested-with", "kpmpl-web")
                        .add_header("idempotency-key", tare_key)
                        .add_header("if-match", version)
                        .json(&json!({"value": value, "unit": "kg"}))
                        .await
                }
            };
            let v1 = version_of(&pool, visit_id, false).await?;
            let first_tare = tare("8000", v1.clone()).await;
            first_tare.assert_status_ok();
            tare("8000", v1.clone()).await.assert_status_ok();
            let reused = tare("8100", v1).await;
            reused.assert_status(StatusCode::UNPROCESSABLE_ENTITY);
            assert_eq!(reused.json::<Value>()["error"]["code"], "IDEMPOTENCY_KEY_REUSED");
            // R4-G7: kind "gross" is refused, a numeric weight gets a field hint, and the web
            // app's camelCase correctionReason is honoured on a tare correction.
            let weigh = |body: Value, version: String| {
                let cookie = cookie.clone();
                let server = &server;
                async move {
                    server.post(&format!("/api/v1/receiving-visits/{visit_id}/weighments"))
                        .add_header("cookie", &cookie)
                        .add_header("x-requested-with", "kpmpl-web")
                        .add_header("idempotency-key", Uuid::now_v7().to_string())
                        .add_header("if-match", version)
                        .json(&body)
                        .await
                }
            };
            let over_tare_limit = weigh(
                json!({"kind": "tare", "value": "100001", "unit": "kg"}),
                version_of(&pool, visit_id, false).await?,
            )
            .await;
            over_tare_limit.assert_status(StatusCode::UNPROCESSABLE_ENTITY);
            assert!(
                over_tare_limit.text().contains("100,000 kg"),
                "{}",
                over_tare_limit.text()
            );
            let gross = weigh(json!({"kind": "gross", "value": "9000", "unit": "kg"}), version_of(&pool, visit_id, false).await?).await;
            gross.assert_status(StatusCode::UNPROCESSABLE_ENTITY);
            assert!(gross.text().contains("tare"), "{}", gross.text());
            let numeric = weigh(json!({"kind": "tare", "value": 8200, "unit": "kg"}), version_of(&pool, visit_id, false).await?).await;
            numeric.assert_status(StatusCode::UNPROCESSABLE_ENTITY);
            let hint = numeric.json::<Value>()["error"]["message"].as_str().unwrap_or_default().to_string();
            assert!(hint.contains("'value'") && !hint.contains("deserialize"), "{hint}");
            let corrected = weigh(json!({"kind": "tare", "value": "8200", "unit": "kg", "correctionReason": "Truck weighed again."}), version_of(&pool, visit_id, false).await?).await;
            corrected.assert_status_ok();
            // R3-M2: a role without the permission gets 403 even for a broken body.
            let forbidden = server.post("/api/v1/document-packages")
                .add_header("cookie", &cookie)
                .add_header("x-requested-with", "kpmpl-web")
                .add_header("idempotency-key", Uuid::now_v7().to_string())
                .add_header("content-type", "application/json")
                .text("{not json")
                .await;
            forbidden.assert_status(StatusCode::FORBIDDEN);
            assert_eq!(forbidden.json::<Value>()["error"]["code"], "FORBIDDEN");
            let report = server.get("/api/v1/reports/receiving.csv").add_header("cookie", &cookie).await;
            report.assert_status_ok();
            assert!(report.text().contains(r#""Paper, ""North""""#));
        }
        let bill = server
            .get(&format!("/api/v1/document-files/{file_id}/content"))
            .add_header("cookie", &cookie)
            .await;
        // S7-3: same rule as opening the package (gate gets 403 on both).
        let bill_status = if ["gate", "qc", "qc_reviewer"].contains(role) {
            StatusCode::FORBIDDEN
        } else {
            StatusCode::OK
        };
        assert_eq!(bill.status_code(), bill_status, "{role} bill file");
        let package = server
            .get(&format!("/api/v1/document-packages/{package_id}"))
            .add_header("cookie", &cookie)
            .await;
        if ["gate", "qc", "qc_reviewer"].contains(role) {
            package.assert_status(StatusCode::FORBIDDEN);
        } else {
            package.assert_status_ok();
            let data = &package.json::<Value>()["data"];
            assert_eq!(
                data["accounting"]["amounts"]["invoiceAmount"].as_str(),
                if ["accountant", "head_accountant"].contains(role) {
                    Some("123.45")
                } else {
                    None
                },
                "{role} accounting amounts",
            );
        }
        if docs.contains(role) {
            let before = snapshot(&pool, package_id, true).await?;
            let edit = server
                .patch(&format!("/api/v1/document-packages/{package_id}"))
                .add_header("cookie", &cookie)
                .add_header("x-requested-with", "kpmpl-web")
                .add_header("idempotency-key", Uuid::now_v7().to_string())
                .add_header("if-match", version_of(&pool, package_id, true).await?)
                .json(&json!({"invoiceRef":"blocked"}))
                .await;
            edit.assert_status(StatusCode::CONFLICT);
            let na = server
                .put(&format!(
                    "/api/v1/document-packages/{package_id}/items/supplier_invoice/applicability"
                ))
                .add_header("cookie", &cookie)
                .add_header("x-requested-with", "kpmpl-web")
                .add_header("idempotency-key", Uuid::now_v7().to_string())
                .add_header("if-match", version_of(&pool, package_id, true).await?)
                .json(&json!({}))
                .await;
            na.assert_status(StatusCode::UNPROCESSABLE_ENTITY);
            assert_eq!(before, snapshot(&pool, package_id, true).await?);
        }
        // R3-L3: the Authority sees the overview (counts only); the plain gate role does not.
        let reporting = &[
            "gate_doc_authority",
            "qc_reviewer",
            "ho",
            "accountant",
            "head_accountant",
            "admin",
        ];
        let grn_approvers = &["gate_doc_authority", "ho"];
        let qc_queue = &["gate", "gate_doc_authority", "qc", "qc_reviewer"];
        let sync_audit = &["accountant", "admin"];
        let reads: &[(&str, &[&str])] = &[
            ("/receiving-visits", ROLES),
            ("/qc/queue", qc_queue),
            ("/qc/review-queue", &["qc", "qc_reviewer"]),
            ("/reports/overview", reporting),
            ("/grn-replacement-approvals", grn_approvers),
            (
                "/reports/receiving.csv",
                &[
                    "gate",
                    "gate_doc_authority",
                    "ho",
                    "accountant",
                    "head_accountant",
                    "admin",
                ],
            ),
            (
                "/document-packages",
                &[
                    "gate_doc",
                    "gate_doc_authority",
                    "ho",
                    "accountant",
                    "head_accountant",
                    "admin",
                ],
            ),
            ("/head-office/cases", &["ho", "admin"]),
            ("/erp/sync/status", sync_audit),
            ("/erp/sync/log", sync_audit),
            ("/erp/reconciliation/queue", sync_audit),
        ];
        for (route, allowed) in reads {
            let response = server
                .get(&format!("/api/v1{route}"))
                .add_header("cookie", &cookie)
                .await;
            if allowed.contains(role) {
                assert!(
                    response.status_code().is_success(),
                    "{role} {route}: {}",
                    response.text()
                );
                if *route == "/reports/overview" {
                    let documents = &response.json::<Value>()["data"]["documents"];
                    assert!(documents["withAccounting"].is_number());
                    assert!(documents["billPosted"].is_number());
                }
            } else {
                assert_eq!(
                    response.status_code(),
                    StatusCode::FORBIDDEN,
                    "{role} {route}"
                );
            }
        }
        if *role == "gate" {
            sqlx::query("INSERT INTO receiving_visits (official_gate_entry_ref,vehicle_number,supplier_display_name,material_display_name,created_by,arrived_at)
                SELECT 'QA-R63-page-' || n,'QA-R63-truck-' || n,'QA-R63-supplier','QA-R63-material','QA-R63-fixture', NOW() - n * interval '1 minute'
                FROM generate_series(1,204) n").execute(&pool).await?;
            let id: Uuid = sqlx::query_scalar("SELECT id FROM receiving_visits WHERE official_gate_entry_ref='QA-R63-page-204'").fetch_one(&pool).await?;
            let local = server.get(&format!("/api/v1/receiving-visits/{id}?local=1"))
                .add_header("cookie", &cookie).await;
            local.assert_status_ok();
            assert!(local.json::<Value>()["data"].get("dataMan").is_none());
            sqlx::query("INSERT INTO receiving_visits (official_gate_entry_ref,vehicle_number,supplier_display_name,material_display_name,created_by)
                VALUES ('QA-R63-DHOGate    2026  6894','QA-R63-truck','QA-R63-supplier','QA-R63-material','QA-R63-fixture')").execute(&pool).await?;
            let matches = server.get("/api/v1/receiving-visits?search=dhogate%20%202026%206894")
                .add_header("cookie", &cookie).await;
            matches.assert_status_ok();
            assert_eq!(matches.json::<Value>()["data"]["total"], 1, "case and whitespace normalized on both sides");
            for (page, size, first) in [(1, 50, 204), (5, 4, 4)] {
                let response = server.get(&format!("/api/v1/qc/queue?page={page}&status=pending&search=QA-R63-page-"))
                    .add_header("cookie", &cookie).await;
                response.assert_status_ok();
                let body = response.json::<Value>();
                let list = &body["data"];
                assert_eq!(list["total"], 204);
                assert_eq!(list["counts"]["pending"], 204);
                assert_eq!(list["data"].as_array().unwrap().len(), size);
                assert_eq!(list["data"][0]["visit"]["officialGateEntryRef"], format!("QA-R63-page-{first}"));
            }
        }
        if *role == "gate_doc" {
            sqlx::query("INSERT INTO document_packages (package_ref,supplier_display_name,created_by,status)
                SELECT 'QA-R63-package-' || n,'QA-R63-' || lpad(n::text, 3, '0'),'QA-R63-fixture','ready_for_gate_check'
                FROM generate_series(1,53) n").execute(&pool).await?;
            sqlx::query("INSERT INTO document_packages (package_ref,invoice_ref,supplier_display_name,created_by,status)
                VALUES ('QA-R64-PKG-3857','QA-R64-INV-6','QA-R64-Search Vendor','QA-R64-fixture','draft')")
                .execute(&pool).await?;
            for search in ["pkg-3857", "QA-R64-INV-6", "QA-R64-Search%20Vendor"] {
                let response = server.get(&format!("/api/v1/document-packages?search={search}"))
                    .add_header("cookie",&cookie).await;
                response.assert_status_ok();
                let result = response.json::<Value>();
                assert_eq!(result["data"]["total"], 1);
                assert_eq!(result["data"]["counts"]["draft"], 1);
                assert_eq!(result["data"]["data"][0]["packageRef"], "QA-R64-PKG-3857");
            }
            let response = server.get("/api/v1/document-packages?page=2&sort=supplier&status=ready_for_gate_check")
                .add_header("cookie", &cookie).await;
            response.assert_status_ok();
            let body = response.json::<Value>();
            let list = &body["data"];
            assert!(list["total"].as_i64().unwrap() >= 53);
            assert_eq!(list["total"], list["counts"]["ready_for_gate_check"]);
            assert_eq!(list["data"][0]["supplierDisplayName"], "QA-R63-051");
        }
        // R3-L2: junk filters are refused, not silently ignored.
        for junk in [
            "/receiving-visits?limit=100000",
            "/receiving-visits?from=2099&to=2000",
            "/receiving-visits?pageSize=-1",
            "/receiving-visits?pageSize=100000",
            "/receiving-visits?sinceDays=0",
            "/receiving-visits?exitStatus=gone",
            "/receiving-visits?qcStatus=nope",
            "/receiving-visits/counts?days=99999999",
            "/receiving-visits/counts?days=-5",
            "/receiving-visits/counts?days=abc",
            "/document-packages?limit=-1",
        ] {
            let response = server
                .get(&format!("/api/v1{junk}"))
                .add_header("cookie", &cookie)
                .await;
            assert_eq!(response.status_code(), StatusCode::BAD_REQUEST, "{role} {junk}: {}", response.text());
            let body = response.json::<Value>();
            assert!(matches!(body["error"]["code"].as_str(), Some("BAD_QUERY" | "BAD_REQUEST")), "{role} {junk}: {body}");
            assert!(!body.to_string().contains("deserialize"), "{role} {junk}: parser text leaked: {body}");
        }
        {
            let ok = server
                .get("/api/v1/receiving-visits?pageSize=10&page=1&sinceDays=7&qcStatus=pending&exitStatus=on_premises")
                .add_header("cookie", &cookie)
                .await;
            assert!(ok.status_code().is_success(), "{role}: {}", ok.text());
        }
        let sync = server
            .post("/api/v1/erp/sync/trigger")
            .add_header("cookie", &cookie)
            .add_header("x-requested-with", "kpmpl-web")
            .add_header("idempotency-key", Uuid::now_v7().to_string())
            .await;
        // Observe the real handler dispatch without connecting to DataMan.
        let expected = if sync_audit.contains(role) {
            StatusCode::OK
        } else {
            StatusCode::FORBIDDEN
        };
        assert_eq!(
            sync.status_code(),
            expected,
            "{role} manual sync: {}",
            sync.text()
        );
        if sync_audit.contains(role) {
            manual_sync_rx.try_recv()?;
        } else {
            assert_eq!(
                manual_sync_rx.try_recv(),
                Err(tokio::sync::broadcast::error::TryRecvError::Empty)
            );
        }

        let upload_id: Uuid = sqlx::query_scalar(
            "INSERT INTO document_packages (package_ref,supplier_display_name,created_by) VALUES ($1,'Supplier','fixture') RETURNING id",
        ).bind(Uuid::now_v7().to_string()).fetch_one(&pool).await?;
        let file_body = concat!(
            "--fixture\r\nContent-Disposition: form-data; name=\"category\"\r\n\r\nsupplier_invoice\r\n",
            "--fixture\r\nContent-Disposition: form-data; name=\"file\"; filename=\"test.pdf\"\r\n",
            "Content-Type: application/pdf\r\n\r\n%PDF-1.7\r\n--fixture--\r\n"
        );
        let before = snapshot(&pool, upload_id, true).await?;
        let upload = server
            .post(&format!("/api/v1/document-packages/{upload_id}/files"))
            .add_header("cookie", &cookie)
            .add_header("x-requested-with", "kpmpl-web")
            .add_header("idempotency-key", Uuid::now_v7().to_string())
            .add_header("if-match", "1")
            .content_type("multipart/form-data; boundary=fixture")
            .bytes(file_body.into())
            .await;
        let storage_key: Option<String> =
            sqlx::query_scalar("SELECT storage_key FROM document_files WHERE package_id=$1")
                .bind(upload_id)
                .fetch_optional(&pool)
                .await?;
        if docs.contains(role) {
            assert!(
                upload.status_code().is_success(),
                "{role} upload: {}",
                upload.text()
            );
            let key = storage_key.expect("allowed upload stores a file");
            docs_store.delete(&key).await?;
        } else {
            upload.assert_status(StatusCode::FORBIDDEN);
            assert!(storage_key.is_none());
            assert_eq!(before, snapshot(&pool, upload_id, true).await?);
        }

        let target_user = Uuid::now_v7();
        let target_name = format!("target-{target_user}");
        sqlx::query("INSERT INTO users (id,username,password_hash,password_salt,display_name) VALUES ($1,$2,'','',$2)")
            .bind(target_user).bind(&target_name).execute(&pool).await?;
        let created_username = format!("new-{target_user}");
        for (method, path, body, username) in [
            (
                Method::POST,
                "/api/v1/admin/users".to_owned(),
                json!({"username":created_username,"displayName":"Test User","roles":["gate"]}),
                &created_username,
            ),
            (
                Method::PATCH,
                format!("/api/v1/admin/users/{target_user}"),
                json!({"displayName":"Changed"}),
                &target_name,
            ),
            (
                Method::POST,
                format!("/api/v1/admin/users/{target_user}/reset-password"),
                json!({}),
                &target_name,
            ),
        ] {
            let user_row = "SELECT to_jsonb(u) FROM users u WHERE username=$1";
            let before: Option<Value> = sqlx::query_scalar(user_row)
                .bind(username)
                .fetch_optional(&pool)
                .await?;
            let response = server
                .method(method, &path)
                .add_header("cookie", &cookie)
                .add_header("x-requested-with", "kpmpl-web")
                .add_header("idempotency-key", Uuid::now_v7().to_string())
                .json(&body)
                .await;
            let after: Option<Value> = sqlx::query_scalar(user_row)
                .bind(username)
                .fetch_optional(&pool)
                .await?;
            if *role == "admin" {
                assert!(
                    response.status_code().is_success(),
                    "{role} {path}: {}",
                    response.text()
                );
                assert_ne!(before, after, "{role} {path}");
            } else {
                assert_eq!(
                    response.status_code(),
                    StatusCode::FORBIDDEN,
                    "{role} {path}"
                );
                assert_eq!(before, after, "{role} {path}");
            }
        }

        if *role == "gate_doc_authority" {
            for allow_paper in [false, true] {
                let visit = Uuid::now_v7();
                sqlx::query("INSERT INTO receiving_visits(id, official_gate_entry_ref, vehicle_number,
                    supplier_display_name, material_display_name, created_by, qc_status, exit_status, grn_status, handwritten_grn_ref, handwritten_grn_date)
                    VALUES ($1,$2,'QA-R64','QA-R64-supplier','WASTE KRAFT','QA-R64-gate','accepted','exited','handwritten_recorded','QA-R64-paper-' || $1::text,current_date)")
                    .bind(visit).bind(format!("QA-R64-{visit}")).execute(&pool).await?;
                let app = if allow_paper { &override_server } else { &server };
                let package = || app.post("/api/v1/document-packages").add_header("cookie", &cookie)
                    .add_header("x-requested-with", "kpmpl-web").add_header("idempotency-key", Uuid::now_v7().to_string())
                    .json(&json!({"visitIds":[visit],"invoiceRef":format!("QA-R64-{visit}")}));
                if !allow_paper {
                    let denied = package().await;
                    denied.assert_status(StatusCode::CONFLICT);
                    assert_eq!(denied.json::<Value>()["error"]["message"], "Record the official GRN No. from DataMan for every truck before making a package.");
                    // Round 10 R9-1: an official GRN over a handwritten GRN needs a reason and another
                    // Document Authority's approval.
                    let official = app.post(&format!("/api/v1/receiving-visits/{visit}/grn-links")).add_header("cookie",&cookie)
                        .add_header("x-requested-with","kpmpl-web").add_header("idempotency-key",Uuid::now_v7().to_string())
                        .add_header("if-match","1").json(&json!({"officialGrnRef":"QA-R64-official","verifiedInDataManByStaff":true,
                            "replacementReason":"Official GRN made in DataMan"})).await;
                    official.assert_status(StatusCode::ACCEPTED);
                    let approver = second_approver(app, &pool, "role-test-approver-r64").await?;
                    let official = app.post(&format!("/api/v1/receiving-visits/{visit}/grn-replacement-decisions")).add_header("cookie",&approver)
                        .add_header("x-requested-with","kpmpl-web").add_header("idempotency-key",Uuid::now_v7().to_string())
                        .add_header("if-match","2").json(&json!({"decision":"approve","note":"Verified against DataMan."})).await;
                    official.assert_status_ok();
                    assert_eq!(official.json::<Value>()["data"]["grnStatus"], "reference_recorded");
                }
                package().await.assert_status(StatusCode::CREATED);
            }
        }

        let entry = format!("gate-{}", Uuid::now_v7());
        let visit = server
            .post("/api/v1/receiving-visits")
            .add_header("cookie", &cookie)
            .add_header("x-requested-with", "kpmpl-web")
            .add_header("idempotency-key", Uuid::now_v7().to_string())
            .json(
                // S7-1: one open visit per plate, so each role's fixture truck has its own plate.
                // R10-1: in Indian format (MH12CR0001, MH12CR0002, ... by role).
                &json!({"officialGateEntryRef":entry,"vehicleNumber":format!("MH12CR{:04}", ROLES.iter().position(|r| r == role).unwrap_or(0) + 1),
                "supplierDisplayName":"Supplier","materialDisplayName":"Material",
                "grossWeight":{"value":"20000","unit":"kg"},"notes":"Manual entry: QA test truck"}),
            )
            .await;
        let visit_id: Option<Uuid> =
            sqlx::query_scalar("SELECT id FROM receiving_visits WHERE official_gate_entry_ref=$1")
                .bind(&entry)
                .fetch_optional(&pool)
                .await?;
        if gate.contains(role) {
            assert!(
                visit.status_code().is_success(),
                "{role} create visit: {}",
                visit.text()
            );
            assert!(visit_id.is_some());
        } else {
            visit.assert_status(StatusCode::FORBIDDEN);
            assert!(visit_id.is_none());
        }

        if *role == "gate" {
            let approved = super::handlers::approved_master_values(&pool, "material").await.unwrap();
            for grade in ["WASTE KRAFT", "WASTE PAPER (M) - POST CONSUMER", "MAIZE STARCH"] {
                assert!(approved.iter().any(|name| name == grade), "{grade}");
            }
            let unknown = server.post("/api/v1/receiving-visits")
                .add_header("cookie", &cookie)
                .add_header("x-requested-with", "kpmpl-web")
                .add_header("idempotency-key", Uuid::now_v7().to_string())
                .json(&json!({"officialGateEntryRef":"QA-R64-unknown","vehicleNumber":"QA-R64",
                    "supplierDisplayName":"Supplier","materialDisplayName":"QA-R64-unapproved",
                    "grossWeight":{"value":"12000","unit":"kg"},"notes":"QA-R64 manual entry"})).await;
            unknown.assert_status(StatusCode::UNPROCESSABLE_ENTITY);
            assert_eq!(unknown.json::<Value>()["error"]["code"], "UNKNOWN_MASTER");
            let id = visit_id.expect("Gate created the fixture visit");
            let before = snapshot(&pool, id, false).await?;
            for (action, status, body) in [
                (
                    "exit",
                    StatusCode::CONFLICT,
                    json!({"physicalExitAt":"2026-12-05T09:00:00Z","millChecksConfirmed":true}),
                ),
                (
                    "grn-links",
                    StatusCode::CONFLICT,
                    json!({"officialGrnRef":"GRN-01","verifiedInDataManByStaff":true}),
                ),
                (
                    "weighments",
                    StatusCode::UNPROCESSABLE_ENTITY,
                    json!({"value":"20000","unit":"kg"}),
                ),
            ] {
                server
                    .post(&format!("/api/v1/receiving-visits/{id}/{action}"))
                    .add_header("cookie", &cookie)
                    .add_header("x-requested-with", "kpmpl-web")
                    .add_header("idempotency-key", Uuid::now_v7().to_string())
                    .add_header(
                        "if-match",
                        sqlx::query_scalar::<_, i32>("SELECT version FROM receiving_visits WHERE id=$1")
                            .bind(id).fetch_one(&pool).await?.to_string(),
                    )
                    .json(&body)
                    .await
                    .assert_status(status);
            }
            assert_eq!(before, snapshot(&pool, id, false).await?);
            sqlx::query("UPDATE receiving_visits SET qc_status = 'accepted', tare_weight_value = '8000',
                         arrived_at = NOW() - INTERVAL '2 hours' WHERE id = $1")
                .bind(id).execute(&pool).await?;
            let exit = |at: chrono::DateTime<chrono::Utc>, version: &str| {
                server.post(&format!("/api/v1/receiving-visits/{id}/exit"))
                    .add_header("cookie", &cookie)
                    .add_header("x-requested-with", "kpmpl-web")
                    .add_header("idempotency-key", Uuid::now_v7().to_string())
                    .add_header("if-match", version)
                    .json(&json!({"physicalExitAt":at,"millChecksConfirmed":true}))
            };
            let now = chrono::Utc::now();
            exit(now + chrono::Duration::hours(1), "1").await.assert_status(StatusCode::CONFLICT);
            exit(now - chrono::Duration::hours(3), "1").await.assert_status(StatusCode::CONFLICT);
            let exited = exit(now, "1").await;
            exited.assert_status_ok();
            assert_eq!(exited.json::<Value>()["data"]["grnStatus"], "not_recorded");
            let linked = server.post(&format!("/api/v1/receiving-visits/{id}/grn-links"))
                .add_header("cookie", &cookie)
                .add_header("x-requested-with", "kpmpl-web")
                .add_header("idempotency-key", Uuid::now_v7().to_string())
                .add_header("if-match", "2")
                .json(&json!({"officialGrnRef":format!("GRN-EXIT-{role}"),"verifiedInDataManByStaff":true}))
                .await;
            linked.assert_status_ok();
            assert_eq!(linked.json::<Value>()["data"]["exitStatus"], "exited");

            let paper_visit = Uuid::now_v7();
            sqlx::query(
                "INSERT INTO receiving_visits (id, official_gate_entry_ref, vehicle_number,
                    supplier_display_name, material_display_name, tare_weight_value, qc_status, created_by)
                 VALUES ($1, $2, 'MH12AB1234', 'Supplier', 'Material', '8000', 'accepted', 'fixture')",
            ).bind(paper_visit).bind(paper_visit.to_string()).execute(&pool).await?;
            let link_grn = |version: &str, body: Value| {
                server.post(&format!("/api/v1/receiving-visits/{paper_visit}/grn-links"))
                    .add_header("cookie", &cookie)
                    .add_header("x-requested-with", "kpmpl-web")
                    .add_header("idempotency-key", Uuid::now_v7().to_string())
                    .add_header("if-match", version)
                    .json(&body)
            };
            // Round 10 R9-1: handwritten GRNs need the plant policy on, and a date between the
            // truck's arrival day and today (IST).
            let date = (now + chrono::Duration::minutes(330)).date_naive().to_string();
            let initial = server.get(&format!("/api/v1/receiving-visits/{paper_visit}")).add_header("cookie", &cookie).await;
            assert_eq!(initial.json::<Value>()["data"]["grnStatus"], "not_recorded");
            link_grn("1", json!({"handwrittenGrnRef":"PAPER-007","handwrittenGrnDate":date})).await
                .assert_status(StatusCode::UNPROCESSABLE_ENTITY);
            let paper = override_server.post(&format!("/api/v1/receiving-visits/{paper_visit}/grn-links"))
                .add_header("cookie", &cookie)
                .add_header("x-requested-with", "kpmpl-web")
                .add_header("idempotency-key", Uuid::now_v7().to_string())
                .add_header("if-match", "1")
                .json(&json!({"handwrittenGrnRef":"PAPER-007","handwrittenGrnDate":date})).await;
            paper.assert_status_ok();
            let data = paper.json::<Value>();
            assert_eq!(data["data"]["handwrittenGrnRef"], "PAPER-007");
            assert_eq!(data["data"]["handwrittenGrnDate"], date);
            assert_eq!(data["data"]["grnStatus"], "handwritten_recorded");
            assert!(data["data"]["officialGrnRef"].is_null());
            server.post(&format!("/api/v1/receiving-visits/{paper_visit}/exit"))
                .add_header("cookie", &cookie)
                .add_header("x-requested-with", "kpmpl-web")
                .add_header("idempotency-key", Uuid::now_v7().to_string())
                .add_header("if-match", "2")
                .json(&json!({"physicalExitAt":now,"millChecksConfirmed":true}))
                .await.assert_status_ok();
            link_grn("3", json!({"officialGrnRef":"DM-094","verifiedInDataManByStaff":false}))
                .await.assert_status(StatusCode::CONFLICT);
            link_grn("3", json!({"officialGrnRef":"DM-094","verifiedInDataManByStaff":true,
                "replacementReason":"Official GRN made in DataMan"})).await.assert_status(StatusCode::ACCEPTED);
            let approver = second_approver(&server, &pool, "role-test-approver-paper").await?;
            let reconciled = server.post(&format!("/api/v1/receiving-visits/{paper_visit}/grn-replacement-decisions"))
                .add_header("cookie", &approver)
                .add_header("x-requested-with", "kpmpl-web")
                .add_header("idempotency-key", Uuid::now_v7().to_string())
                .add_header("if-match", "4")
                .json(&json!({"decision":"approve","note":"Verified against DataMan."})).await;
            reconciled.assert_status_ok();
            let data = reconciled.json::<Value>();
            assert_eq!(data["data"]["grnStatus"], "reference_recorded");
            assert_eq!(data["data"]["officialGrnRef"], "DM-094");
            assert_eq!(data["data"]["handwrittenGrnRef"], "PAPER-007");
            assert_eq!(data["data"]["exitStatus"], "exited");

            let rejected = Uuid::now_v7();
            sqlx::query(
                "INSERT INTO receiving_visits (id, official_gate_entry_ref, vehicle_number,
                    supplier_display_name, material_display_name, tare_weight_value, qc_status, created_by)
                 VALUES ($1, $2, 'MH12AB1234', 'Supplier', 'Material', '8000', 'rejected', 'fixture')",
            ).bind(rejected).bind(rejected.to_string()).execute(&pool).await?;
            let rejected_exit = server.post(&format!("/api/v1/receiving-visits/{rejected}/exit"))
                .add_header("cookie", &cookie)
                .add_header("x-requested-with", "kpmpl-web")
                .add_header("idempotency-key", Uuid::now_v7().to_string())
                .add_header("if-match", "1")
                .json(&json!({"physicalExitAt":now,"millChecksConfirmed":true}))
                .await;
            rejected_exit.assert_status(StatusCode::CONFLICT);
            assert_eq!(rejected_exit.json::<Value>()["error"]["code"], "QC_NOT_ACCEPTED");
        }
        if *role == "qc" {
            let closed = seed_package_visit(&pool).await?;
            sqlx::query("UPDATE receiving_visits SET exit_status='on_premises' WHERE id=$1")
                .bind(closed)
                .execute(&pool)
                .await?;
            server
                .post(&format!("/api/v1/receiving-visits/{closed}/qc-inspections"))
                .add_header("cookie", &cookie)
                .add_header("x-requested-with", "kpmpl-web")
                .add_header("idempotency-key", Uuid::now_v7().to_string())
                .add_header("if-match", "1")
                .json(&json!({"intent":"submit","measurements":[]}))
                .await
                .assert_status(StatusCode::CONFLICT);
        }
        if *role == "qc" {
            let id = seed_package_visit(&pool).await?;
            sqlx::query("UPDATE receiving_visits SET exit_status='on_premises',qc_status='pending' WHERE id=$1")
                .bind(id).execute(&pool).await?;
            let path = format!("/api/v1/receiving-visits/{id}/qc-inspections");
            let key = Uuid::now_v7().to_string();
            let combined_over = server.post(&path).add_header("cookie", &cookie)
                .add_header("x-requested-with","kpmpl-web").add_header("idempotency-key",Uuid::now_v7().to_string())
                .add_header("if-match","1")
                .json(&json!({"intent":"draft","measurements":[
                    {"code":"moisture","value":"60.01","unit":"percent"},
                    {"code":"impurity","value":"40.00","unit":"percent"}
                ]}))
                .await;
            combined_over.assert_status(StatusCode::UNPROCESSABLE_ENTITY);
            assert!(combined_over.text().contains("Moisture plus impurity must not exceed 100%"), "{}", combined_over.text());
            server.post(&path).add_header("cookie", &cookie)
                .add_header("x-requested-with","kpmpl-web").add_header("idempotency-key",Uuid::now_v7().to_string())
                .add_header("if-match","1")
                .json(&json!({"intent":"submit","measurements":[{"code":"moisture","value":"8.5","unit":"percent"},{"code":"impurity","value":"2","unit":"percent"}]}))
                .await.assert_status(StatusCode::UNPROCESSABLE_ENTITY);
            let submit = || {
                server
                    .post(&path)
                    .add_header("cookie", &cookie)
                    .add_header("x-requested-with", "kpmpl-web")
                    .add_header("idempotency-key", &key)
                    .add_header("if-match", "1")
                    .json(&json!({"intent":"submit","remarks":"QA-R63-wet sample observed","measurements":[
                        {"code":"moisture","value":"8.5","unit":"percent"},
                        {"code":"impurity","value":"2","unit":"percent"}
                    ]}))
            };
            let (first, second) = tokio::join!(async { submit().await }, async { submit().await });
            first.assert_status_ok();
            second.assert_status_ok();
            assert_eq!(first.json::<Value>(), second.json::<Value>());
            let counts: (i64, i64) = sqlx::query_as(
                "SELECT COUNT(DISTINCT i.id), COUNT(r.id) FROM qc_inspections i
                 LEFT JOIN qc_revisions r ON r.inspection_id=i.id WHERE i.visit_id=$1",
            )
            .bind(id)
            .fetch_one(&pool)
            .await?;
            assert_eq!(counts, (1, 1));
            sqlx::query("UPDATE receiving_visits SET qc_status = 'returned' WHERE id = $1")
                .bind(id).execute(&pool).await?;
            let mut form = json!({
                "intent": "draft",
                "measurements": [{"code":"moisture","value":"8","unit":"percent"},
                                 {"code":"impurity","value":"2","unit":"percent"}],
            });
            let save = |version: Option<&str>, body: &Value| {
                let request = server.post(&path)
                    .add_header("cookie", &cookie)
                    .add_header("x-requested-with", "kpmpl-web")
                    .add_header("idempotency-key", Uuid::now_v7().to_string());
                let request = match version {
                    Some(version) => request.add_header("if-match", version),
                    None => request,
                };
                request.json(body)
            };
            save(None, &form).await.assert_status(StatusCode::PRECONDITION_REQUIRED);
            save(Some("2"), &form).await.assert_status_ok();
            save(Some("3"), &form).await.assert_status_ok();
            let drafts: i64 = sqlx::query_scalar(
                "SELECT COUNT(*) FROM qc_revisions r JOIN qc_inspections i ON i.id = r.inspection_id
                 WHERE i.visit_id = $1 AND r.state = 'draft'",
            ).bind(id).fetch_one(&pool).await?;
            assert_eq!(drafts, 1);
            form["intent"] = json!("submit");
            save(Some("4"), &form).await.assert_status(StatusCode::UNPROCESSABLE_ENTITY);
            form["remarks"] = json!("QA-R63-wet sample observed");
            form["revisionReason"] = json!("Second sample verified");
            save(Some("4"), &form).await.assert_status_ok();
        }
        if *role == "gate_doc" {
            let id = seed_package_visit(&pool).await?;
            let create = || {
                server
                    .post("/api/v1/document-packages")
                    .add_header("cookie", &cookie)
                    .add_header("x-requested-with", "kpmpl-web")
                    .add_header("idempotency-key", Uuid::now_v7().to_string())
                    .json(&json!({"visitIds":[id]}))
            };
            let (first, second) = tokio::join!(async { create().await }, async { create().await });
            let statuses = [first.status_code(), second.status_code()];
            assert!(statuses.contains(&StatusCode::CREATED), "{statuses:?}");
            assert!(statuses.contains(&StatusCode::CONFLICT), "{statuses:?}");
            let links: i64 =
                sqlx::query_scalar("SELECT COUNT(*) FROM package_visits WHERE visit_id=$1")
                    .bind(id)
                    .fetch_one(&pool)
                    .await?;
            assert_eq!(links, 1);
        }
        let invoice = Uuid::now_v7().to_string();
        let linked_visit = seed_package_visit(&pool).await?;
        let new_package = server
            .post("/api/v1/document-packages")
            .add_header("cookie", &cookie)
            .add_header("x-requested-with", "kpmpl-web")
            .add_header("idempotency-key", Uuid::now_v7().to_string())
            .json(&json!({"invoiceRef":invoice,"visitIds":[linked_visit]}))
            .await;
        let exists: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM document_packages WHERE invoice_ref=$1)",
        )
        .bind(&invoice)
        .fetch_one(&pool)
        .await?;
        if docs.contains(role) {
            assert!(
                new_package.status_code().is_success(),
                "{role} create package: {}",
                new_package.text()
            );
            assert!(exists);
        } else {
            new_package.assert_status(StatusCode::FORBIDDEN);
            assert!(!exists);
        }
        if docs.contains(role) {
            let pending = seed_package_visit(&pool).await?;
            sqlx::query("UPDATE receiving_visits SET qc_status='pending' WHERE id=$1")
                .bind(pending)
                .execute(&pool)
                .await?;
            for id in [pending, linked_visit] {
                server
                    .post("/api/v1/document-packages")
                    .add_header("cookie", &cookie)
                    .add_header("x-requested-with", "kpmpl-web")
                    .add_header("idempotency-key", Uuid::now_v7().to_string())
                    .json(&json!({"visitIds":[id]}))
                    .await
                    .assert_status(StatusCode::CONFLICT);
            }
            server
                .post(&format!("/api/v1/document-packages/{package_id}/files"))
                .add_header("cookie", &cookie)
                .add_header("x-requested-with", "kpmpl-web")
                .add_header("idempotency-key", Uuid::now_v7().to_string())
                .add_header("if-match", version_of(&pool, package_id, true).await?)
                .content_type("multipart/form-data; boundary=fixture")
                .bytes(file_body.into())
                .await
                .assert_status(StatusCode::CONFLICT);
        }
        for case in &cases {
            let id = Uuid::now_v7();
            if case.package {
                sqlx::query("INSERT INTO document_packages (id,package_ref,supplier_display_name,created_by,status)                     VALUES ($1,$2,'Supplier','fixture',$3)")
                    .bind(id).bind(id.to_string()).bind(case.initial_status.unwrap_or("draft")).execute(&pool).await?;
                sqlx::query("INSERT INTO package_items (package_id,category,state,na_approval) VALUES ($1,'supplier_invoice',$2,$3)")
                    .bind(id).bind(if case.initial_status.is_some() { "not_applicable" } else { "missing" })
                    .bind(case.initial_status.map(|_| "approved")).execute(&pool).await?;
                if case.method == Method::PUT {
                    sqlx::query("INSERT INTO package_items (package_id,category) VALUES ($1,'qc_slip')")
                        .bind(id).execute(&pool).await?;
                }
            } else {
                sqlx::query("INSERT INTO receiving_visits (id,official_gate_entry_ref,vehicle_number,                     supplier_display_name,material_display_name,gross_weight_value,created_by)                     VALUES ($1,$2,'MH12AB1000','Supplier','Material','21000','fixture')")
                    .bind(id).bind(id.to_string()).execute(&pool).await?;
            }
            if case.method == Method::DELETE {
                sqlx::query("INSERT INTO document_files (id,package_id,category,name,size_bytes,mime_type,uploaded_by,content) VALUES ($1,$1,'supplier_invoice','fixture.pdf',8,'application/pdf','fixture',$2)")
                    .bind(id).bind(b"%PDF-1.7".as_slice()).execute(&pool).await?;
            }
            match case.route {
                "/receiving-visits/{id}/exit" => {
                    // Fixed arrival so the fixed exit time stays valid under the R4-G1 lower bound.
                    sqlx::query("UPDATE receiving_visits SET qc_status='accepted', tare_weight_value='8000', grn_status='reference_recorded', official_grn_ref='GRN-FIXTURE-' || $1::text, arrived_at='2026-12-05T08:00:00Z' WHERE id=$1")
                        .bind(id).execute(&pool).await?;
                }
                "/receiving-visits/{id}/grn-links" => {
                    sqlx::query("UPDATE receiving_visits SET qc_status='accepted', tare_weight_value='8000' WHERE id=$1")
                        .bind(id)
                        .execute(&pool)
                        .await?;
                }
                "/document-packages/{id}/actions" if case.body["kind"] == "submit_to_ho" => {
                    let linked_visit = seed_package_visit(&pool).await?;
                    sqlx::query("UPDATE document_packages SET visit_ids_json=$1 WHERE id=$2")
                        .bind(json!([linked_visit]).to_string())
                        .bind(id)
                        .execute(&pool)
                        .await?;
                    if *role == "gate_doc_authority" {
                        server
                            .post(&format!("/api/v1/document-packages/{id}/actions"))
                            .add_header("cookie", &cookie)
                            .add_header("x-requested-with", "kpmpl-web")
                            .add_header("idempotency-key", Uuid::now_v7().to_string())
                            .add_header("if-match", "1")
                            .json(&case.body)
                            .await
                            .assert_status(StatusCode::CONFLICT);
                    }
                    sqlx::query("UPDATE package_items SET state='attached' WHERE package_id=$1")
                        .bind(id).execute(&pool).await?;
                    for category in ["factory_grn", "weighbridge_slip"] {
                        sqlx::query("INSERT INTO package_items (package_id,category,state) VALUES ($1,$2,'attached')")
                            .bind(id).bind(category).execute(&pool).await?;
                    }
                    for category in ["supplier_invoice", "factory_grn", "weighbridge_slip"] {
                        sqlx::query("INSERT INTO document_files (package_id,category,name,size_bytes,mime_type,uploaded_by,scan_status,content)
                                     VALUES ($1,$2,'fixture.pdf',8,'application/pdf','fixture','clean',$3)")
                            .bind(id).bind(category).bind(b"%PDF-1.7".as_slice()).execute(&pool).await?;
                    }
                    for category in ["qc_slip", "supporting_bill", "eway_bill"] {
                        sqlx::query("INSERT INTO package_items (package_id,category,state,not_applicable_reason)
                                     VALUES ($1,$2,'not_applicable','Not required for fixture')")
                            .bind(id).bind(category).execute(&pool).await?;
                    }
                    // Round 5 N/A approval: submit is blocked while any mark is pending.
                    if *role == "gate_doc_authority" {
                        let blocked = server
                            .post(&format!("/api/v1/document-packages/{id}/actions"))
                            .add_header("cookie", &cookie)
                            .add_header("x-requested-with", "kpmpl-web")
                            .add_header("idempotency-key", Uuid::now_v7().to_string())
                            .add_header("if-match", "1")
                            .json(&case.body)
                            .await;
                        blocked.assert_status(StatusCode::CONFLICT);
                        assert_eq!(blocked.json::<Value>()["error"]["code"], "NA_PENDING_APPROVAL");
                        let decide = |category: &'static str, body: Value, version: &'static str| {
                            let cookie = cookie.clone();
                            let server = &server;
                            async move {
                                server
                                    .post(&format!("/api/v1/document-packages/{id}/items/{category}/na-decision"))
                                    .add_header("cookie", &cookie)
                                    .add_header("x-requested-with", "kpmpl-web")
                                    .add_header("idempotency-key", Uuid::now_v7().to_string())
                                    .add_header("if-match", version)
                                    .json(&body)
                                    .await
                            }
                        };
                        // Reject needs a 10+ character reason; a bad decision word is refused.
                        decide("qc_slip", json!({"decision":"reject"}), "1").await.assert_status(StatusCode::UNPROCESSABLE_ENTITY);
                        // V-6: approving needs a note as well.
                        decide("qc_slip", json!({"decision":"approve"}), "1").await.assert_status(StatusCode::UNPROCESSABLE_ENTITY);
                        decide("qc_slip", json!({"decision":"maybe"}), "1").await.assert_status(StatusCode::UNPROCESSABLE_ENTITY);
                        // Missing If-Match -> 428.
                        server
                            .post(&format!("/api/v1/document-packages/{id}/items/qc_slip/na-decision"))
                            .add_header("cookie", &cookie)
                            .add_header("x-requested-with", "kpmpl-web")
                            .add_header("idempotency-key", Uuid::now_v7().to_string())
                            .json(&json!({"decision":"approve"}))
                            .await
                            .assert_status(StatusCode::PRECONDITION_REQUIRED);
                        // The person who marked it can't decide it.
                        sqlx::query("UPDATE package_items SET na_marked_by=$2 WHERE package_id=$1 AND category='eway_bill'")
                            .bind(id).bind(user_id).execute(&pool).await?;
                        decide("eway_bill", json!({"decision":"approve","note":"Not needed for this load"}), "1").await.assert_status(StatusCode::CONFLICT);
                        sqlx::query("UPDATE package_items SET na_marked_by=NULL WHERE package_id=$1")
                            .bind(id).execute(&pool).await?;
                        decide("qc_slip", json!({"decision":"approve","note":"Checked with supplier"}), "1").await.assert_status_ok();
                        decide("supporting_bill", json!({"decision":"approve","note":"Not needed for this load"}), "2").await.assert_status_ok();
                        decide("eway_bill", json!({"decision":"approve","note":"Not needed for this load"}), "3").await.assert_status_ok();
                        // Already decided -> 409.
                        decide("eway_bill", json!({"decision":"approve","note":"Not needed for this load"}), "4").await.assert_status(StatusCode::CONFLICT);
                        sqlx::query("UPDATE document_packages SET version=1 WHERE id=$1").bind(id).execute(&pool).await?;
                    } else {
                        sqlx::query("UPDATE package_items SET na_approval='approved' WHERE package_id=$1 AND state='not_applicable'")
                            .bind(id).execute(&pool).await?;
                    }
                }
                _ => {}
            }
            let mut body = case.body.clone();
            // V-3: an invoice number is unique per supplier per financial year.
            if body.get("invoiceRef").is_some() {
                body["invoiceRef"] = json!(format!("INV-{role}").replace('_', "-"));
            }
            // R8-1: an official GRN is unique per financial year, so each role links its own.
            if body.get("officialGrnRef").is_some() {
                body["officialGrnRef"] = json!(format!("GRN-A-{role}").replace('_', "-"));
            }
            // S7-1: one open visit per plate, so each role corrects to its own plate.
            // R10-1: in Indian format (MH12FX0001, MH12FX0002, ... by role).
            if case.route == "/receiving-visits/{id}" {
                body["vehicleNumber"] = json!(format!("MH12FX{:04}", ROLES.iter().position(|r| r == role).unwrap_or(0) + 1));
            }
            match case.route {
                "/head-office/reviews" => body["packageId"] = json!(id),
                "/accounting/cases/{id}/checks" => {
                    sqlx::query(
                        "UPDATE document_packages SET accounting_state='{}'::jsonb WHERE id=$1",
                    )
                    .bind(id)
                    .execute(&pool)
                    .await?;
                }
                "/head-office/cases/{id}/erp-milestones" if body["type"] == "purchase_voucher" => {
                    if *role == "ho" {
                        server.post(&format!("/api/v1/head-office/cases/{id}/erp-milestones"))
                            .add_header("cookie", &cookie)
                            .add_header("x-requested-with", "kpmpl-web")
                            .add_header("idempotency-key", Uuid::now_v7().to_string())
                            .add_header("if-match", "1")
                            .json(&body).await.assert_status(StatusCode::CONFLICT);
                    }
                    sqlx::query("INSERT INTO erp_milestones (package_id, milestone_type, status, source)
                                 VALUES ($1, 'plant_head_grn_approval', 'confirmed', 'fixture')")
                        .bind(id).execute(&pool).await?;
                }
                "/qc-inspections/{id}/decisions" => {
                    sqlx::query("UPDATE receiving_visits SET qc_status='submitted' WHERE id=$1")
                        .bind(id)
                        .execute(&pool)
                        .await?;
                    sqlx::query("INSERT INTO qc_inspections (id,visit_id,qc_status) VALUES ($1,$1,'submitted')")
                        .bind(id).execute(&pool).await?;
                    sqlx::query("INSERT INTO qc_revisions (inspection_id,revision,state,measurements_json,recorded_by)                         VALUES ($1,1,'submitted','[]','fixture')")
                        .bind(id).execute(&pool).await?;
                }
                _ => {}
            }
            let before = snapshot(&pool, id, case.package).await?;
            let path = format!("/api/v1{}", case.route.replace("{id}", &id.to_string()));
            if case.method == Method::DELETE && case.allowed.contains(role) {
                server
                    .delete(&path)
                    .add_header("cookie", &cookie)
                    .add_header("x-requested-with", "kpmpl-web")
                    .add_header("idempotency-key", Uuid::now_v7().to_string())
                    .add_header("if-match", version_of(&pool, id, case.package).await?)
                    .await
                    .assert_status(StatusCode::UNPROCESSABLE_ENTITY);
                assert_eq!(before, snapshot(&pool, id, true).await?);
            }
            if case.route == "/receiving-visits/{id}" && *role == "gate" {
                // R4-G2 remainder: a correction can't change the loaded weight or use another unit.
                let before = snapshot(&pool, id, false).await?;
                for (value, unit) in [("20500", "kg"), ("21000", "t")] {
                    let mut weight_body = body.clone();
                    weight_body["grossWeight"] = json!({"value": value, "unit": unit});
                    server
                        .method(case.method.clone(), &path)
                        .add_header("cookie", &cookie)
                        .add_header("x-requested-with", "kpmpl-web")
                        .add_header("idempotency-key", Uuid::now_v7().to_string())
                        .add_header("if-match", "1")
                        .json(&weight_body)
                        .await
                        .assert_status(StatusCode::UNPROCESSABLE_ENTITY);
                }
                assert_eq!(before, snapshot(&pool, id, false).await?);
            }
            let request_key = Uuid::now_v7().to_string();
            let response = server
                .method(case.method.clone(), &path)
                .add_header("cookie", &cookie)
                .add_header("x-requested-with", "kpmpl-web")
                .add_header("idempotency-key", &request_key)
                .add_header("if-match", "1")
                .json(&body)
                .await;
            let after = snapshot(&pool, id, case.package).await?;
            if case.allowed.contains(role) {
                assert!(
                    response.status_code().is_success(),
                    "{role} {path}: {}",
                    response.text()
                );
                assert_ne!(before, after, "{role} {path}");
                if case.route.ends_with("/qc-inspections") {
                    let replay = server
                        .post(&path)
                        .add_header("cookie", &cookie)
                        .add_header("x-requested-with", "kpmpl-web")
                        .add_header("idempotency-key", &request_key)
                        .add_header("if-match", "1")
                        .json(&body)
                        .await;
                    replay.assert_status_ok();
                    assert_eq!(response.json::<Value>(), replay.json::<Value>());
                    assert_eq!(after, snapshot(&pool, id, false).await?);
                    let inspection = response.json::<Value>()["data"]["inspectionId"]
                        .as_str()
                        .expect("QC inspection ID")
                        .to_owned();
                    sqlx::query("UPDATE users SET roles_json=$1, display_name='renamed inspector' WHERE id=$2")
                        .bind(json!(["qc","qc_reviewer"]).to_string()).bind(user_id).execute(&pool).await?;
                    server
                        .post(&format!("/api/v1/qc-inspections/{inspection}/decisions"))
                        .add_header("cookie", &cookie)
                        .add_header("x-requested-with", "kpmpl-web")
                        .add_header("idempotency-key", Uuid::now_v7().to_string())
                        .add_header("if-match", "2")
                        .json(&json!({"outcome":"accepted","reason":""}))
                        .await
                        .assert_status(StatusCode::FORBIDDEN);
                    assert_eq!(after, snapshot(&pool, id, false).await?);
                    sqlx::query("UPDATE users SET roles_json=$1 WHERE id=$2")
                        .bind(json!([role]).to_string())
                        .bind(user_id)
                        .execute(&pool)
                        .await?;
                }
                if case.route.ends_with("/exit") {
                    server
                        .post(&path)
                        .add_header("cookie", &cookie)
                        .add_header("x-requested-with", "kpmpl-web")
                        .add_header("idempotency-key", Uuid::now_v7().to_string())
                        .add_header("if-match", "2")
                        .json(&body)
                        .await
                        .assert_status(StatusCode::CONFLICT);
                }
                if case.method == Method::DELETE {
                    let detail: String = sqlx::query_scalar(
                        "SELECT detail FROM timeline_events WHERE package_id=$1 AND action='file_removed'",
                    ).bind(id).fetch_one(&pool).await?;
                    assert_eq!(detail, "Replace the incorrect invoice");
                    assert_eq!(
                        response.json::<Value>()["data"]["items"][0]["state"],
                        "missing"
                    );
                    server
                        .post(&format!("/api/v1/document-packages/{id}/actions"))
                        .add_header("cookie", &cookie)
                        .add_header("x-requested-with", "kpmpl-web")
                        .add_header("idempotency-key", Uuid::now_v7().to_string())
                        .add_header("if-match", "2")
                        .json(&json!({"kind":"mark_ready"}))
                        .await
                        .assert_status(StatusCode::CONFLICT);
                }
            } else {
                assert_eq!(
                    response.status_code(),
                    StatusCode::FORBIDDEN,
                    "{role} {path}"
                );
                assert_eq!(before, after, "{role} {path}");
            }
        }
        let other_token = auth::create_session(&pool, &user_id.to_string()).await?;
        let other_cookie = format!("{}={}", auth::COOKIE_NAME, other_token);
        if *role == "gate" {
            sqlx::query("UPDATE users SET must_change_password = true WHERE id = $1")
                .bind(user_id).execute(&pool).await?;
            server.get("/api/v1/reports/receiving.csv").add_header("cookie", &cookie)
                .await.assert_status(StatusCode::FORBIDDEN);
            server.get("/api/v1/auth/me").add_header("cookie", &cookie).await.assert_status_ok();
        }
        // R3-H4: the password policy refuses a weak password and changes nothing.
        server.post("/api/v1/auth/change-password")
            .add_header("cookie", &cookie)
            .json(&json!({"currentPassword":"Initial role test password","newPassword":"changed role test password"}))
            .await
            .assert_status(StatusCode::UNPROCESSABLE_ENTITY);
        let changed_password = server.post("/api/v1/auth/change-password")
            .add_header("cookie", &cookie)
            .add_header("host", "kpmpl.test")
            .add_header("forwarded", "proto=https")
            .json(&json!({"currentPassword":"Initial role test password","newPassword":"Weigh-Bridge-Slip-2026"}))
            .await;
        changed_password.assert_status(StatusCode::NO_CONTENT);
        let (must_change, changed_at): (bool, Option<chrono::DateTime<chrono::Utc>>) =
            sqlx::query_as("SELECT must_change_password, password_changed_at FROM users WHERE id = $1")
                .bind(user_id).fetch_one(&pool).await?;
        assert!(!must_change && changed_at.is_some(), "{role} password change recorded");
        for revoked in [&cookie, &other_cookie] {
            server.get("/api/v1/auth/me").add_header("cookie", revoked)
                .await.assert_status(StatusCode::UNAUTHORIZED);
        }
        let replacement = changed_password.headers().get("set-cookie").unwrap().to_str()?.split(';').next().unwrap();
        server.get("/api/v1/auth/me").add_header("cookie", replacement).await.assert_status_ok();
        let logout = server
            .post("/api/v1/auth/logout")
            .add_header("cookie", replacement)
            .add_header("x-requested-with", "kpmpl-web")
            .await;
        logout.assert_status(StatusCode::NO_CONTENT);
        server
            .get("/api/v1/auth/me")
            .add_header("cookie", replacement)
            .await
            .assert_status(StatusCode::UNAUTHORIZED);
    }
    tokio::time::timeout(std::time::Duration::from_secs(3), scan_task).await???;
    let health = server.get("/api/v1/health").add_header("x-requested-with", "kpmpl-web").await.json::<Value>();
    assert_eq!(health["dataman"], "degraded");
    assert_eq!(health.get("lastSyncAt"), Some(&Value::Null));
    assert_eq!(health["database"], "ok");
    assert_eq!(health["documentStore"], "ok");
    assert_eq!(health["status"], "degraded");
    for (status, expected) in [("ok", "ok"), ("degraded", "degraded"), ("down", "degraded")] {
        sqlx::query("INSERT INTO dataman_cycle_health VALUES (true,$1,now())
            ON CONFLICT (singleton) DO UPDATE SET status=excluded.status").bind(status).execute(&pool).await?;
        let health = server.get("/api/v1/health").add_header("x-requested-with", "kpmpl-web").await.json::<Value>();
        assert_eq!(health["dataman"], expected);
        if status != "ok" {
            assert_eq!(health["status"], "degraded");
        } else if health["database"] == "ok"
            && health["documentStore"] == "ok"
            && health["virusScanner"] == "ok"
        {
            assert_eq!(health["status"], "ok");
        } else {
            assert_eq!(health["status"], "degraded");
        }
        assert!(health["lastSyncAt"].as_str().is_some_and(|t| chrono::DateTime::parse_from_rfc3339(t).is_ok()));
    }
    tokio::fs::remove_dir(document_root).await?;
    Ok(())
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore = "requires disposable PostgreSQL"]
async fn supplier_seed_uses_recent_raw_deliveries(pool: PgPool) -> sqlx::Result<()> {
    sqlx::query("INSERT INTO receiving_visits
        (official_gate_entry_ref, vehicle_number, supplier_display_name, material_display_name, created_by, arrived_at)
        VALUES ('QA-R64-raw','QA-R64','NOORANI TRADERS','WASTE KRAFT','erp_automation',now()),
               ('QA-R64-spare','QA-R64','SHREEJEE BEARINGS','BEARING','erp_automation',now()),
               ('QA-R64-old','QA-R64','QA-R64-old supplier','WASTE KRAFT','erp_automation',now()-interval '366 days')")
        .execute(&pool).await?;
    sqlx::query("UPDATE master_items SET approved=true, approved_by='baseline' WHERE kind='supplier'")
        .execute(&pool).await?;
    sqlx::raw_sql(include_str!("../../../migrations/20261208000002_raw_material_suppliers.sql")).execute(&pool).await?;
    let picker = super::handlers::approved_master_values(&pool, "supplier").await.unwrap();
    assert!(picker.iter().any(|v| v == "NOORANI TRADERS"));
    assert!(!picker.iter().any(|v| v == "SHREEJEE BEARINGS" || v == "QA-R64-old supplier"));
    Ok(())
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore = "requires disposable PostgreSQL"]
async fn dataman_confirmed_save_bypasses_unapproved_masters(
    pool: PgPool,
) -> Result<(), Box<dyn std::error::Error>> {
    let dataman_prefills = std::collections::HashMap::from([
        (
            R64_MATERIAL_GATE.to_string(),
            json!({
                "entry": {
                    "vehicle": "MH04HD8821",
                    "supplier": "QA-R64-approved-supplier",
                    "remark": "QA-R64 DataMan confirmed load"
                },
                "material": R64_UNAPPROVED_MATERIAL,
                "weighment": {"gross": "12000.000"}
            }),
        ),
        (
            R64_SUPPLIER_GATE.to_string(),
            json!({
                "entry": {
                    "vehicle": "MH04HD8822",
                    "supplier": R64_UNAPPROVED_SUPPLIER,
                    "remark": "QA-R64 DataMan confirmed load"
                },
                "material": "WASTE KRAFT",
                "weighment": {"gross": "13000.000"}
            }),
        ),
        (
            "QA-R64-SUPPLIER-OVERRIDE".to_string(),
            json!({
                "entry": {
                    "vehicle": "MH04HD8823",
                    "supplier": R64_UNAPPROVED_SUPPLIER,
                    "remark": "QA-R64 DataMan supplier override"
                },
                "material": "WASTE KRAFT",
                "weighment": {"gross": "13000.000"}
            }),
        ),
        (
            "DHOGate QA-R64-existing-visit".to_string(),
            json!({
                "entry": {
                    "vehicle": "MH04HD8820",
                    "supplier": "QA-R64-approved-supplier",
                    "remark": "QA-R64 existing DataMan visit"
                },
                "material": "WASTE KRAFT",
                "weighment": {"gross": "14000.000"}
            }),
        ),
    ]);
    let document_root =
        std::env::temp_dir().join(format!("kpmpl-r64-dataman-test-{}", Uuid::now_v7()));
    let docs = kpmpl_infra::docstore::DocumentStore::new(&document_root);
    docs.ensure_ready().await?;
    let state = Arc::new(AppState {
        package_allows_handwritten_grn: false,
        overview_roles: super::handlers::overview_roles(None),
        pool: pool.clone(),
        dataman_url: None,
        erp: None,
        test_gate_prefills: dataman_prefills,
        erp_automation: None,
        clamav: kpmpl_infra::clamav::ClamAvClient::new(
            "127.0.0.1:3310".to_string(),
            std::time::Duration::from_secs(3),
        ),
        docs,
        login_limiter: kpmpl_infra::ratelimit::LoginLimiter::default(),
        max_upload_bytes: 1024 * 1024,
    });
    let server = TestServer::new(
        Router::new()
            .nest(
                "/api/v1",
                crate::guards::guarded_api_routes(state.clone()),
            )
            .with_state(state)
            .layer(middleware::from_fn(crate::guards::json_errors))
            .layer(middleware::from_fn(stamp_request_path)),
    );

    sqlx::query("INSERT INTO master_items (kind,value,approved,source,approved_by)
        VALUES ('supplier','QA-R64-approved-supplier',true,'admin','QA-R64 test')")
        .execute(&pool)
        .await?;
    for (kind, value) in [
        ("material", R64_UNAPPROVED_MATERIAL),
        ("supplier", R64_UNAPPROVED_SUPPLIER),
    ] {
        sqlx::query("INSERT INTO master_items (kind,value,source) VALUES ($1,$2,'dataman')")
            .bind(kind)
            .bind(value)
            .execute(&pool)
            .await?;
        let approved: bool = sqlx::query_scalar(
            "SELECT approved FROM master_items WHERE kind=$1 AND value=$2",
        )
        .bind(kind)
        .bind(value)
        .fetch_one(&pool)
        .await?;
        assert!(!approved, "{kind} {value} must be unapproved");
    }

    let password_salt = Uuid::now_v7().to_string();
    let password_hash = auth::hash_password("QA-R64 disposable test password", &password_salt)
        .map_err(|error| error.to_string())?;
    sqlx::query("INSERT INTO users (username,password_hash,password_salt,display_name,roles_json)
        VALUES ('qa-r64-dataman-gate',$1,$2,'QA-R64 gate', $3)")
        .bind(&password_hash)
        .bind(&password_salt)
        .bind(json!(["gate"]).to_string())
        .execute(&pool)
        .await?;
    let login = server
        .post("/api/v1/auth/login")
        .add_header("host", "kpmpl.test")
        .add_header("forwarded", "proto=https")
        .add_header("x-requested-with", "kpmpl-web")
        .json(&json!({
            "username": "qa-r64-dataman-gate",
            "password": "QA-R64 disposable test password"
        }))
        .await;
    login.assert_status_ok();
    let cookie = login
        .headers()
        .get_all("set-cookie")
        .iter()
        .find_map(|header| match header.to_str() {
            Ok(value) if value.starts_with(auth::COOKIE_NAME) => {
                Some(value.split(';').next().unwrap_or_default().to_string())
            }
            _ => None,
        })
        .expect("secure session cookie");

    let cases = [
        (
            R64_MATERIAL_GATE,
            "MH04HD8821",
            "QA-R64-approved-supplier",
            R64_UNAPPROVED_MATERIAL,
        ),
        (
            R64_SUPPLIER_GATE,
            "MH04HD8822",
            R64_UNAPPROVED_SUPPLIER,
            "WASTE KRAFT",
        ),
    ];
    for (gate_ref, vehicle, supplier, material) in cases {
        let response = server
            .post("/api/v1/receiving-visits")
            .add_header("cookie", &cookie)
            .add_header("x-requested-with", "kpmpl-web")
            .add_header("idempotency-key", Uuid::now_v7().to_string())
            .json(&json!({
                "officialGateEntryRef": gate_ref,
                "vehicleNumber": vehicle,
                "supplierDisplayName": supplier,
                "materialDisplayName": material,
                "grossWeight": {"value": "12000", "unit": "kg"}
            }))
            .await;
        assert!(
            response.status_code().is_success(),
            "DataMan-confirmed save returned {}: {}",
            response.status_code(),
            response.text()
        );
        assert_ne!(
            response.json::<Value>()["error"]["code"],
            "UNKNOWN_MASTER"
        );

        let (saved_supplier, saved_material, saved_notes, created_by): (
            String,
            String,
            Option<String>,
            String,
        ) = sqlx::query_as("SELECT supplier_display_name,material_display_name,notes,created_by
                FROM receiving_visits WHERE official_gate_entry_ref=$1")
                .bind(gate_ref)
                .fetch_one(&pool)
                .await?;
        assert_eq!(saved_supplier, supplier);
        assert_eq!(saved_material, material);
        assert_eq!(saved_notes.as_deref(), Some("QA-R64 DataMan confirmed load"));
        assert_ne!(created_by, "erp_automation");
        let confirmed: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM timeline_events
             WHERE visit_id=(SELECT id FROM receiving_visits WHERE official_gate_entry_ref=$1)
             AND action='created')",
        )
        .bind(gate_ref)
        .fetch_one(&pool)
        .await?;
        assert!(confirmed, "the route must persist the new visit");
    }

    let short_reason = server.post("/api/v1/receiving-visits")
        .add_header("cookie", &cookie)
        .add_header("x-requested-with", "kpmpl-web")
        .add_header("idempotency-key", Uuid::now_v7().to_string())
        .json(&json!({
            "officialGateEntryRef": "QA-R64-SUPPLIER-OVERRIDE",
            "vehicleNumber": "MH04HD8823",
            "supplierDisplayName": "QA-R64-approved-supplier",
            "supplierOverrideReason": "short",
            "materialDisplayName": "WASTE KRAFT",
            "grossWeight": {"value": "13000", "unit": "kg"}
        }))
        .await;
    short_reason.assert_status(StatusCode::UNPROCESSABLE_ENTITY);
    assert!(short_reason.json::<Value>()["error"]["fields"]["supplierOverrideReason"].as_str().is_some());

    let long_reason = server.post("/api/v1/receiving-visits")
        .add_header("cookie", &cookie)
        .add_header("x-requested-with", "kpmpl-web")
        .add_header("idempotency-key", Uuid::now_v7().to_string())
        .json(&json!({
            "officialGateEntryRef": "QA-R64-SUPPLIER-OVERRIDE",
            "vehicleNumber": "MH04HD8823",
            "supplierDisplayName": "QA-R64-approved-supplier",
            "supplierOverrideReason": "x".repeat(301),
            "materialDisplayName": "WASTE KRAFT",
            "grossWeight": {"value": "13000", "unit": "kg"}
        }))
        .await;
    long_reason.assert_status(StatusCode::UNPROCESSABLE_ENTITY);
    assert!(long_reason.json::<Value>()["error"]["fields"]["supplierOverrideReason"].as_str().is_some());

    let supplier_override_reason = "Driver documents differ from DataMan.";
    let supplier_override = server.post("/api/v1/receiving-visits")
        .add_header("cookie", &cookie)
        .add_header("x-requested-with", "kpmpl-web")
        .add_header("idempotency-key", Uuid::now_v7().to_string())
        .json(&json!({
            "officialGateEntryRef": "QA-R64-SUPPLIER-OVERRIDE",
            "vehicleNumber": "MH04HD8823",
            "supplierDisplayName": "QA-R64-approved-supplier",
            "supplierOverrideReason": supplier_override_reason,
            "materialDisplayName": "WASTE KRAFT",
            "grossWeight": {"value": "13000", "unit": "kg"},
            "notes": "Manual supplier correction reason recorded."
        }))
        .await;
    supplier_override.assert_status(StatusCode::CREATED);
    let saved_supplier: String = sqlx::query_scalar("SELECT supplier_display_name FROM receiving_visits WHERE official_gate_entry_ref='QA-R64-SUPPLIER-OVERRIDE'")
        .fetch_one(&pool).await?;
    assert_eq!(saved_supplier, "QA-R64-approved-supplier");
    let override_event: Option<String> = sqlx::query_scalar("SELECT detail FROM timeline_events
        WHERE visit_id=(SELECT id FROM receiving_visits WHERE official_gate_entry_ref='QA-R64-SUPPLIER-OVERRIDE')
          AND action='supplier_overridden'")
        .fetch_optional(&pool).await?;
    assert!(override_event.unwrap_or_default().contains(supplier_override_reason));

    let existing_id = Uuid::now_v7();
    sqlx::query("INSERT INTO receiving_visits
        (id,official_gate_entry_ref,vehicle_number,supplier_display_name,material_display_name,created_by,exit_status)
        VALUES ($1,'DHOGate QA-R64-existing-visit','MH04HD8820','QA-R64-approved-supplier','WASTE KRAFT','erp_automation','on_premises')")
        .bind(existing_id).execute(&pool).await?;
    let duplicate = server.post("/api/v1/receiving-visits")
        .add_header("cookie", &cookie)
        .add_header("x-requested-with", "kpmpl-web")
        .add_header("idempotency-key", Uuid::now_v7().to_string())
        .json(&json!({
            "officialGateEntryRef": "DHOGate QA-R64-existing-visit",
            "vehicleNumber": "MH04HD8820",
            "supplierDisplayName": "QA-R64-approved-supplier",
            "materialDisplayName": "WASTE KRAFT",
            "grossWeight": {"value": "14000", "unit": "kg"}
        }))
        .await;
    duplicate.assert_status(StatusCode::CONFLICT);
    let duplicate_body = duplicate.json::<Value>();
    assert_eq!(duplicate_body["error"]["code"], "DUPLICATE_GATE_ENTRY");
    assert!(duplicate_body["error"]["message"].as_str().unwrap_or_default().contains("already in the register"));
    assert_eq!(duplicate_body["error"]["meta"]["existingId"], existing_id.to_string());
    let unchanged: String = sqlx::query_scalar("SELECT created_by FROM receiving_visits WHERE id=$1")
        .bind(existing_id).fetch_one(&pool).await?;
    assert_eq!(unchanged, "erp_automation");

    let manual = server
        .post("/api/v1/receiving-visits")
        .add_header("cookie", &cookie)
        .add_header("x-requested-with", "kpmpl-web")
        .add_header("idempotency-key", Uuid::now_v7().to_string())
        .json(&json!({
            "officialGateEntryRef": "QA-R64-manual-unapproved-material",
            "vehicleNumber": "QA-R64-MANUAL-TRUCK",
            "supplierDisplayName": "QA-R64-approved-supplier",
            "materialDisplayName": R64_UNAPPROVED_MATERIAL,
            "grossWeight": {"value": "12000", "unit": "kg"},
            "notes": "QA-R64 manual test entry"
        }))
        .await;
    manual.assert_status(StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(
        manual.json::<Value>()["error"]["code"],
        "UNKNOWN_MASTER"
    );
    let manual_created = sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS (SELECT 1 FROM receiving_visits WHERE official_gate_entry_ref='QA-R64-manual-unapproved-material')"
    )
    .fetch_one(&pool)
    .await?;
    assert!(!manual_created);

    tokio::fs::remove_dir(document_root).await?;
    Ok(())
}
