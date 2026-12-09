//! Round 10: R9-1 handwritten GRN: plant policy, format, uniqueness across handwritten and
//! official GRNs, date window, and the approved official-over-handwritten replacement.
use crate::r10_grn_test::{login_as, post_grn, seed_truck, server_for};
use axum::http::StatusCode;
use axum_test::TestServer;
use serde_json::{json, Value};
use sqlx::PgPool;
use uuid::Uuid;

fn ist_day(at: chrono::DateTime<chrono::Utc>) -> chrono::NaiveDate {
    (at + chrono::Duration::minutes(330)).date_naive()
}

async fn decide(server: &TestServer, cookie: &str, pool: &PgPool, id: Uuid, body: Value) -> Result<axum_test::TestResponse, sqlx::Error> {
    let version: i32 = sqlx::query_scalar("SELECT version FROM receiving_visits WHERE id=$1").bind(id).fetch_one(pool).await?;
    Ok(server.post(&format!("/api/v1/receiving-visits/{id}/grn-replacement-decisions"))
        .add_header("cookie", cookie).add_header("x-requested-with", "kpmpl-web")
        .add_header("idempotency-key", Uuid::now_v7().to_string()).add_header("if-match", version.to_string())
        .json(&body).await)
}

fn hw(reference: &str, date: chrono::NaiveDate) -> Value {
    json!({"handwrittenGrnRef": reference, "handwrittenGrnDate": date.to_string()})
}

fn official(reference: &str, reason: Option<&str>) -> Value {
    let mut body = json!({"officialGrnRef": reference, "verifiedInDataManByStaff": true});
    if let Some(reason) = reason { body["replacementReason"] = json!(reason); }
    body
}

async fn truck_arrived(pool: &PgPool, plate: &str, ago: chrono::Duration) -> Result<(Uuid, chrono::NaiveDate), sqlx::Error> {
    let at = chrono::Utc::now() - ago;
    let id = seed_truck(pool, plate, &at.to_rfc3339()).await?;
    Ok((id, ist_day(at)))
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore = "requires disposable PostgreSQL"]
async fn r10_r9_1_policy_off_refuses_handwritten_grn(pool: PgPool) -> Result<(), Box<dyn std::error::Error>> {
    let root = std::env::temp_dir().join(format!("kpmpl-r10-hw-off-{}", Uuid::now_v7()));
    let server = server_for(&pool, &root, false);
    let gate = login_as(&server, &pool, "qa-r10-hw-off-gate", "gate").await?;
    let (truck, day) = truck_arrived(&pool, "MH20QA8001", chrono::Duration::hours(1)).await?;
    let refused = post_grn(&server, &gate, &pool, truck, hw("HW-1234", day)).await?;
    refused.assert_status(StatusCode::UNPROCESSABLE_ENTITY);
    let body = refused.json::<Value>();
    assert_eq!(body["error"]["code"], "HANDWRITTEN_GRN_DISABLED", "{body}");
    assert!(body["error"]["fields"]["handwrittenGrnRef"].is_string());
    let stored: (Option<String>, String) = sqlx::query_as("SELECT handwritten_grn_ref, grn_status FROM receiving_visits WHERE id=$1")
        .bind(truck).fetch_one(&pool).await?;
    assert_eq!(stored, (None, "not_recorded".to_string()));
    // The official GRN path is unaffected by the policy.
    post_grn(&server, &gate, &pool, truck, official("QA-R10-OFF-8001", None)).await?.assert_status_ok();
    let _ = tokio::fs::remove_dir_all(root).await;
    Ok(())
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore = "requires disposable PostgreSQL"]
async fn r10_r9_1_handwritten_format_and_date_window(pool: PgPool) -> Result<(), Box<dyn std::error::Error>> {
    let root = std::env::temp_dir().join(format!("kpmpl-r10-hw-fmt-{}", Uuid::now_v7()));
    let server = server_for(&pool, &root, true);
    let gate = login_as(&server, &pool, "qa-r10-hw-fmt-gate", "gate").await?;
    let (truck, arrival) = truck_arrived(&pool, "MH20QA8101", chrono::Duration::days(2)).await?;
    let today = ist_day(chrono::Utc::now());
    for bad in ["x", "=1+1", "--", "ABC", "HW  12", " -HW12", "HW_12", "HW#12", "HW-12\u{200b}", "\u{ff28}W-12", "HW\u{2013}12",
        "123456789012345678901", "12"] {
        let refused = post_grn(&server, &gate, &pool, truck, hw(bad, arrival)).await?;
        refused.assert_status(StatusCode::UNPROCESSABLE_ENTITY);
        assert!(refused.json::<Value>()["error"]["fields"]["handwrittenGrnRef"].is_string(), "{bad:?}");
    }
    let before_arrival = arrival - chrono::Duration::days(1);
    let tomorrow = today + chrono::Duration::days(1);
    for (date, what) in [("1990-01-01".to_string(), "1990"), (before_arrival.to_string(), "before arrival"),
        (tomorrow.to_string(), "future"), ("2026-02-30".to_string(), "invalid")] {
        let refused = post_grn(&server, &gate, &pool, truck,
            json!({"handwrittenGrnRef": "HW-1234", "handwrittenGrnDate": date})).await?;
        refused.assert_status(StatusCode::UNPROCESSABLE_ENTITY);
        assert!(refused.json::<Value>()["error"]["fields"]["handwrittenGrnDate"].is_string(), "{what}");
    }
    let stored: Option<String> = sqlx::query_scalar("SELECT handwritten_grn_ref FROM receiving_visits WHERE id=$1").bind(truck).fetch_one(&pool).await?;
    assert!(stored.is_none(), "refused attempts store nothing");
    // Accepted shapes, on the arrival day, today, and in between.
    let ok = post_grn(&server, &gate, &pool, truck, hw(" HW/24/017 ", arrival)).await?;
    ok.assert_status_ok();
    assert_eq!(ok.json::<Value>()["data"]["handwrittenGrnRef"], "HW/24/017");
    let (second, _) = truck_arrived(&pool, "MH20QA8102", chrono::Duration::days(2)).await?;
    post_grn(&server, &gate, &pool, second, hw("1234", today)).await?.assert_status_ok();
    let (third, _) = truck_arrived(&pool, "MH20QA8103", chrono::Duration::days(2)).await?;
    post_grn(&server, &gate, &pool, third, hw("HW-1234 B.2", today - chrono::Duration::days(1))).await?.assert_status_ok();
    let _ = tokio::fs::remove_dir_all(root).await;
    Ok(())
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore = "requires disposable PostgreSQL"]
async fn r10_r9_1_unique_across_handwritten_and_official(pool: PgPool) -> Result<(), Box<dyn std::error::Error>> {
    let root = std::env::temp_dir().join(format!("kpmpl-r10-hw-uniq-{}", Uuid::now_v7()));
    let server = server_for(&pool, &root, true);
    let gate = login_as(&server, &pool, "qa-r10-hw-uniq-gate", "gate").await?;
    let hour = chrono::Duration::hours(1);
    let (a, day) = truck_arrived(&pool, "MH20QA8201", hour).await?;
    let (b, _) = truck_arrived(&pool, "MH20QA8202", hour).await?;
    let (c, _) = truck_arrived(&pool, "MH20QA8203", hour).await?;
    let (d, _) = truck_arrived(&pool, "MH20QA8204", hour).await?;
    post_grn(&server, &gate, &pool, a, hw("HW-5001", day)).await?.assert_status_ok();
    // Same handwritten ref on a second truck (any disguise).
    for disguise in ["HW-5001", "hw 5OO1", "HW/5001", "HW5001"] {
        let clash = post_grn(&server, &gate, &pool, b, hw(disguise, day)).await?;
        clash.assert_status(StatusCode::CONFLICT);
        let body = clash.json::<Value>();
        assert_eq!(body["error"]["code"], "GRN_ALREADY_USED", "{disguise:?}");
        assert_eq!(body["error"]["meta"]["otherVisitId"], json!(a));
        assert_eq!(body["error"]["meta"]["otherGrnKind"], "handwritten");
        assert!(body["error"]["fields"]["handwrittenGrnRef"].is_string());
    }
    // Another truck's official GRN may not equal a handwritten GRN...
    let clash = post_grn(&server, &gate, &pool, b, official("HW-5OO1", None)).await?;
    clash.assert_status(StatusCode::CONFLICT);
    assert_eq!(clash.json::<Value>()["error"]["meta"]["otherGrnKind"], "handwritten");
    // ...and a handwritten GRN may not equal another truck's official GRN.
    post_grn(&server, &gate, &pool, c, official("QA-R10-OFF-9", None)).await?.assert_status_ok();
    let clash = post_grn(&server, &gate, &pool, d, hw("QA R10 OFF 9", day)).await?;
    clash.assert_status(StatusCode::CONFLICT);
    assert_eq!(clash.json::<Value>()["error"]["meta"]["otherGrnKind"], "official");
    assert_eq!(clash.json::<Value>()["error"]["meta"]["otherVisitId"], json!(c));
    // The truck's own official GRN may equal its own handwritten GRN (same paper): it passes the
    // uniqueness check and waits for approval like any other replacement.
    post_grn(&server, &gate, &pool, a, official("HW-5001", Some("Official GRN made in DataMan for this slip"))).await?
        .assert_status(StatusCode::ACCEPTED);
    // The database refuses a cross-kind clash even outside the API.
    let direct = sqlx::query("UPDATE receiving_visits SET handwritten_grn_ref='HW 5001', handwritten_grn_date=current_date WHERE id=$1")
        .bind(d).execute(&pool).await;
    assert!(direct.is_err(), "grn_key_claims refuses another truck's key");
    let direct = sqlx::query("UPDATE receiving_visits SET official_grn_ref='hw5001', grn_status='reference_recorded' WHERE id=$1")
        .bind(d).execute(&pool).await;
    assert!(direct.is_err(), "official vs handwritten is refused by the database too");
    // Same truck: official equal to its own handwritten is one claim.
    sqlx::query("UPDATE receiving_visits SET official_grn_ref='HW5001', grn_status='reference_recorded' WHERE id=$1")
        .bind(a).execute(&pool).await?;
    let claims: i64 = sqlx::query_scalar("SELECT count(*) FROM grn_key_claims WHERE visit_id=$1").bind(a).fetch_one(&pool).await?;
    assert_eq!(claims, 1);

    // Race: 6 trucks record equivalent handwritten refs at once; exactly one wins.
    let variants = ["HW-RACE-61", "HWRACE61", "hw race 61", "HW/RACE/61", "HW.RACE.61", "Hw-Race-61"];
    let mut trucks = Vec::new();
    for n in 0..variants.len() {
        trucks.push(truck_arrived(&pool, &format!("MH20QA83{n:02}"), hour).await?.0);
    }
    let mut attempts = Vec::new();
    for (&id, grn) in trucks.iter().zip(variants) {
        attempts.push(post_grn(&server, &gate, &pool, id, hw(grn, day)));
    }
    let mut wins = 0;
    for response in join_all(attempts).await {
        let response = response?;
        match response.status_code() {
            StatusCode::OK => wins += 1,
            StatusCode::CONFLICT => assert_eq!(response.json::<Value>()["error"]["code"], "GRN_ALREADY_USED"),
            other => panic!("unexpected {other}: {}", response.text()),
        }
    }
    assert_eq!(wins, 1);
    let _ = tokio::fs::remove_dir_all(root).await;
    Ok(())
}

async fn join_all<F: std::future::Future>(futures: Vec<F>) -> Vec<F::Output> {
    let mut pinned: Vec<std::pin::Pin<Box<F>>> = futures.into_iter().map(Box::pin).collect();
    let mut out: Vec<Option<F::Output>> = pinned.iter().map(|_| None).collect();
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
async fn r10_r9_1_official_over_handwritten_needs_reason_and_approval(pool: PgPool) -> Result<(), Box<dyn std::error::Error>> {
    let root = std::env::temp_dir().join(format!("kpmpl-r10-hw-appr-{}", Uuid::now_v7()));
    let server = server_for(&pool, &root, true);
    let gate = login_as(&server, &pool, "qa-r10-appr-gate", "gate").await?;
    let da1 = login_as(&server, &pool, "qa-r10-appr-da1", "gate_doc_authority").await?;
    let da2 = login_as(&server, &pool, "qa-r10-appr-da2", "gate_doc_authority").await?;
    let ho = login_as(&server, &pool, "qa-r10-appr-ho", "ho").await?;
    let hour = chrono::Duration::hours(2);
    let (truck, day) = truck_arrived(&pool, "MH20QA8401", hour).await?;
    post_grn(&server, &gate, &pool, truck, hw("HW-7001", day)).await?.assert_status_ok();

    // No reason, or a reason outside 10-300 characters: 422, nothing changes.
    for reason in [None, Some("short"), Some("          "), Some(&*"x".repeat(301))] {
        let refused = post_grn(&server, &da1, &pool, truck, official("QA-R10-OFF-7001", reason)).await?;
        refused.assert_status(StatusCode::UNPROCESSABLE_ENTITY);
        assert!(refused.json::<Value>()["error"]["fields"]["replacementReason"].is_string(), "{reason:?}");
    }
    // With a reason: pending, not applied.
    let reason = "Official GRN made in DataMan after the slip";
    let pending = post_grn(&server, &da1, &pool, truck, official("QA-R10-OFF-7001", Some(reason))).await?;
    pending.assert_status(StatusCode::ACCEPTED);
    let data = pending.json::<Value>()["data"].clone();
    assert_eq!(data["grnStatus"], "handwritten_recorded");
    assert!(data["officialGrnRef"].is_null());
    assert_eq!(data["pendingGrnReplacement"]["officialGrnRef"], "QA-R10-OFF-7001");
    assert_eq!(data["pendingGrnReplacement"]["reason"], reason);
    assert_eq!(data["pendingGrnReplacement"]["requestedBy"], "qa-r10-appr-da1");
    let audited: i64 = sqlx::query_scalar("SELECT count(*) FROM audit_events WHERE action='receiving.grn_replacement_requested' AND resource_id=$1")
        .bind(truck.to_string()).fetch_one(&pool).await?;
    assert_eq!(audited, 1);
    let queue = server.get("/api/v1/grn-replacement-approvals").add_header("cookie", &da2).await;
    queue.assert_status_ok();
    assert!(queue.json::<Value>()["data"].as_array().unwrap().iter().any(|visit| visit["id"] == truck.to_string()));
    let missing_reason = decide(&server, &da2, &pool, truck, json!({"decision": "approve"})).await?;
    missing_reason.assert_status(StatusCode::UNPROCESSABLE_ENTITY);
    assert!(missing_reason.json::<Value>()["error"]["fields"]["note"].as_str().is_some());
    for note in ["short".to_string(), "x".repeat(301)] {
        let invalid_reason = decide(&server, &da2, &pool, truck, json!({"decision": "approve", "note": note})).await?;
        invalid_reason.assert_status(StatusCode::UNPROCESSABLE_ENTITY);
    }
    // A second request while one is waiting is refused.
    post_grn(&server, &gate, &pool, truck, official("QA-R10-OFF-7002", Some(reason))).await?.assert_status(StatusCode::CONFLICT);
    // The requester cannot approve their own request.
    let selfie = decide(&server, &da1, &pool, truck, json!({"decision": "approve", "note": "Reviewing my own request."})).await?;
    selfie.assert_status(StatusCode::FORBIDDEN);
    assert_eq!(selfie.json::<Value>()["error"]["code"], "SELF_APPROVAL_NOT_ALLOWED");
    // Every role without the approval grant gets 403 (Gate included).
    for role in ["gate", "gate_doc", "qc", "qc_reviewer", "accountant", "head_accountant", "admin"] {
        let cookie = if role == "gate" { gate.clone() } else { login_as(&server, &pool, &format!("qa-r10-appr-{role}"), role).await? };
        decide(&server, &cookie, &pool, truck, json!({"decision": "approve"})).await?.assert_status(StatusCode::FORBIDDEN);
        decide(&server, &cookie, &pool, truck, json!({"decision": "reject"})).await?.assert_status(StatusCode::FORBIDDEN);
    }
    let still: (String, Option<String>, Option<String>) = sqlx::query_as(
        "SELECT grn_status, official_grn_ref, grn_replacement_ref FROM receiving_visits WHERE id=$1").bind(truck).fetch_one(&pool).await?;
    assert_eq!(still, ("handwritten_recorded".into(), None, Some("QA-R10-OFF-7001".into())));
    // Exit with a pending replacement behaves as before: the handwritten GRN lets the truck out.
    sqlx::query("UPDATE receiving_visits SET tare_weight_value='8000' WHERE id=$1").bind(truck).execute(&pool).await?;
    let version: i32 = sqlx::query_scalar("SELECT version FROM receiving_visits WHERE id=$1").bind(truck).fetch_one(&pool).await?;
    server.post(&format!("/api/v1/receiving-visits/{truck}/exit"))
        .add_header("cookie", &gate).add_header("x-requested-with", "kpmpl-web")
        .add_header("idempotency-key", Uuid::now_v7().to_string()).add_header("if-match", version.to_string())
        .json(&json!({"physicalExitAt": chrono::Utc::now(), "millChecksConfirmed": true})).await.assert_status_ok();
    // Another Document Authority approves: applied, logged.
    let approved = decide(&server, &da2, &pool, truck, json!({"decision": "approve", "note": "Checked against DataMan."})).await?;
    approved.assert_status_ok();
    let data = approved.json::<Value>()["data"].clone();
    assert_eq!(data["grnStatus"], "reference_recorded");
    assert_eq!(data["officialGrnRef"], "QA-R10-OFF-7001");
    assert_eq!(data["handwrittenGrnRef"], "HW-7001");
    assert!(data.get("pendingGrnReplacement").is_none());
    let timeline: i64 = sqlx::query_scalar("SELECT count(*) FROM timeline_events WHERE visit_id=$1 AND action='grn_recorded'
        AND detail ILIKE '%replaces handwritten GRN HW-7001%approved by qa-r10-appr-da2%'").bind(truck).fetch_one(&pool).await?;
    assert_eq!(timeline, 1, "timeline logs the approved replacement");
    let audited: i64 = sqlx::query_scalar("SELECT count(*) FROM audit_events WHERE action='receiving.grn_replacement_approved' AND resource_id=$1")
        .bind(truck.to_string()).fetch_one(&pool).await?;
    assert_eq!(audited, 1);
    // Nothing left to decide.
    decide(&server, &da1, &pool, truck, json!({"decision": "approve", "note": "Already decided."})).await?.assert_status(StatusCode::CONFLICT);

    // Reject: allowed, audited, the handwritten GRN stays.
    let (second, day2) = truck_arrived(&pool, "MH20QA8402", hour).await?;
    post_grn(&server, &gate, &pool, second, hw("HW-7002", day2)).await?.assert_status_ok();
    post_grn(&server, &gate, &pool, second, official("QA-R10-OFF-7002", Some(reason))).await?.assert_status(StatusCode::ACCEPTED);
    decide(&server, &da1, &pool, second, json!({"decision": "maybe"})).await?.assert_status(StatusCode::UNPROCESSABLE_ENTITY);
    let rejected = decide(&server, &da1, &pool, second, json!({"decision": "reject", "note": "Wrong challan"})).await?;
    rejected.assert_status_ok();
    let data = rejected.json::<Value>()["data"].clone();
    assert_eq!(data["grnStatus"], "handwritten_recorded");
    assert!(data["officialGrnRef"].is_null() && data.get("pendingGrnReplacement").is_none());
    let audited: i64 = sqlx::query_scalar("SELECT count(*) FROM audit_events WHERE action='receiving.grn_replacement_rejected' AND resource_id=$1")
        .bind(second.to_string()).fetch_one(&pool).await?;
    assert_eq!(audited, 1);

    // Head Office holds the same approval grant and may approve a Gate request.
    post_grn(&server, &gate, &pool, second, official("QA-R10-OFF-7003", Some(reason))).await?.assert_status(StatusCode::ACCEPTED);
    decide(&server, &ho, &pool, second, json!({"decision": "approve", "note": "Checked against the source."})).await?.assert_status_ok();

    // Approval re-runs the uniqueness check: the GRN was taken by another truck meanwhile.
    let (third, day3) = truck_arrived(&pool, "MH20QA8403", hour).await?;
    let (other, _) = truck_arrived(&pool, "MH20QA8404", hour).await?;
    post_grn(&server, &gate, &pool, third, hw("HW-7004", day3)).await?.assert_status_ok();
    post_grn(&server, &gate, &pool, third, official("QA-R10-OFF-7004", Some(reason))).await?.assert_status(StatusCode::ACCEPTED);
    post_grn(&server, &gate, &pool, other, official("QA R10 OFF 7OO4", None)).await?.assert_status_ok();
    let late = decide(&server, &da2, &pool, third, json!({"decision": "approve", "note": "Checked against the source."})).await?;
    late.assert_status(StatusCode::CONFLICT);
    assert_eq!(late.json::<Value>()["error"]["code"], "GRN_ALREADY_USED");
    let still: Option<String> = sqlx::query_scalar("SELECT official_grn_ref FROM receiving_visits WHERE id=$1").bind(third).fetch_one(&pool).await?;
    assert!(still.is_none());
    let _ = tokio::fs::remove_dir_all(root).await;
    Ok(())
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore = "requires disposable PostgreSQL"]
async fn r10_r9_1_packaging_with_pending_replacement_is_unchanged(pool: PgPool) -> Result<(), Box<dyn std::error::Error>> {
    let root = std::env::temp_dir().join(format!("kpmpl-r10-hw-pkg-{}", Uuid::now_v7()));
    let on = server_for(&pool, &root, true);
    let off = server_for(&pool, &root, false);
    let da = login_as(&on, &pool, "qa-r10-pkg-da", "gate_doc_authority").await?;
    let gate = login_as(&on, &pool, "qa-r10-pkg-gate", "gate").await?;
    for (n, server) in [(1, &on), (2, &off)] {
        let id = Uuid::now_v7();
        sqlx::query("INSERT INTO receiving_visits(id, official_gate_entry_ref, vehicle_number, supplier_display_name, material_display_name,
            created_by, qc_status, exit_status, grn_status, handwritten_grn_ref, handwritten_grn_date, arrived_at)
            VALUES ($1,$2,$3,'QA-R10-supplier','WASTE KRAFT','fixture','accepted','exited','handwritten_recorded',$4,current_date, now() - interval '3 hours')")
            .bind(id).bind(format!("QA-R10-PKG-{id}")).bind(format!("MH20QA85{n:02}")).bind(format!("HW-85{n:02}")).execute(&pool).await?;
        post_grn(&on, &gate, &pool, id, official(&format!("QA-R10-PKG-OFF-{n}"), Some("Official GRN made in DataMan after the slip"))).await?
            .assert_status(StatusCode::ACCEPTED);
        let package = server.post("/api/v1/document-packages").add_header("cookie", &da)
            .add_header("x-requested-with", "kpmpl-web").add_header("idempotency-key", Uuid::now_v7().to_string())
            .json(&json!({"visitIds": [id], "invoiceRef": format!("QA-R10-INV-{n}")})).await;
        if n == 1 {
            // Policy on: a handwritten GRN is enough for a package, pending replacement or not.
            package.assert_status(StatusCode::CREATED);
        } else {
            // Policy off: the official GRN is still required; a pending one does not count.
            package.assert_status(StatusCode::CONFLICT);
        }
    }
    let _ = tokio::fs::remove_dir_all(root).await;
    Ok(())
}
