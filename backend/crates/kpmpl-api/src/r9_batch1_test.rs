//! Round 9 Batch 1: R8-1 (GRN unique per financial year) and S7-1 (plate normalisation).
use super::{auth, stamp_request_path, AppState};
use axum::{http::StatusCode, middleware, Router};
use axum_test::TestServer;
use serde_json::{json, Value};
use sqlx::PgPool;
use std::sync::Arc;
use uuid::Uuid;

fn server_for(pool: &PgPool, root: &std::path::Path) -> TestServer {
    let state = Arc::new(AppState {
        package_allows_handwritten_grn: false,
        overview_roles: super::handlers::overview_roles(None),
        pool: pool.clone(),
        dataman_url: None,
        erp: None,
        test_gate_prefills: std::collections::HashMap::new(),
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

async fn login_as(server: &TestServer, pool: &PgPool, username: &str, role: &str) -> Result<String, Box<dyn std::error::Error>> {
    let password = "QA-R9 disposable test password";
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

#[test]
fn sql_mirrors_are_documented() {
    // The SQL functions must stay in step with kpmpl_domain::normalise; the DB test below
    // compares them value by value.
    let sql = include_str!("../../../migrations/20261208000005_r9_plate_key.sql");
    assert!(sql.contains("kpmpl_plate_key") && sql.contains("translate(district, 'OI', '01')"));
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore = "requires disposable PostgreSQL"]
async fn sql_keys_match_rust_normalisers(pool: PgPool) -> sqlx::Result<()> {
    for raw in ["MH20QA9101", "mh20qa9101", "MH20 QA 9101", "MH20-QA-9101", "MH2OQA9101", " MH20QA9101 ",
        "MH.20.QA.9101", "MHI2AB1234", "MH12ABOOOI", "OD02AB1234", "MH12QO1234", "DL 3C AB I234", "MH12 9101",
        "ka-05-mnp-OO9", "22 BH 1234 AA", "2I-BH-I234-A", "QA-R64-MATERIAL-TRUCK", "TEMP 0I", "MH12AB12345",
        "MH12ABCD1234", "MH20", "12345", "", " - . / ", "MH–20–QA–9101"] {
        let sql: String = sqlx::query_scalar("SELECT kpmpl_plate_key($1)").bind(raw).fetch_one(&pool).await?;
        assert_eq!(sql, kpmpl_domain::plate_key(raw), "plate {raw:?}");
    }
    for raw in ["QA-GRN-1", "qa-grn-1", " QA-GRN-1 ", "\tGRN  12 \r\n 34", "", "   "] {
        let sql: Option<String> = sqlx::query_scalar("SELECT kpmpl_grn_key($1)").bind(raw).fetch_one(&pool).await?;
        assert_eq!(sql, kpmpl_domain::grn_key(raw), "grn {raw:?}");
    }
    for at in ["2026-03-31T18:29:59Z", "2026-03-31T18:30:00Z", "2026-12-08T09:00:00Z", "2027-01-15T00:00:00Z"] {
        let ts = chrono::DateTime::parse_from_rfc3339(at).map_err(|e| sqlx::Error::Protocol(e.to_string()))?.with_timezone(&chrono::Utc);
        let sql: i32 = sqlx::query_scalar("SELECT kpmpl_financial_year($1)").bind(ts).fetch_one(&pool).await?;
        assert_eq!(sql, kpmpl_domain::financial_year(ts), "fy {at}");
    }
    Ok(())
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore = "requires disposable PostgreSQL"]
async fn r8_1_official_grn_unique_per_financial_year(pool: PgPool) -> Result<(), Box<dyn std::error::Error>> {
    let root = std::env::temp_dir().join(format!("kpmpl-r9-grn-{}", Uuid::now_v7()));
    let server = server_for(&pool, &root);
    let cookie = login_as(&server, &pool, "qa-r9-grn-gate", "gate").await?;
    let seed = |plate: &'static str, arrived: &'static str| {
        let pool = pool.clone();
        async move {
            let id = Uuid::now_v7();
            sqlx::query("INSERT INTO receiving_visits (id,official_gate_entry_ref,vehicle_number,supplier_display_name,
                material_display_name,created_by,qc_status,arrived_at) VALUES ($1,$2,$3,'Supplier','Material','fixture','accepted',$4::timestamptz)")
                .bind(id).bind(format!("QA-R9-{id}")).bind(plate).bind(arrived).execute(&pool).await?;
            Ok::<Uuid, sqlx::Error>(id)
        }
    };
    let link = |id: Uuid, grn: &'static str| {
        let (server, cookie) = (&server, cookie.clone());
        async move {
            server.post(&format!("/api/v1/receiving-visits/{id}/grn-links"))
                .add_header("cookie", &cookie).add_header("x-requested-with", "kpmpl-web")
                .add_header("idempotency-key", Uuid::now_v7().to_string()).add_header("if-match", "1")
                .json(&json!({"officialGrnRef": grn, "verifiedInDataManByStaff": true})).await
        }
    };
    let truck_a = seed("MH20QA1001", "2026-12-07T05:00:00Z").await?;
    let truck_b = seed("MH20QA1002", "2026-12-08T05:00:00Z").await?;
    let next_fy = seed("MH20QA1003", "2027-04-02T05:00:00Z").await?;
    link(truck_a, "QA-GRN-1").await.assert_status_ok();
    for variant in ["QA-GRN-1", "qa-grn-1", " QA-GRN-1 ", "QA-GRN-1\t"] {
        let clash = link(truck_b, variant).await;
        clash.assert_status(StatusCode::CONFLICT);
        let body = clash.json::<Value>();
        assert_eq!(body["error"]["code"], "GRN_ALREADY_USED", "{variant:?}");
        assert!(body["error"]["message"].as_str().unwrap_or_default().contains("MH20QA1001"), "{body}");
        assert_eq!(body["error"]["meta"]["otherVisitId"], json!(truck_a));
        assert_eq!(body["error"]["meta"]["financialYear"], "2026-27");
    }
    let b_grn: Option<String> = sqlx::query_scalar("SELECT official_grn_ref FROM receiving_visits WHERE id=$1").bind(truck_b).fetch_one(&pool).await?;
    assert!(b_grn.is_none(), "a refused link changes nothing");
    // A new financial year starts a new GRN series.
    link(next_fy, "QA-GRN-1").await.assert_status_ok();
    link(truck_b, "QA-GRN-2").await.assert_status_ok();
    // The database refuses a duplicate even outside the API.
    let direct = sqlx::query("UPDATE receiving_visits SET official_grn_ref='qa-grn-2 ' WHERE id=$1").bind(truck_a).execute(&pool).await;
    assert!(direct.is_err(), "unique index on normalised GRN + FY");
    let _ = tokio::fs::remove_dir_all(root).await;
    Ok(())
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore = "requires disposable PostgreSQL"]
async fn s7_1_one_open_visit_per_normalised_plate(pool: PgPool) -> Result<(), Box<dyn std::error::Error>> {
    let root = std::env::temp_dir().join(format!("kpmpl-r9-plate-{}", Uuid::now_v7()));
    let server = server_for(&pool, &root);
    sqlx::query("INSERT INTO master_items (kind,value,approved,source,approved_by) VALUES ('supplier','QA-R9 supplier',true,'admin','QA-R9 test')")
        .execute(&pool).await?;
    let gate = login_as(&server, &pool, "qa-r9-gate", "gate").await?;
    let supervisor = login_as(&server, &pool, "qa-r9-supervisor", "gate_doc_authority").await?;
    let create = |cookie: &str, gate_ref: String, plate: &str, reason: Option<&str>| {
        let mut body = json!({
            "officialGateEntryRef": gate_ref, "vehicleNumber": plate,
            "supplierDisplayName": "QA-R9 supplier", "materialDisplayName": "WASTE KRAFT",
            "grossWeight": {"value": "21000", "unit": "kg"}, "notes": "QA-R9 manual test truck"
        });
        if let Some(reason) = reason { body["duplicateOverrideReason"] = json!(reason); }
        server.post("/api/v1/receiving-visits")
            .add_header("cookie", cookie).add_header("x-requested-with", "kpmpl-web")
            .add_header("idempotency-key", Uuid::now_v7().to_string()).json(&body)
    };
    let first = create(&gate, "QA-R9-OPEN-1".into(), "MH20QA9101", None).await;
    first.assert_status(StatusCode::CREATED);
    let first_id = first.json::<Value>()["data"]["id"].as_str().unwrap_or_default().to_string();
    let variants = ["mh20qa9101", "MH20 QA 9101", "MH20-QA-9101", "MH2OQA9101", " MH20QA9101 "];
    for (n, plate) in variants.iter().enumerate() {
        let clash = create(&gate, format!("QA-R9-DUP-{n}"), plate, None).await;
        clash.assert_status(StatusCode::CONFLICT);
        let body = clash.json::<Value>();
        assert_eq!(body["error"]["code"], "VEHICLE_ALREADY_INSIDE", "{plate:?}");
        assert_eq!(body["error"]["meta"]["existingId"], json!(first_id));
        assert_eq!(body["error"]["meta"]["canOverride"], false);
    }
    // A non-supervisor reason is not an override.
    create(&gate, "QA-R9-DUP-G".into(), "MH2OQA9101", Some("Second trailer of the same truck")).await
        .assert_status(StatusCode::CONFLICT);
    let sup = create(&supervisor, "QA-R9-DUP-S".into(), "MH20-QA-9101", None).await;
    sup.assert_status(StatusCode::CONFLICT);
    assert_eq!(sup.json::<Value>()["error"]["meta"]["canOverride"], true);
    create(&supervisor, "QA-R9-DUP-S".into(), "MH20-QA-9101", Some("too short")).await
        .assert_status(StatusCode::UNPROCESSABLE_ENTITY);
    let allowed = create(&supervisor, "QA-R9-DUP-S".into(), "MH20-QA-9101", Some("Second trip, first entry exit not yet keyed")).await;
    allowed.assert_status(StatusCode::CREATED);
    let second_id = allowed.json::<Value>()["data"]["id"].as_str().unwrap_or_default().to_string();
    assert_eq!(allowed.json::<Value>()["data"]["vehicleNumber"], "MH20QA9101", "new plates use the normalised format");
    let audited: i64 = sqlx::query_scalar("SELECT count(*) FROM audit_events WHERE action='receiving.open_plate_override'
        AND resource_id=$1 AND new_state LIKE '%Second trip, first entry exit not yet keyed%'")
        .bind(&second_id).fetch_one(&pool).await?;
    assert_eq!(audited, 1);
    let timeline: i64 = sqlx::query_scalar("SELECT count(*) FROM timeline_events WHERE visit_id=$1::uuid AND action='open_plate_override'")
        .bind(&second_id).fetch_one(&pool).await?;
    assert_eq!(timeline, 1);
    let key: String = sqlx::query_scalar("SELECT vehicle_number_key FROM receiving_visits WHERE id=$1::uuid").bind(&second_id).fetch_one(&pool).await?;
    assert_eq!(key, "MH20QA9101");
    // Search matches every variant on the normalised key (register and QC queue).
    for plate in variants.iter().chain(["qa-9101", "MH20 QA"].iter()) {
        let found = server.get("/api/v1/receiving-visits").add_query_param("search", plate).add_header("cookie", &gate).await;
        found.assert_status_ok();
        assert!(found.text().contains(&first_id), "register search {plate:?}");
        let queue = server.get("/api/v1/qc/queue").add_query_param("search", plate).add_header("cookie", &gate).await;
        queue.assert_status_ok();
        assert!(queue.text().contains(&first_id), "QC queue search {plate:?}");
    }
    // Once the truck has left, the plate is free again.
    sqlx::query("UPDATE receiving_visits SET exit_status='exited' WHERE vehicle_number_key='MH20QA9101'").execute(&pool).await?;
    create(&gate, "QA-R9-OPEN-2".into(), "mh 20 qa 9101", None).await.assert_status(StatusCode::CREATED);
    let _ = tokio::fs::remove_dir_all(root).await;
    Ok(())
}
