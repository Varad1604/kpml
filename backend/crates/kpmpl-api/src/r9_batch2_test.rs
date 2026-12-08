//! Round 9 Batch 2 integration tests. They build the production router
//! (`build_app`) so the real body limits and middleware are exercised.
use super::{auth, AppState};
use axum::http::StatusCode;
use axum_test::TestServer;
use serde_json::{json, Value};
use sqlx::PgPool;
use std::sync::Arc;
use uuid::Uuid;

const MIB: usize = 1024 * 1024;

/// A clamd stand-in: answers `stream: OK` to every INSTREAM.
async fn fake_scanner() -> std::io::Result<std::net::SocketAddr> {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let addr = listener.local_addr()?;
    tokio::spawn(async move {
        while let Ok((mut socket, _)) = listener.accept().await {
            tokio::spawn(async move {
                let mut command = [0u8; 10];
                socket.read_exact(&mut command).await?;
                loop {
                    let mut len = [0u8; 4];
                    socket.read_exact(&mut len).await?;
                    let len = u32::from_be_bytes(len) as usize;
                    if len == 0 { break; }
                    let mut chunk = vec![0u8; len];
                    socket.read_exact(&mut chunk).await?;
                }
                socket.write_all(b"stream: OK\0").await?;
                Ok::<_, std::io::Error>(())
            });
        }
    });
    Ok(addr)
}

pub(crate) async fn server_for(pool: &PgPool, root: &std::path::Path) -> Result<TestServer, Box<dyn std::error::Error>> {
    tokio::fs::create_dir_all(root).await?;
    let scanner = fake_scanner().await?;
    let state = Arc::new(AppState {
        package_allows_handwritten_grn: false,
        overview_roles: super::handlers::overview_roles(None),
        pool: pool.clone(),
        dataman_url: None,
        erp: None,
        test_gate_prefills: std::collections::HashMap::new(),
        erp_automation: None,
        clamav: kpmpl_infra::clamav::ClamAvClient::new(scanner.to_string(), std::time::Duration::from_secs(10)),
        docs: kpmpl_infra::docstore::DocumentStore::new(root),
        login_limiter: kpmpl_infra::ratelimit::LoginLimiter::default(),
        max_upload_bytes: 10 * MIB,
    });
    Ok(TestServer::new(crate::build_app(state, 10 * MIB)))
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

/// A structurally valid one-page PDF of exactly `size` bytes (padding lives in a stream).
pub(crate) fn pdf_of_size(size: usize) -> Vec<u8> {
    let build = |pad: usize| {
        let mut out: Vec<u8> = b"%PDF-1.7\n%\xe2\xe3\xcf\xd3\n".to_vec();
        let mut offsets = Vec::new();
        let objects: Vec<Vec<u8>> = vec![
            b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
            b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_vec(),
            b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] /Contents 4 0 R >>".to_vec(),
            {
                let mut s = format!("<< /Length {pad} >>\nstream\n").into_bytes();
                s.extend(std::iter::repeat_n(b' ', pad));
                s.extend_from_slice(b"\nendstream");
                s
            },
        ];
        for (i, body) in objects.iter().enumerate() {
            offsets.push(out.len());
            out.extend_from_slice(format!("{} 0 obj\n", i + 1).as_bytes());
            out.extend_from_slice(body);
            out.extend_from_slice(b"\nendobj\n");
        }
        let xref = out.len();
        out.extend_from_slice(format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1).as_bytes());
        for o in offsets {
            out.extend_from_slice(format!("{o:010} 00000 n \n").as_bytes());
        }
        out.extend_from_slice(format!("trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n", objects.len() + 1).as_bytes());
        out
    };
    let base = build(0).len();
    let mut pad = size.saturating_sub(base);
    // The /Length digits change the size slightly; converge.
    loop {
        let pdf = build(pad);
        if pdf.len() == size || pad == 0 { return pdf; }
        if pdf.len() > size { pad -= pdf.len() - size; } else { pad += size - pdf.len(); }
    }
}

pub(crate) fn multipart(category: &str, file: &[u8]) -> Vec<u8> {
    let mut body = format!(
        "--fixture\r\nContent-Disposition: form-data; name=\"category\"\r\n\r\n{category}\r\n--fixture\r\nContent-Disposition: form-data; name=\"file\"; filename=\"scan.pdf\"\r\nContent-Type: application/pdf\r\n\r\n"
    ).into_bytes();
    body.extend_from_slice(file);
    body.extend_from_slice(b"\r\n--fixture--\r\n");
    body
}

async fn seed_package(pool: &PgPool) -> sqlx::Result<Uuid> {
    sqlx::query_scalar("INSERT INTO document_packages (package_ref,supplier_display_name,created_by) VALUES ($1,'Supplier','fixture') RETURNING id")
        .bind(Uuid::now_v7().to_string()).fetch_one(pool).await
}

async fn upload(server: &TestServer, cookie: &str, package: Uuid, file: &[u8]) -> axum_test::TestResponse {
    server.post(&format!("/api/v1/document-packages/{package}/files"))
        .add_header("cookie", cookie).add_header("x-requested-with", "kpmpl-web")
        .add_header("idempotency-key", Uuid::now_v7().to_string()).add_header("if-match", "1")
        .content_type("multipart/form-data; boundary=fixture")
        .bytes(multipart("supplier_invoice", file).into())
        .await
}

#[test]
fn pdf_fixture_has_exact_size() {
    for size in [2 * MIB, 99 * MIB / 10, 101 * MIB / 10] {
        let pdf = pdf_of_size(size);
        assert_eq!(pdf.len(), size);
        assert!(pdf.starts_with(b"%PDF-1.7"));
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore = "requires disposable PostgreSQL"]
async fn r9_1_upload_limit_is_10_mb(pool: PgPool) -> Result<(), Box<dyn std::error::Error>> {
    let root = std::env::temp_dir().join(format!("kpmpl-r9-1-{}", Uuid::now_v7()));
    let server = server_for(&pool, &root).await?;
    let cookie = login_as(&server, &pool, "qa-r9-1-docs", "gate_doc_authority").await?;
    for size in [2 * MIB, 99 * MIB / 10] {
        let package = seed_package(&pool).await?;
        let res = upload(&server, &cookie, package, &pdf_of_size(size)).await;
        assert!(res.status_code().is_success(), "{size} bytes: {} {}", res.status_code(), res.text());
        let stored: i32 = sqlx::query_scalar("SELECT size_bytes FROM document_files WHERE package_id=$1").bind(package).fetch_one(&pool).await?;
        assert_eq!(stored as usize, size);
    }
    let package = seed_package(&pool).await?;
    let res = upload(&server, &cookie, package, &pdf_of_size(101 * MIB / 10)).await;
    res.assert_status(StatusCode::PAYLOAD_TOO_LARGE);
    let body = res.json::<Value>();
    assert_eq!(body["error"]["code"], "PAYLOAD_TOO_LARGE");
    assert_eq!(body["error"]["message"], "File is larger than 10 MB.");
    assert_eq!(body["error"]["fields"]["file"], "File is larger than 10 MB.");
    // Over the transport cap (file + 1 MiB) the outer layer answers with the same JSON message.
    let res = upload(&server, &cookie, package, &vec![b'x'; 12 * MIB]).await;
    res.assert_status(StatusCode::PAYLOAD_TOO_LARGE);
    assert_eq!(res.json::<Value>()["error"]["message"], "File is larger than 10 MB.");
    let _ = tokio::fs::remove_dir_all(root).await;
    Ok(())
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore = "requires disposable PostgreSQL"]
async fn s7_3_file_download_follows_package_rule(pool: PgPool) -> Result<(), Box<dyn std::error::Error>> {
    let root = std::env::temp_dir().join(format!("kpmpl-s7-3-{}", Uuid::now_v7()));
    let server = server_for(&pool, &root).await?;
    let authority = login_as(&server, &pool, "qa-s7-3-docs", "gate_doc_authority").await?;
    let package = seed_package(&pool).await?;
    upload(&server, &authority, package, &pdf_of_size(4096)).await.assert_status_ok();
    let file_id: Uuid = sqlx::query_scalar("SELECT id FROM document_files WHERE package_id=$1").bind(package).fetch_one(&pool).await?;
    for (role, allowed) in [("gate", false), ("qc", false), ("qc_reviewer", false), ("plant_head", false),
        ("gate_doc", true), ("gate_doc_authority", true), ("ho", true), ("accountant", true), ("head_accountant", true), ("admin", true)] {
        let cookie = login_as(&server, &pool, &format!("qa-s7-3-{role}"), role).await?;
        let pkg = server.get(&format!("/api/v1/document-packages/{package}")).add_header("cookie", &cookie).await;
        let file = server.get(&format!("/api/v1/document-files/{file_id}/content")).add_header("cookie", &cookie).await;
        assert_eq!(pkg.status_code(), file.status_code(), "{role}: package and file must share one rule");
        let expected = if allowed { StatusCode::OK } else { StatusCode::FORBIDDEN };
        assert_eq!(file.status_code(), expected, "{role} file");
    }
    let _ = tokio::fs::remove_dir_all(root).await;
    Ok(())
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore = "requires disposable PostgreSQL"]
async fn r8_2_manual_dataman_refs_are_validated(pool: PgPool) -> Result<(), Box<dyn std::error::Error>> {
    let root = std::env::temp_dir().join(format!("kpmpl-r8-2-{}", Uuid::now_v7()));
    let server = server_for(&pool, &root).await?;
    let ho = login_as(&server, &pool, "qa-r8-2-ho", "ho").await?;
    let package: Uuid = sqlx::query_scalar("INSERT INTO document_packages (package_ref,supplier_display_name,created_by,status) VALUES ($1,'Supplier','fixture','under_ho_review') RETURNING id")
        .bind(Uuid::now_v7().to_string()).fetch_one(&pool).await?;
    let record = |reference: &str| {
        server.post(&format!("/api/v1/head-office/cases/{package}/erp-milestones"))
            .add_header("cookie", &ho).add_header("x-requested-with", "kpmpl-web")
            .add_header("idempotency-key", Uuid::now_v7().to_string()).add_header("if-match", "1")
            .json(&json!({"type": "purchase_voucher", "action": "confirm", "dataManRef": reference, "verifiedInDataManByStaff": true}))
    };
    for bad in ["x", "y", "1", "80 x A", "@SUM(1)", "+cmd", "-2+3", "=2+2", "DH0Gate 2026 9999", "\tPV/2026/1234", "DHOGa1e 2026 12"] {
        let res = record(bad).await;
        res.assert_status(StatusCode::UNPROCESSABLE_ENTITY);
        let body = res.json::<Value>();
        assert!(body["error"]["fields"]["dataManRef"].is_string(), "{bad:?}: {body}");
    }
    let stored: i64 = sqlx::query_scalar("SELECT count(*) FROM erp_milestones WHERE package_id=$1 AND status='confirmed'").bind(package).fetch_one(&pool).await?;
    assert_eq!(stored, 0, "no refused reference is saved");
    // A well-formed voucher No. passes the reference check (later business rules may still apply).
    let ok = record("PV/2026/1234").await;
    assert!(ok.json::<Value>()["error"]["fields"]["dataManRef"].is_null(), "{}", ok.text());

    // Gate entry: a DataMan look-alike can't be saved as a "manual" entry.
    sqlx::query("INSERT INTO master_items (kind,value,approved,source,approved_by) VALUES ('supplier','QA-R8 supplier',true,'admin','QA-R8 test')").execute(&pool).await?;
    let gate = login_as(&server, &pool, "qa-r8-2-gate", "gate").await?;
    for gate_ref in ["DH0Gate 2026 9999", "dh0gate  2026  9999", "DHOGa1e 2026 9999"] {
        let res = server.post("/api/v1/receiving-visits")
            .add_header("cookie", &gate).add_header("x-requested-with", "kpmpl-web")
            .add_header("idempotency-key", Uuid::now_v7().to_string())
            .json(&json!({"officialGateEntryRef": gate_ref, "vehicleNumber": "MH20QA8202", "supplierDisplayName": "QA-R8 supplier",
                "materialDisplayName": "WASTE KRAFT", "grossWeight": {"value": "21000", "unit": "kg"}, "notes": "QA-R8 manual test truck"})).await;
        res.assert_status(StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(res.json::<Value>()["error"]["code"], "DATAMAN_NOT_FOUND", "{gate_ref:?}");
    }
    let _ = tokio::fs::remove_dir_all(root).await;
    Ok(())
}
