//! Round 11 release-gate regressions exercising the HTTP routes and PostgreSQL.
use super::r10_plate_test::{create, login_as, server_for};
use axum::http::StatusCode;
use axum_test::{TestRequest, TestServer};
use serde_json::{json, Value};
use sqlx::PgPool;
use uuid::Uuid;

type TestResult = Result<(), Box<dyn std::error::Error>>;

#[sqlx::test(migrations = "../../migrations")]
#[ignore = "requires disposable PostgreSQL"]
async fn tare_does_not_unlock_exit_or_grn_while_qc_is_pending(pool: PgPool) -> TestResult {
    let server = server(&pool);
    let cookie = login_as(&server, &pool, "tare-before-decision", "gate").await?;
    for status in ["pending", "submitted"] {
        let id = visit(&pool, status, None, 0).await?;
        sqlx::query("UPDATE receiving_visits SET gross_weight_value='16000', gross_weight_unit='kg' WHERE id=$1")
            .bind(id).execute(&pool).await?;
        let path = format!("/api/v1/receiving-visits/{id}");
        write(&server, &format!("{path}/weighments"), &cookie, "1",
            json!({"kind":"tare","value":"8000","unit":"kg"})).await.assert_status_ok();
        for (action, body) in [
            ("exit", json!({"physicalExitAt":chrono::Utc::now(),"millChecksConfirmed":true})),
            ("grn-links", json!({"officialGrnRef":"QA-PENDING","verifiedInDataManByStaff":true})),
        ] {
            let response = write(&server, &format!("{path}/{action}"), &cookie, "2", body).await;
            response.assert_status(StatusCode::CONFLICT);
            assert_eq!(response.json::<Value>()["error"]["code"], "QC_NOT_ACCEPTED");
        }
    }
    Ok(())
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore = "requires disposable PostgreSQL"]
async fn only_plate_approver_roles_can_list_pending_overrides(pool: PgPool) -> TestResult {
    let pending = visit(&pool, "pending", None, 0).await?;
    visit(&pool, "pending", None, 0).await?;
    sqlx::query("UPDATE receiving_visits SET plate_override=true, plate_override_needs_review=true,
        plate_override_requested_by='fixture' WHERE id=$1")
        .bind(pending).execute(&pool).await?;
    let server = server(&pool);
    for (role, allowed) in [("gate_doc_authority", true), ("admin", true), ("gate_doc", false), ("qc_manager", false)] {
        let cookie = login_as(&server, &pool, role, role).await?;
        let response = server.get("/api/v1/plate-override-approvals").add_header("cookie", &cookie).await;
        if allowed {
            response.assert_status_ok();
            let body = response.json::<Value>();
            assert_eq!(body["data"].as_array().unwrap().len(), 1);
            assert_eq!(body["data"][0]["id"], pending.to_string());
        } else {
            response.assert_status(StatusCode::FORBIDDEN);
        }
    }
    Ok(())
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore = "requires disposable PostgreSQL"]
async fn grn_exception_queue_counts_trucks_and_manager_cannot_resolve(pool: PgPool) -> TestResult {
    let current = visit(&pool, "pending", None, 0).await?;
    let older = visit(&pool, "pending", None, 1).await?;
    sqlx::query("INSERT INTO receiving_grn_exceptions (visit_id,grn_key,grn_ref,state,detected_at)
        VALUES ($1,'a','A','deferred',now()), ($1,'b','B','pending',now()-interval '8 days'),
        ($2,'c','C','pending',now()-interval '8 days')")
        .bind(current).bind(older).execute(&pool).await?;
    let server = server(&pool);
    let cookie = login_as(&server, &pool, "exception-manager", "qc_manager").await?;
    for (suffix, expected) in [("", current), ("?older=true", older)] {
        let response = server.get(&format!("/api/v1/grn-qc-exceptions{suffix}"))
            .add_header("cookie", &cookie).await;
        response.assert_status_ok();
        let body = response.json::<Value>();
        assert_eq!(body["data"].as_array().unwrap().len(), 1);
        assert_eq!(body["data"][0]["visitId"], expected.to_string());
    }
    let register = server.get("/api/v1/receiving-visits").add_header("cookie", &cookie).await;
    register.assert_status_ok();
    let body = register.json::<Value>();
    let rows = body["data"]["data"].as_array().unwrap();
    for (id, class) in [(current, "current"), (older, "older")] {
        assert!(rows.iter().any(|row| row["id"] == id.to_string() && row["grnQcException"] == class));
    }
    write(&server, "/api/v1/grn-qc-exceptions", &cookie, "1",
        json!({"visitId":current,"grnRef":"A","decision":"hold","reason":"Test resolution denied"}))
        .await.assert_status(StatusCode::FORBIDDEN);
    Ok(())
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore = "requires disposable PostgreSQL"]
async fn imported_visit_opens_when_dataman_has_no_gate_entry(pool: PgPool) -> TestResult {
    let reference = "QA missing gate entry";
    let id: Uuid = sqlx::query_scalar("INSERT INTO receiving_visits
        (official_gate_entry_ref,vehicle_number,supplier_display_name,material_display_name,created_by)
        VALUES ($1,'MH04HD8770','HO4231','','erp_automation') RETURNING id")
        .bind(reference).fetch_one(&pool).await?;
    let server = super::r10_plate_test::server_with_prefills(
        &pool, &std::env::temp_dir().join(format!("kpmpl-r11-{id}")),
        [(reference.to_owned(), Value::Null)].into(),
    );
    let cookie = login_as(&server, &pool, "missing-gate-qc", "qc").await?;
    let response = server.get(&format!("/api/v1/receiving-visits/{id}"))
        .add_header("cookie", &cookie).await;
    response.assert_status_ok();
    let data = &response.json::<Value>()["data"];
    assert_eq!(data["id"], id.to_string());
    assert_eq!(data["supplierDisplayName"], "HO4231");
    assert_eq!(data["dataMan"]["status"], "not_found");
    Ok(())
}

fn server(pool: &PgPool) -> TestServer {
    server_for(pool, &std::env::temp_dir().join(format!("kpmpl-r11-{}", Uuid::now_v7())))
}

async fn supplier(pool: &PgPool) -> sqlx::Result<()> {
    sqlx::query("INSERT INTO master_items(kind,value,approved,source)
        VALUES ('supplier','QA-R10 supplier',true,'admin')")
        .execute(pool).await?;
    Ok(())
}

async fn visit(pool: &PgPool, qc: &str, tare: Option<&str>, age_days: i32) -> sqlx::Result<Uuid> {
    sqlx::query_scalar("INSERT INTO receiving_visits
        (official_gate_entry_ref,vehicle_number,supplier_display_name,material_display_name,created_by,qc_status,tare_weight_value,arrived_at)
        VALUES ($1,'MH04HD8770','QA Supplier','WASTE KRAFT','fixture',$2,$3,now() - $4 * INTERVAL '1 day')
        RETURNING id")
        .bind(format!("QA-R11-{}", Uuid::now_v7())).bind(qc).bind(tare).bind(age_days)
        .fetch_one(pool).await
}

fn write(server: &TestServer, path: &str, cookie: &str, version: &str, body: Value) -> TestRequest {
    server.post(path).add_header("cookie", cookie).add_header("x-requested-with", "kpmpl-web")
        .add_header("idempotency-key", Uuid::now_v7().to_string()).add_header("if-match", version)
        .json(&body)
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore = "requires disposable PostgreSQL"]
async fn r11_1_submitted_blocks_gate_actions_and_work_counts_agree(pool: PgPool) -> TestResult {
    let server = server(&pool);
    let gate = login_as(&server, &pool, "release-gate", "gate").await?;
    let reviewer = login_as(&server, &pool, "release-reviewer", "qc_reviewer").await?;
    let id = visit(&pool, "submitted", Some("8000"), 0).await?;
    visit(&pool, "pending", None, 0).await?;
    visit(&pool, "pending", None, 10).await?;
    let inspection: Uuid = sqlx::query_scalar("INSERT INTO qc_inspections(visit_id,qc_status)
        VALUES ($1,'submitted') RETURNING id").bind(id).fetch_one(&pool).await?;
    sqlx::query("INSERT INTO qc_revisions(inspection_id,revision,state,recorded_by,measurements_json)
        VALUES ($1,1,'submitted','another operator','[]')").bind(inspection).execute(&pool).await?;
    let exit_path = format!("/api/v1/receiving-visits/{id}/exit");
    let grn_path = format!("/api/v1/receiving-visits/{id}/grn-links");
    let exit = || json!({"physicalExitAt":chrono::Utc::now(),"millChecksConfirmed":true});
    let grn = || json!({"officialGrnRef":"QA-R11-ACCEPTED","verifiedInDataManByStaff":true});
    let operator = login_as(&server, &pool, "release-document-operator", "gate_doc").await?;
    write(&server, &grn_path, &operator, "1", grn()).await.assert_status(StatusCode::FORBIDDEN);
    for (path, body) in [(&exit_path, exit()), (&grn_path, grn())] {
        let response = write(&server, path, &gate, "1", body).await;
        response.assert_status(StatusCode::CONFLICT);
        assert_eq!(response.json::<Value>()["error"]["code"], "QC_NOT_ACCEPTED");
    }
    let list = |work: &str| format!("/api/v1/receiving-visits?gateWork={work}&sinceDays=7");
    let get = |path: &str| server.get(path).add_header("cookie", &gate);
    let home = get("/api/v1/receiving-visits/counts?days=7").await.json::<Value>();
    let queue = get("/api/v1/qc/queue?status=pending").await.json::<Value>();
    let pending = get(&list("waiting_qc")).await.json::<Value>();
    let tare = get(&list("needs_tare")).await.json::<Value>();
    let awaiting_decision = get(&list("awaiting_decision")).await.json::<Value>();
    assert_eq!(pending["data"]["total"], 1);
    assert_eq!(queue["data"]["counts"]["pending"], pending["data"]["total"]);
    assert_eq!(home["data"]["needsTare"], tare["data"]["total"]);
    assert_eq!(awaiting_decision["data"]["data"][0]["id"], id.to_string());
    assert_eq!(get(&list("ready_exit")).await.json::<Value>()["data"]["total"], 0);

    write(&server, &format!("/api/v1/qc-inspections/{inspection}/decisions"), &reviewer, "1",
        json!({"outcome":"accepted","reason":""})).await.assert_status_ok();
    assert_eq!(get(&list("ready_exit")).await.json::<Value>()["data"]["total"], 1);
    write(&server, &exit_path, &gate, "2", exit()).await.assert_status_ok();
    write(&server, &grn_path, &gate, "3", grn()).await.assert_status_ok();
    Ok(())
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore = "requires disposable PostgreSQL"]
async fn r11_2_parallel_normalized_creates_leave_exactly_one_visit(pool: PgPool) -> TestResult {
    supplier(&pool).await?;
    let server = server(&pool);
    let gate = login_as(&server, &pool, "race-gate", "gate").await?;
    let (a, b) = tokio::join!(
        create(&server, &gate, "QA-R11 RACE 77", "MH04HD8771", None),
        create(&server, &gate, "qa r11-race-77", "MH04HD8772", None)
    );
    let (winner, loser) = if a.status_code() == StatusCode::CREATED { (a, b) } else { (b, a) };
    winner.assert_status(StatusCode::CREATED);
    loser.assert_status(StatusCode::CONFLICT);
    let loser = loser.json::<Value>();
    assert_eq!(loser["error"]["code"], "DUPLICATE_GATE_ENTRY");
    assert_eq!(loser["error"]["meta"]["existingId"], winner.json::<Value>()["data"]["id"]);
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM receiving_visits
        WHERE kpmpl_gate_entry_key(official_gate_entry_ref) = kpmpl_gate_entry_key('QA-R11 RACE 77')")
        .fetch_one(&pool).await?;
    assert_eq!(count, 1);
    Ok(())
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore = "requires disposable PostgreSQL"]
async fn r11_3_invalid_and_valid_plate_matrix_and_explicit_override(pool: PgPool) -> TestResult {
    supplier(&pool).await?;
    let server = server(&pool);
    let gate = login_as(&server, &pool, "validation-gate", "gate").await?;
    for value in ["abc12", "", "123", "MH04"] {
        let result = create(&server, &gate, "QA-R11-BAD-PLATE", value, None).await;
        result.assert_status(StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(result.json::<Value>()["error"]["code"], "INVALID_PLATE");
    }
    for (i, value, normalized) in [(0, "MH04HD8763", "MH04HD8763"), (1, "mh-04-hd-8763", "MH04HD8763"), (2, "22BH1234AA", "22BH1234AA")] {
        let result = create(&server, &gate, &format!("QA-R11-OK-PLATE-{i}"), value, None).await;
        result.assert_status(StatusCode::CREATED);
        let body = result.json::<Value>();
        assert_eq!(body["data"]["vehicleNumber"], normalized);
        sqlx::query("UPDATE receiving_visits SET exit_status='exited' WHERE id=$1::uuid")
            .bind(body["data"]["id"].as_str().unwrap()).execute(&pool).await?;
    }
    create(&server, &gate, "QA-R11-ODD-PLATE", "EXTERNAL32", Some("short")).await
        .assert_status(StatusCode::UNPROCESSABLE_ENTITY);
    Ok(())
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore = "requires disposable PostgreSQL"]
async fn r11_3_plate_maker_cannot_authorize_even_with_combined_role(pool: PgPool) -> TestResult {
    supplier(&pool).await?;
    let server = server(&pool);
    let maker = login_as(&server, &pool, "plate-maker", "gate_doc_authority").await?;
    let checker = login_as(&server, &pool, "plate-checker", "gate_doc_authority").await?;
    let created = create(&server, &maker, "QA-R11-MAKER-CHECKER", "ARMY32", Some("Plate from the military convoy register.")).await;
    created.assert_status(StatusCode::CREATED);
    let body = created.json::<Value>();
    assert_eq!(body["data"]["plateOverrideNeedsReview"], true);
    let id = body["data"]["id"].as_str().unwrap();
    let path = format!("/api/v1/receiving-visits/{id}/plate-override-approval");
    let reason = json!({"reason":"Checked the original convoy document."});
    let denied = write(&server, &path, &maker, "1", reason.clone()).await;
    denied.assert_status(StatusCode::FORBIDDEN);
    assert_eq!(denied.json::<Value>()["error"]["code"], "SELF_APPROVAL_NOT_ALLOWED");
    assert!(sqlx::query("UPDATE receiving_visits SET plate_override_approved_by=plate_override_requested_by WHERE id=$1::uuid")
        .bind(id).execute(&pool).await.is_err());
    write(&server, &path, &checker, "1", reason).await.assert_status_ok();
    let (requested, approved, needs_review): (String, String, bool) = sqlx::query_as("SELECT
        plate_override_requested_by,plate_override_approved_by,plate_override_needs_review
        FROM receiving_visits WHERE id=$1::uuid").bind(id).fetch_one(&pool).await?;
    assert_ne!(requested, approved);
    assert!(!needs_review);
    Ok(())
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore = "requires disposable PostgreSQL"]
async fn r11_4_void_reference_cannot_be_attached_again(pool: PgPool) -> TestResult {
    let server = server(&pool);
    let gate = login_as(&server, &pool, "grn-void-gate", "gate").await?;
    let checker = login_as(&server, &pool, "grn-void-checker", "plant_head").await?;
    let id = visit(&pool, "pending", Some("8000"), 5).await?;
    sqlx::query("INSERT INTO receiving_grn_exceptions(visit_id,grn_key,grn_ref,state,detected_at)
        VALUES ($1,kpmpl_grn_key('QA-R11-VOID'),'QA-R11-VOID','deferred',now()-interval '5 days')")
        .bind(id).execute(&pool).await?;
    let recent = server.get("/api/v1/grn-qc-exceptions").add_header("cookie", &checker).await;
    recent.assert_status_ok();
    assert_eq!(recent.json::<Value>()["data"], json!([]));
    let older = server.get("/api/v1/grn-qc-exceptions?older=true").add_header("cookie", &checker).await;
    older.assert_status_ok();
    assert_eq!(older.json::<Value>()["data"][0]["visitId"], id.to_string());
    let path = format!("/api/v1/receiving-visits/{id}/grn-links");
    let grn = |reference: &str| json!({"officialGrnRef":reference,"verifiedInDataManByStaff":true});
    let early = write(&server, &path, &gate, "1", grn("QA-R11-VOID")).await;
    early.assert_status(StatusCode::CONFLICT);
    assert_eq!(early.json::<Value>()["error"]["code"], "QC_NOT_ACCEPTED");
    write(&server, "/api/v1/grn-qc-exceptions", &checker, "1",
        json!({"visitId":id,"grnRef":"QA-R11-VOID","decision":"void","reason":"Source GRN was voided by receiving."}))
        .await.assert_status_ok();
    sqlx::query("UPDATE receiving_visits SET qc_status='accepted' WHERE id=$1").bind(id).execute(&pool).await?;
    let reuse = write(&server, &path, &gate, "1", grn("qa-r11-void")).await;
    reuse.assert_status(StatusCode::CONFLICT);
    assert_eq!(reuse.json::<Value>()["error"]["code"], "GRN_EXCEPTION_BLOCKED");
    assert!(sqlx::query("UPDATE receiving_visits SET official_grn_ref='QA-R11-VOID' WHERE id=$1")
        .bind(id).execute(&pool).await.is_err());
    write(&server, &path, &gate, "1", grn("QA-R11-FRESH")).await.assert_status_ok();
    Ok(())
}
