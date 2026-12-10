//! Round 10 R10-1: Indian vehicle number format, with a supervisor override for odd plates.
use super::{auth, stamp_request_path, AppState};
use axum::{http::StatusCode, middleware, Router};
use axum_test::{TestResponse, TestServer};
use serde_json::{json, Value};
use sqlx::PgPool;
use std::sync::Arc;
use uuid::Uuid;

pub(super) fn server_for(pool: &PgPool, root: &std::path::Path) -> TestServer {
    server_with_prefills(pool, root, Default::default())
}

pub(super) fn server_with_prefills(pool: &PgPool, root: &std::path::Path, test_gate_prefills: std::collections::HashMap<String, Value>) -> TestServer {
    let state = Arc::new(AppState {
        package_allows_handwritten_grn: false,
        overview_roles: super::handlers::overview_roles(None),
        pool: pool.clone(),
        dataman_url: None,
        erp: None,
        test_gate_prefills,
        erp_automation: None,
        clamav: kpmpl_infra::clamav::ClamAvClient::new("127.0.0.1:3310".to_string(), std::time::Duration::from_secs(3)),
        docs: kpmpl_infra::docstore::DocumentStore::new(root),
        login_limiter: kpmpl_infra::ratelimit::LoginLimiter::default(),
        max_upload_bytes: 1024 * 1024,
    });
    TestServer::new(
        Router::new()
            .nest("/api/v1", crate::guards::guarded_api_routes(state.clone()))
            .with_state(state)
            .layer(middleware::from_fn(crate::guards::json_errors))
            .layer(middleware::from_fn(stamp_request_path)),
    )
}

pub(super) async fn login_as(server: &TestServer, pool: &PgPool, username: &str, role: &str) -> Result<String, Box<dyn std::error::Error>> {
    let password = "QA-R10 disposable test password";
    let salt = Uuid::now_v7().to_string();
    let hash = auth::hash_password(password, &salt).map_err(|error| error.to_string())?;
    sqlx::query("INSERT INTO users (username,password_hash,password_salt,display_name,roles_json) VALUES ($1,$2,$3,$1,$4)")
        .bind(username).bind(&hash).bind(&salt).bind(json!([role]).to_string()).execute(pool).await?;
    let login = server.post("/api/v1/auth/login")
        .add_header("host", "kpmpl.test").add_header("forwarded", "proto=https")
        .add_header("x-requested-with", "kpmpl-web")
        .json(&json!({"username": username, "password": password})).await;
    login.assert_status_ok();
    let cookie = login.headers().get_all("set-cookie").iter().find_map(|h| match h.to_str() {
        Ok(v) if v.starts_with(auth::COOKIE_NAME) => Some(v.split(';').next().unwrap_or_default().to_string()),
        _ => None,
    });
    Ok(cookie.ok_or("secure session cookie")?)
}

pub(super) async fn create(server: &TestServer, cookie: &str, gate_ref: &str, plate: &str, reason: Option<&str>) -> TestResponse {
    let mut body = json!({
        "officialGateEntryRef": gate_ref, "vehicleNumber": plate,
        "supplierDisplayName": "QA-R10 supplier", "materialDisplayName": "WASTE KRAFT",
        "grossWeight": {"value": "21000", "unit": "kg"}, "notes": "QA-R10 manual test truck"
    });
    if let Some(reason) = reason { body["plateFormatOverrideReason"] = json!(reason); }
    server.post("/api/v1/receiving-visits")
        .add_header("cookie", cookie).add_header("x-requested-with", "kpmpl-web")
        .add_header("idempotency-key", Uuid::now_v7().to_string()).json(&body).await
}

async fn correct(server: &TestServer, pool: &PgPool, cookie: &str, id: Uuid, plate: &str, reason: Option<&str>) -> TestResponse {
    let version: i32 = sqlx::query_scalar("SELECT version FROM receiving_visits WHERE id=$1").bind(id).fetch_one(pool).await.unwrap_or(1);
    let mut body = json!({
        "vehicleNumber": plate, "supplierDisplayName": "QA-R10 supplier", "materialDisplayName": "WASTE KRAFT",
        "grossWeight": {"value": "21000", "unit": "kg"}, "reason": "QA-R10 correction of the gate details"
    });
    if let Some(reason) = reason { body["plateFormatOverrideReason"] = json!(reason); }
    server.patch(&format!("/api/v1/receiving-visits/{id}"))
        .add_header("cookie", cookie).add_header("x-requested-with", "kpmpl-web")
        .add_header("idempotency-key", Uuid::now_v7().to_string()).add_header("if-match", version.to_string())
        .json(&body).await
}

fn assert_format_refusal(response: &TestResponse, can_override: bool, what: &str) {
    response.assert_status(StatusCode::UNPROCESSABLE_ENTITY);
    let body = response.json::<Value>();
    assert_eq!(body["error"]["code"], "INVALID_PLATE", "{what}: {body}");
    let field = body["error"]["fields"]["vehicleNumber"].as_str().unwrap_or_default();
    assert!(field.contains("MH20AB1234") && field.contains("22BH1234AB"), "{what}: example in the field message: {body}");
    assert_eq!(body["error"]["meta"]["canOverride"], can_override, "{what}");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore = "requires disposable PostgreSQL"]
async fn r10_1_new_entry_plate_format(pool: PgPool) -> Result<(), Box<dyn std::error::Error>> {
    let root = std::env::temp_dir().join(format!("kpmpl-r10-plate-{}", Uuid::now_v7()));
    let server = server_for(&pool, &root);
    sqlx::query("INSERT INTO master_items (kind,value,approved,source,approved_by) VALUES ('supplier','QA-R10 supplier',true,'admin','QA-R10 test')")
        .execute(&pool).await?;
    let gate = login_as(&server, &pool, "qa-r10-plate-gate", "gate").await?;
    let supervisor = login_as(&server, &pool, "qa-r10-plate-sup", "gate_doc_authority").await?;

    // The tester's examples (and the MH2OQA3657X variant with the extra X) are refused.
    for (n, plate) in ["abc12", "123", "MH04", "ABC", "1234", "MH2OQA3657X", "MH 20 QA 36571", "MH20QA36571", "XX20AB1234", "MH20ABCD1234", "22BH1234"].iter().enumerate() {
        let gate_ref = format!("QA-R10-BAD-{n}");
        assert_format_refusal(&create(&server, &gate, &gate_ref, plate, None).await, true, plate);
        assert_format_refusal(&create(&server, &supervisor, &gate_ref, plate, None).await, true, plate);
        let saved: i64 = sqlx::query_scalar("SELECT count(*) FROM receiving_visits WHERE official_gate_entry_ref=$1").bind(&gate_ref).fetch_one(&pool).await?;
        assert_eq!(saved, 0, "{plate:?} must not be saved");
    }

    // Standard and BH-series plates are accepted; the display value is kept as typed.
    for (n, plate) in ["MH20AB1234", "mh-04-hd-8763", "22BH1234AA", "mh 20 ab 1235", "MH-20-A-1236", "MH2OQA3657", "KA05MNP0009", "TG09AB1234", "22BH1234AB", "22 BH 1235 A"].iter().enumerate() {
        let ok = create(&server, &gate, &format!("QA-R10-OK-{n}"), plate, None).await;
        ok.assert_status(StatusCode::CREATED);
        assert_eq!(ok.json::<Value>()["data"]["vehicleNumber"], kpmpl_domain::plate_key(plate));
    }
    // S7-1 is unchanged: the O-for-0 variant of an open plate is still a duplicate (409).
    create(&server, &gate, "QA-R10-DUP", "MH2OAB1234", None).await.assert_status(StatusCode::CONFLICT);

    // Override: other roles 403, short reason 422, a 10-300 character reason saves and is audited.
    let army = "QA-R10 ARMY 01";
    let gate_try = create(&server, &gate, "QA-R10-ODD-G", "ARMY 02", Some("Army convoy truck, plate as issued")).await;
    gate_try.assert_status(StatusCode::CREATED);
    assert_eq!(gate_try.json::<Value>()["data"]["plateOverrideNeedsReview"], true);
    let short = create(&server, &supervisor, "QA-R10-ODD-S", army, Some("too short")).await;
    short.assert_status(StatusCode::UNPROCESSABLE_ENTITY);
    assert!(short.json::<Value>()["error"]["fields"]["plateFormatOverrideReason"].is_string());
    let long = "x".repeat(301);
    create(&server, &supervisor, "QA-R10-ODD-S", army, Some(&long)).await.assert_status(StatusCode::UNPROCESSABLE_ENTITY);
    let allowed = create(&server, &supervisor, "QA-R10-ODD-S", army, Some("Army convoy truck, plate as issued")).await;
    allowed.assert_status(StatusCode::CREATED);
    assert_eq!(allowed.json::<Value>()["data"]["vehicleNumber"], kpmpl_domain::plate_key(army));
    let id = allowed.json::<Value>()["data"]["id"].as_str().unwrap_or_default().to_string();
    let audited: i64 = sqlx::query_scalar("SELECT count(*) FROM audit_events WHERE action='receiving.plate_format_override'
        AND resource_id=$1 AND new_state LIKE '%Army convoy truck, plate as issued%' AND user_id IS NOT NULL")
        .bind(&id).fetch_one(&pool).await?;
    assert_eq!(audited, 1);
    let timeline: i64 = sqlx::query_scalar("SELECT count(*) FROM timeline_events WHERE visit_id=$1::uuid AND action='plate_format_override'")
        .bind(&id).fetch_one(&pool).await?;
    assert_eq!(timeline, 1);
    // A valid plate with a reason sent anyway is not an override (nothing logged).
    create(&server, &supervisor, "QA-R10-OK-R", "MH20AB4321", Some("Reason not needed here")).await.assert_status(StatusCode::CREATED);
    let extra: i64 = sqlx::query_scalar("SELECT count(*) FROM audit_events WHERE action='receiving.plate_format_override'").fetch_one(&pool).await?;
    assert_eq!(extra, 2);
    let _ = tokio::fs::remove_dir_all(root).await;
    Ok(())
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore = "requires disposable PostgreSQL"]
async fn r10_1_stored_plates_untouched_and_correction_checked(pool: PgPool) -> Result<(), Box<dyn std::error::Error>> {
    let root = std::env::temp_dir().join(format!("kpmpl-r10-plate-old-{}", Uuid::now_v7()));
    let server = server_for(&pool, &root);
    let gate = login_as(&server, &pool, "qa-r10-old-gate", "gate").await?;
    let supervisor = login_as(&server, &pool, "qa-r10-old-sup", "gate_doc_authority").await?;
    let admin = login_as(&server, &pool, "qa-r10-old-admin", "admin").await?;
    let seed = |plate: &'static str| {
        let pool = pool.clone();
        async move {
            let id = Uuid::now_v7();
            sqlx::query("INSERT INTO receiving_visits (id,official_gate_entry_ref,vehicle_number,supplier_display_name,
                material_display_name,gross_weight_value,created_by) VALUES ($1,$2,$3,'QA-R10 supplier','WASTE KRAFT','21000','fixture')")
                .bind(id).bind(format!("QA-R10-OLD-{id}")).bind(plate).execute(&pool).await?;
            Ok::<Uuid, sqlx::Error>(id)
        }
    };

    // An odd plate stored before Round 10 is readable, correctable (plate unchanged) and can exit.
    let old = seed("QA OLD TRUCK 7").await?;
    server.get(&format!("/api/v1/receiving-visits/{old}")).add_header("cookie", &gate).await.assert_status_ok();
    let kept = correct(&server, &pool, &gate, old, "QA OLD TRUCK 7", None).await;
    kept.assert_status_ok();
    assert_eq!(kept.json::<Value>()["data"]["vehicleNumber"], "QA OLD TRUCK 7");
    sqlx::query("UPDATE receiving_visits SET qc_status='accepted', tare_weight_value='8000', grn_status='reference_recorded',
        official_grn_ref='QA-R10-GRN-OLD', arrived_at='2026-12-05T08:00:00Z' WHERE id=$1").bind(old).execute(&pool).await?;
    let version: i32 = sqlx::query_scalar("SELECT version FROM receiving_visits WHERE id=$1").bind(old).fetch_one(&pool).await?;
    let exit = server.post(&format!("/api/v1/receiving-visits/{old}/exit"))
        .add_header("cookie", &gate).add_header("x-requested-with", "kpmpl-web")
        .add_header("idempotency-key", Uuid::now_v7().to_string()).add_header("if-match", version.to_string())
        .json(&json!({"physicalExitAt":"2026-12-05T09:00:00Z","millChecksConfirmed":true})).await;
    assert!(exit.status_code().is_success(), "exit of an old odd plate: {}", exit.text());
    let stored: String = sqlx::query_scalar("SELECT vehicle_number FROM receiving_visits WHERE id=$1").bind(old).fetch_one(&pool).await?;
    assert_eq!(stored, "QA OLD TRUCK 7", "stored plates are never rewritten");

    // A changed plate is checked on correction.
    let visit = seed("MH20AB5555").await?;
    for plate in ["ABC", "1234", "MH2OQA3657X", "MH 20 QA 36571"] {
        assert_format_refusal(&correct(&server, &pool, &gate, visit, plate, None).await, false, plate);
        assert_format_refusal(&correct(&server, &pool, &admin, visit, plate, None).await, true, plate);
    }
    correct(&server, &pool, &gate, visit, "QA ODD 9", Some("Temporary registration on the truck")).await
        .assert_status(StatusCode::FORBIDDEN);
    correct(&server, &pool, &supervisor, visit, "QA ODD 9", Some("short")).await
        .assert_status(StatusCode::UNPROCESSABLE_ENTITY);
    let unchanged: String = sqlx::query_scalar("SELECT vehicle_number FROM receiving_visits WHERE id=$1").bind(visit).fetch_one(&pool).await?;
    assert_eq!(unchanged, "MH20AB5555");
    correct(&server, &pool, &supervisor, visit, "QA ODD 9", Some("Temporary registration on the truck")).await.assert_status_ok();
    let audited: i64 = sqlx::query_scalar("SELECT count(*) FROM audit_events WHERE action='receiving.plate_format_override'
        AND resource_id=$1 AND previous_state LIKE '%MH20AB5555%' AND new_state LIKE '%Temporary registration%'")
        .bind(visit.to_string()).fetch_one(&pool).await?;
    assert_eq!(audited, 1);
    let timeline: i64 = sqlx::query_scalar("SELECT count(*) FROM timeline_events WHERE visit_id=$1 AND action='plate_format_override'")
        .bind(visit).fetch_one(&pool).await?;
    assert_eq!(timeline, 1);
    // Back to a valid plate needs no reason; the S7-1 O/0 form is accepted.
    correct(&server, &pool, &gate, visit, "MH2O AB 5556", None).await.assert_status_ok();
    let _ = tokio::fs::remove_dir_all(root).await;
    Ok(())
}
