//! Round 10: R8-1 (GRN compared on letters and digits only, O read as 0, non-ASCII refused).
use super::{auth, stamp_request_path, AppState};
use axum::{http::StatusCode, middleware, Router};
use axum_test::TestServer;
use serde_json::{json, Value};
use sqlx::PgPool;
use std::sync::Arc;
use uuid::Uuid;

pub(crate) fn server_for(pool: &PgPool, root: &std::path::Path, allow_handwritten: bool) -> TestServer {
    let state = Arc::new(AppState {
        package_allows_handwritten_grn: allow_handwritten,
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

pub(crate) async fn login_as(server: &TestServer, pool: &PgPool, username: &str, role: &str) -> Result<String, Box<dyn std::error::Error>> {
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

/// A QC-accepted truck that arrived at `arrived` (RFC 3339).
pub(crate) async fn seed_truck(pool: &PgPool, plate: &str, arrived: &str) -> Result<Uuid, sqlx::Error> {
    let id = Uuid::now_v7();
    sqlx::query("INSERT INTO receiving_visits (id,official_gate_entry_ref,vehicle_number,supplier_display_name,
        material_display_name,created_by,qc_status,arrived_at) VALUES ($1,$2,$3,'Supplier','Material','fixture','accepted',$4::timestamptz)")
        .bind(id).bind(format!("QA-R10-{id}")).bind(plate).bind(arrived).execute(pool).await?;
    Ok(id)
}

pub(crate) async fn post_grn(server: &TestServer, cookie: &str, pool: &PgPool, id: Uuid, body: Value) -> Result<axum_test::TestResponse, sqlx::Error> {
    let version: i32 = sqlx::query_scalar("SELECT version FROM receiving_visits WHERE id=$1").bind(id).fetch_one(pool).await?;
    Ok(server.post(&format!("/api/v1/receiving-visits/{id}/grn-links"))
        .add_header("cookie", cookie).add_header("x-requested-with", "kpmpl-web")
        .add_header("idempotency-key", Uuid::now_v7().to_string()).add_header("if-match", version.to_string())
        .json(&body).await)
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore = "requires disposable PostgreSQL"]
async fn r10_sql_grn_key_matches_rust_table(pool: PgPool) -> sqlx::Result<()> {
    for (raw, expected) in kpmpl_domain::normalise::GRN_KEY_TABLE {
        let sql: Option<String> = sqlx::query_scalar("SELECT kpmpl_grn_key($1)").bind(raw).fetch_one(&pool).await?;
        assert_eq!(sql.as_deref(), *expected, "SQL key of {raw:?}");
        assert_eq!(kpmpl_domain::grn_key(raw), sql, "Rust and SQL keys of {raw:?}");
    }
    let null: Option<String> = sqlx::query_scalar("SELECT kpmpl_grn_key(NULL)").fetch_one(&pool).await?;
    assert!(null.is_none());
    Ok(())
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore = "requires disposable PostgreSQL"]
async fn r10_r8_1_every_disguise_of_a_used_grn_is_refused(pool: PgPool) -> Result<(), Box<dyn std::error::Error>> {
    let root = std::env::temp_dir().join(format!("kpmpl-r10-grn-{}", Uuid::now_v7()));
    let server = server_for(&pool, &root, false);
    let cookie = login_as(&server, &pool, "qa-r10-grn-gate", "gate").await?;
    let truck_a = seed_truck(&pool, "MH20QA7001", "2026-12-07T05:00:00Z").await?;
    let truck_b = seed_truck(&pool, "MH20QA7002", "2026-12-08T05:00:00Z").await?;
    let link = |id: Uuid, grn: &str| post_grn(&server, &cookie, &pool, id, json!({"officialGrnRef": grn, "verifiedInDataManByStaff": true}));
    link(truck_a, "QA-R10-G-DDD7").await?.assert_status_ok();
    let disguises = [
        ("QAR10GDDD7", StatusCode::CONFLICT),
        ("QA R10 G DDD7", StatusCode::CONFLICT),
        ("QA/R10/G/DDD7", StatusCode::CONFLICT),
        ("QA_R10_G_DDD7", StatusCode::CONFLICT),
        ("QA.R10.G.DDD7", StatusCode::CONFLICT),
        ("QA-R1O-G-DDD7", StatusCode::CONFLICT),
        ("qa-r1o-g-ddd7 ", StatusCode::CONFLICT),
        ("QA-R10-G-\u{200b}DDD7", StatusCode::UNPROCESSABLE_ENTITY),
        ("\u{ff31}A-R10-G-DDD7", StatusCode::UNPROCESSABLE_ENTITY),
        ("QA\u{2013}R10\u{2013}G\u{2013}DDD7", StatusCode::UNPROCESSABLE_ENTITY),
    ];
    for (grn, status) in disguises {
        let refused = link(truck_b, grn).await?;
        refused.assert_status(status);
        let body = refused.json::<Value>();
        if status == StatusCode::CONFLICT {
            assert_eq!(body["error"]["code"], "GRN_ALREADY_USED", "{grn:?}");
            assert_eq!(body["error"]["meta"]["otherVisitId"], json!(truck_a), "{grn:?}");
        } else {
            assert_eq!(body["error"]["code"], "VALIDATION_FAILED", "{grn:?}");
            assert!(body["error"]["fields"]["officialGrnRef"].as_str().unwrap_or_default().contains("plain letters"), "{body}");
        }
    }
    for empty in ["---", "./_ /"] {
        let refused = link(truck_b, empty).await?;
        refused.assert_status(StatusCode::UNPROCESSABLE_ENTITY);
        assert!(refused.json::<Value>()["error"]["fields"]["officialGrnRef"].is_string(), "{empty:?}");
    }
    let b: (Option<String>, String) = sqlx::query_as("SELECT official_grn_ref, grn_status FROM receiving_visits WHERE id=$1")
        .bind(truck_b).fetch_one(&pool).await?;
    assert_eq!(b, (None, "not_recorded".to_string()), "refused links change nothing");
    // I and S are not read as 1 and 5: a genuinely different GRN is still accepted.
    link(truck_b, "QA-RI0-G-DDD7").await?.assert_status_ok();
    // The database refuses a disguised duplicate even outside the API.
    let direct = sqlx::query("UPDATE receiving_visits SET official_grn_ref='qa r1o g ddd7' WHERE id=$1").bind(truck_b).execute(&pool).await;
    assert!(direct.is_err(), "unique index on the letters-and-digits key + FY");
    let _ = tokio::fs::remove_dir_all(root).await;
    Ok(())
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore = "requires disposable PostgreSQL"]
async fn r10_r8_1_parallel_equivalent_grns_one_wins(pool: PgPool) -> Result<(), Box<dyn std::error::Error>> {
    let root = std::env::temp_dir().join(format!("kpmpl-r10-race-{}", Uuid::now_v7()));
    let server = server_for(&pool, &root, false);
    let cookie = login_as(&server, &pool, "qa-r10-race-gate", "gate").await?;
    let variants = ["QA-R10-RACE-7", "QAR10RACE7", "qa r10 race 7", "QA/R10/RACE/7", "QA_R10_RACE_7", "QA.R10.RACE.7", "QA-R1O-RACE-7", "qa-r1o-race-7"];
    let mut trucks = Vec::new();
    for n in 0..variants.len() {
        trucks.push(seed_truck(&pool, &format!("MH20QA71{n:02}"), "2026-12-08T05:00:00Z").await?);
    }
    let attempts = trucks.iter().zip(variants).map(|(&id, grn)| {
        post_grn(&server, &cookie, &pool, id, json!({"officialGrnRef": grn, "verifiedInDataManByStaff": true}))
    });
    let results = futures_join_all(attempts).await;
    let mut wins = 0;
    for result in results {
        let response = result?;
        match response.status_code() {
            StatusCode::OK => wins += 1,
            StatusCode::CONFLICT => assert_eq!(response.json::<Value>()["error"]["code"], "GRN_ALREADY_USED"),
            other => panic!("unexpected {other}: {}", response.text()),
        }
    }
    assert_eq!(wins, 1, "exactly one truck gets the GRN");
    let linked: i64 = sqlx::query_scalar("SELECT count(*) FROM receiving_visits WHERE official_grn_key='QAR10RACE7'").fetch_one(&pool).await?;
    assert_eq!(linked, 1);
    let _ = tokio::fs::remove_dir_all(root).await;
    Ok(())
}

/// Runs the futures concurrently on the test runtime (each on its own task).
async fn futures_join_all<F, T>(futures: impl Iterator<Item = F>) -> Vec<T>
where
    F: std::future::Future<Output = T>,
{
    // TestServer is not Send-friendly across tasks, so poll them together on this task.
    let mut pinned: Vec<std::pin::Pin<Box<F>>> = futures.map(Box::pin).collect();
    let mut out: Vec<Option<T>> = pinned.iter().map(|_| None).collect();
    std::future::poll_fn(|cx| {
        let mut pending = false;
        for (slot, future) in out.iter_mut().zip(pinned.iter_mut()) {
            if slot.is_none() {
                match future.as_mut().poll(cx) {
                    std::task::Poll::Ready(value) => *slot = Some(value),
                    std::task::Poll::Pending => pending = true,
                }
            }
        }
        if pending { std::task::Poll::Pending } else { std::task::Poll::Ready(()) }
    }).await;
    out.into_iter().flatten().collect()
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore = "requires disposable PostgreSQL"]
async fn r10_r8_1_migration_rekeys_and_flags_existing_duplicates(pool: PgPool) -> Result<(), Box<dyn std::error::Error>> {
    // Recreate the pre-Round-10 situation: GRNs that differ only in punctuation or O/0 were
    // accepted on different trucks. Drop the index, store them, then run the migration again.
    // The Round 10 R9-1 claims triggers (later migration) depend on official_grn_key and would
    // refuse the duplicates; they are not part of the pre-Round-10 state, so drop them here.
    sqlx::raw_sql("DROP TRIGGER IF EXISTS trg_receiving_visits_grn_claims_update ON receiving_visits;
        DROP TRIGGER IF EXISTS trg_receiving_visits_grn_claims_insert ON receiving_visits;").execute(&pool).await?;
    sqlx::query("DROP INDEX uq_receiving_visits_grn_key_fy").execute(&pool).await?;
    let mut ids = Vec::new();
    for (n, (grn, created, arrived)) in [
        ("QA-R10-M-1", "2026-12-01T05:00:00Z", "2026-12-01T05:00:00Z"),
        ("QAR10M1", "2026-12-02T05:00:00Z", "2026-12-02T05:00:00Z"),
        ("qa r1o m 1", "2026-12-03T05:00:00Z", "2026-12-03T05:00:00Z"),
        ("QA-R10-M-1", "2027-04-02T05:00:00Z", "2027-04-02T05:00:00Z"), // next FY: no clash
        ("QA-R10-M-2", "2026-12-04T05:00:00Z", "2026-12-04T05:00:00Z"),
    ].into_iter().enumerate() {
        let id = Uuid::now_v7();
        sqlx::query("INSERT INTO receiving_visits (id,official_gate_entry_ref,vehicle_number,supplier_display_name,
            material_display_name,created_by,qc_status,grn_status,official_grn_ref,created_at,arrived_at)
            VALUES ($1,$2,$3,'Supplier','Material','fixture','accepted','reference_recorded',$4,$5::timestamptz,$6::timestamptz)")
            .bind(id).bind(format!("QA-R10-MIG-{n}")).bind(format!("MH20QA72{n:02}")).bind(grn).bind(created).bind(arrived)
            .execute(&pool).await?;
        ids.push(id);
    }
    // Run the Round 10 migration over that data, as it runs on the live database.
    sqlx::raw_sql(include_str!("../../../migrations/20261209000001_r10_grn_key_alnum.sql")).execute(&pool).await?;
    let rows: Vec<(Uuid, Option<String>, Option<Uuid>)> = sqlx::query_as(
        "SELECT id, official_grn_key, grn_duplicate_of FROM receiving_visits WHERE official_gate_entry_ref LIKE 'QA-R10-MIG-%' ORDER BY official_gate_entry_ref")
        .fetch_all(&pool).await?;
    assert_eq!(rows[0], (ids[0], Some("QAR10M1".into()), None), "oldest keeps the GRN");
    assert_eq!(rows[1], (ids[1], Some("QAR10M1".into()), Some(ids[0])));
    assert_eq!(rows[2], (ids[2], Some("QAR10M1".into()), Some(ids[0])));
    assert_eq!(rows[3], (ids[3], Some("QAR10M1".into()), None), "other financial year");
    assert_eq!(rows[4], (ids[4], Some("QAR10M2".into()), None));
    let flags: Vec<(Uuid, Option<Uuid>, String)> = sqlx::query_as(
        "SELECT visit_id, kept_visit_id, match_key FROM data_review_flags WHERE rule='grn_duplicate_fy_r10' ORDER BY visit_id")
        .fetch_all(&pool).await?;
    assert_eq!(flags, vec![(ids[1], Some(ids[0]), "QAR10M1|2026".into()), (ids[2], Some(ids[0]), "QAR10M1|2026".into())]);
    let kept: i64 = sqlx::query_scalar("SELECT count(*) FROM receiving_visits WHERE official_gate_entry_ref LIKE 'QA-R10-MIG-%'").fetch_one(&pool).await?;
    assert_eq!(kept, 5, "nothing is deleted");
    // The recreated index refuses a new clash.
    let clash = sqlx::query("UPDATE receiving_visits SET official_grn_ref='QA R10 M 2' WHERE id=$1").bind(ids[3]).execute(&pool).await;
    assert!(clash.is_ok(), "QA-R10-M-2 in the next FY is free");
    let clash = sqlx::query("UPDATE receiving_visits SET official_grn_ref='QA R1O M 2', arrived_at=$2::timestamptz WHERE id=$1")
        .bind(ids[3]).bind("2026-12-05T05:00:00Z").execute(&pool).await;
    assert!(clash.is_err(), "same FY clash refused by uq_receiving_visits_grn_key_fy");
    Ok(())
}
