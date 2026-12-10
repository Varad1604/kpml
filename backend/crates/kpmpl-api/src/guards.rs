//! Round 5 request guards.
//!
//! * R3-M2 `permission_gate`: on every mutating route the session and the role
//!   are checked BEFORE the body is read or parsed, so an unauthenticated or
//!   unauthorised caller always gets 401/403 and never learns the body schema.
//! * R3-M4 `body_digest`: hashes the raw request body (SHA-256) into a
//!   task-local so idempotency records are bound to the body they answered.
//! * R3-M3 `json_errors`: any error response that is not already JSON (Axum
//!   defaults for 404/405/413/415/400 path/query rejections, timeouts) is
//!   rewritten into the standard `{"error":{...}}` envelope.

use crate::handlers::{self, AppState};
use axum::body::Body;
use axum::extract::{MatchedPath, Request, State};
use axum::http::{header, HeaderValue, Method, StatusCode};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use sha2::{Digest, Sha256};
use std::sync::Arc;

tokio::task_local! {
    /// Hex SHA-256 of the current mutating request's body.
    pub static BODY_SHA256: String;
}

/// The current request's body digest, if a mutating request is in flight.
pub fn current_body_sha256() -> Option<String> {
    BODY_SHA256.try_with(|h| h.clone()).ok()
}

/// Role actions a mutating route can accept (any one is enough). Handlers that
/// pick the action from the body re-check the exact one after parsing.
pub fn route_actions(method: &Method, route: &str) -> Option<&'static [&'static str]> {
    let route = route.strip_prefix("/api/v1").unwrap_or(route);
    let actions: &'static [&'static str] = match (method.as_str(), route) {
        ("POST", "/receiving-visits") => &["receiving.create"],
        ("PATCH", "/receiving-visits/{id}") => &["receiving.edit"],
        ("POST", "/receiving-visits/{id}/weighments") => &["weighment.record"],
        ("POST", "/receiving-visits/{id}/exit") => &["movement.exit"],
        ("POST", "/receiving-visits/{id}/plate-override-approval") => &["receiving.edit"],
        ("POST", "/grn-qc-exceptions") => &["grn.exception.resolve"],
        ("POST", "/receiving-visits/{id}/grn-links") => &["grn.record"],
        // Round 10 R9-1: approving an official GRN over a handwritten GRN reuses the existing
        // approval grant (Document Authority, Head Office); no role gains anything new.
        ("POST", "/receiving-visits/{id}/grn-replacement-decisions") => &["erp.plant_head_approval"],
        ("POST", "/receiving-visits/{id}/qc-inspections") => &["qc.measure"],
        ("POST", "/qc-inspections/{inspection_id}/decisions") => &["qc.decide"],
        ("POST", "/admin/users")
        | ("PATCH", "/admin/master-items/{id}")
        | ("PATCH", "/admin/users/{id}")
        | ("POST", "/admin/users/{id}/reset-password") => &["admin.users"],
        ("POST", "/document-packages")
        | ("PATCH", "/document-packages/{id}")
        | ("POST", "/document-packages/{id}/files")
        | ("DELETE", "/document-packages/{id}/files/{file_id}")
        | ("PUT", "/document-packages/{id}/items/{category}/applicability") => &["docs.prepare"],
        ("POST", "/document-packages/{id}/items/{category}/na-decision") => &["docs.submit"],
        ("POST", "/document-packages/{id}/actions") => &["docs.prepare", "docs.return", "docs.submit", "ho.review"],
        ("POST", "/document-packages/{id}/accounting") => &["accounting.checks", "accounting.approve", "accounting.review"],
        ("POST", "/accounting/cases/{id}/checks") => &["accounting.checks", "accounting.approve"],
        ("POST", "/head-office/reviews") => &["ho.review"],
        ("POST", "/head-office/cases/{id}/erp-milestones")
        | ("POST", "/document-packages/{id}/erp-milestones/plant-head-approval") => {
            &["erp.plant_head_approval", "erp.purchase_voucher", "erp.final_posting"]
        }
        ("POST", "/head-office/cases/{id}/reminders") => &["erp.reminder"],
        ("POST", "/erp/sync/trigger") => &["erp.sync.trigger"],
        ("POST", "/auth/change-password") => &["auth.self"],
        _ => return None,
    };
    Some(actions)
}

/// R3-M2: authenticate and authorise before any extractor touches the body.
pub async fn permission_gate(State(state): State<Arc<AppState>>, request: Request, next: Next) -> Response {
    let route = request.extensions().get::<MatchedPath>().map(|m| m.as_str().to_string());
    if let Some(actions) = route.as_deref().and_then(|r| route_actions(request.method(), r)) {
        let user = match handlers::require_user(State(state.clone()), request.headers().clone()).await {
            Ok(user) => user,
            Err(response) => return response,
        };
        if let Err(response) = handlers::authorize_any(&user, actions) {
            return response;
        }
    }
    next.run(request).await
}

/// R3-L2: the query keys each list route understands. A key outside the list (limit=, from=,
/// to=) is refused with 400 instead of being silently ignored, so a caller never thinks a
/// filter worked when it didn't. Routes not listed here are left alone.
pub fn allowed_query_keys(method: &Method, route: &str) -> Option<&'static [&'static str]> {
    if method != Method::GET {
        return None;
    }
    let route = route.strip_prefix("/api/v1").unwrap_or(route);
    let keys: &'static [&'static str] = match route {
        "/grn-qc-exceptions" => &["older"],
        "/receiving-visits" => &["gateWork", "gateEntryNo", "search", "qcStatus", "exitStatus", "grnStatus", "page", "pageSize", "sinceDays", "sort"],
        "/receiving-visits/counts" => &["days"],
        "/receiving-visits/{id}" => &["local"],
        "/document-packages/{id}" => &["fresh", "local"],
        "/document-packages" => &["page", "sort", "status", "search", "sinceDays"],
        "/qc/queue" => &["page", "sort", "status", "search"],
        "/head-office/cases" | "/accounting/queue" | "/head-accountant/cases"
        | "/admin/users" | "/qc/review-queue" | "/reports/overview" | "/grn-replacement-approvals" => &[],
        _ => return None,
    };
    Some(keys)
}

/// The first query key the route does not understand, if any.
pub fn unknown_query_key(query: Option<&str>, allowed: &[&str]) -> Option<String> {
    let query = query?;
    // Keys are plain ASCII; an encoded key never matches and is refused, which is the safe side.
    query
        .split('&')
        .filter(|pair| !pair.is_empty())
        .map(|pair| pair.split('=').next().unwrap_or_default().replace('+', " "))
        .find(|key| !allowed.contains(&key.as_str()))
}

pub async fn query_guard(State(state): State<Arc<AppState>>, request: Request, next: Next) -> Response {
    let route = request.extensions().get::<MatchedPath>().map(|m| m.as_str().to_string());
    if let Some(allowed) = route.as_deref().and_then(|r| allowed_query_keys(request.method(), r)) {
        if request.uri().query().is_some() {
            // Signed-out callers get 401 first, as on every other route.
            if let Err(response) = handlers::require_user(State(state.clone()), request.headers().clone()).await {
                return response;
            }
        }
        if let Some(key) = unknown_query_key(request.uri().query(), allowed) {
            let shown: String = key.chars().filter(|c| !c.is_control()).take(40).collect();
            let message = if allowed.is_empty() {
                format!("Unknown filter '{shown}'. This list takes no filters.")
            } else {
                format!("Unknown filter '{shown}'. Allowed: {}.", allowed.join(", "))
            };
            return handlers::bad_query(message);
        }
    }
    next.run(request).await
}

/// R3-M4: buffer the body once, hash it, and run the handler with the digest in scope.
pub async fn body_digest(request: Request, next: Next) -> Response {
    if matches!(*request.method(), Method::GET | Method::HEAD | Method::OPTIONS) {
        return next.run(request).await;
    }
    let (parts, body) = request.into_parts();
    // The outer RequestBodyLimitLayer bounds this read.
    let bytes = match axum::body::to_bytes(body, usize::MAX).await {
        Ok(bytes) => bytes,
        Err(_) => return json_error(StatusCode::PAYLOAD_TOO_LARGE),
    };
    // A retried multipart upload gets a fresh random boundary; hash it out.
    let boundary = parts
        .headers
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .filter(|v| v.starts_with("multipart/"))
        .and_then(|v| v.split("boundary=").nth(1))
        .map(|b| b.split(';').next().unwrap_or("").trim_matches('"').to_string())
        .filter(|b| !b.is_empty());
    let digest = match boundary {
        Some(b) => hex(&Sha256::digest(replace_all(&bytes, b.as_bytes(), b"BOUNDARY"))),
        None => hex(&Sha256::digest(&bytes)),
    };
    let request = Request::from_parts(parts, Body::from(bytes));
    BODY_SHA256.scope(digest, next.run(request)).await
}

fn replace_all(haystack: &[u8], needle: &[u8], with: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(haystack.len());
    let mut i = 0;
    while i < haystack.len() {
        if !needle.is_empty() && haystack[i..].starts_with(needle) {
            out.extend_from_slice(with);
            i += needle.len();
        } else {
            out.push(haystack[i]);
            i += 1;
        }
    }
    out
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn error_code(status: StatusCode) -> (&'static str, &'static str) {
    match status.as_u16() {
        400 => ("BAD_REQUEST", "Check the request and try again."),
        401 => ("UNAUTHENTICATED", "Please sign in."),
        403 => ("FORBIDDEN", "You don't have access to this action."),
        404 => ("NOT_FOUND", "Record not found."),
        405 => ("METHOD_NOT_ALLOWED", "This action isn't available here."),
        408 => ("TIMEOUT", "The request took too long. Try again."),
        413 => ("PAYLOAD_TOO_LARGE", "File is larger than 10 MB."),
        415 => ("UNSUPPORTED_MEDIA_TYPE", "Send this request as JSON."),
        422 => ("VALIDATION_FAILED", "Check the request fields and try again."),
        429 => ("RATE_LIMITED", "Too many requests. Wait and try again."),
        503 => ("UNAVAILABLE", "The service is unavailable. Try again shortly."),
        s if s >= 500 => ("SERVER_ERROR", "Something went wrong. Please try again."),
        _ => ("ERROR", "The request could not be completed."),
    }
}

fn json_error(status: StatusCode) -> Response {
    let (code, message) = error_code(status);
    let body = serde_json::json!({"error": {"code": code, "message": message, "requestId": uuid::Uuid::now_v7().to_string()}});
    (status, axum::Json(body)).into_response()
}

/// R3-M3: rewrite non-JSON error responses into the API's JSON envelope.
pub async fn json_errors(request: Request, next: Next) -> Response {
    let response = next.run(request).await;
    let status = response.status();
    let is_json = response
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.starts_with("application/json"));
    if status.as_u16() < 400 || is_json {
        return response;
    }
    let allow = response.headers().get(header::ALLOW).cloned();
    let mut replaced = json_error(status);
    if let Some(allow) = allow {
        replaced.headers_mut().insert(header::ALLOW, allow);
    }
    replaced
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    replaced
}

/// The API router with the Round 5 guards applied.
pub fn guarded_api_routes(state: Arc<AppState>) -> axum::Router<Arc<AppState>> {
    crate::api_routes()
        .route_layer(axum::middleware::from_fn(body_digest))
        .route_layer(axum::middleware::from_fn_with_state(state.clone(), query_guard))
        .route_layer(axum::middleware::from_fn_with_state(state, permission_gate))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_hints_name_the_field_not_the_parser() {
        use crate::handlers::json_field_hint;
        let numeric = "Failed to deserialize the JSON body into the target type: grossWeight: invalid type: integer `25000`, expected a string at line 1 column 20";
        assert_eq!(json_field_hint(numeric).unwrap(), "'grossWeight': send the weight as text in kg, for example \"25000\".");
        let missing = "Failed to deserialize the JSON body into the target type: missing field `vehicleNumber` at line 1 column 2";
        assert_eq!(json_field_hint(missing).unwrap(), "'vehicleNumber' is required.");
        assert!(json_field_hint("Failed to parse the request body as JSON: EOF").is_none());
    }

    #[test]
    fn junk_query_keys_are_found() {
        let visits = allowed_query_keys(&Method::GET, "/receiving-visits").unwrap();
        assert_eq!(unknown_query_key(Some("pageSize=10&qcStatus=pending&qcStatus=returned"), visits), None);
        assert_eq!(unknown_query_key(Some("limit=100000"), visits).as_deref(), Some("limit"));
        assert_eq!(unknown_query_key(Some("from=2099&to=2000"), visits).as_deref(), Some("from"));
        let packages = allowed_query_keys(&Method::GET, "/api/v1/document-packages").unwrap();
        assert_eq!(unknown_query_key(Some("limit=-1"), packages).as_deref(), Some("limit"));
        assert_eq!(unknown_query_key(None, packages), None);
        assert!(allowed_query_keys(&Method::POST, "/receiving-visits").is_none());
    }

    #[test]
    fn queue_and_documents_accept_paging_and_sort() {
        for route in ["/qc/queue", "/document-packages"] {
            let keys = allowed_query_keys(&Method::GET, route).unwrap();
            let query = if route == "/document-packages" {
                "page=2&sort=vehicle&status=pending&sinceDays=30"
            } else {
                "page=2&sort=vehicle&status=pending"
            };
            assert_eq!(unknown_query_key(Some(query), keys), None);
        }
    }

    #[test]
    fn every_mutating_route_has_actions() {
        assert_eq!(route_actions(&Method::POST, "/api/v1/receiving-visits"), Some(&["receiving.create"][..]));
        assert!(route_actions(&Method::GET, "/api/v1/receiving-visits").is_none());
        assert!(route_actions(&Method::POST, "/auth/login").is_none());
        assert!(route_actions(&Method::POST, "/document-packages/{id}/items/{category}/na-decision").is_some());
    }

    /// Round 10 R9-1: the GRN replacement decision reuses the existing approval grant and the
    /// role matrix gives it to Document Authority and Head Office only.
    #[test]
    fn grn_replacement_decision_uses_the_existing_approval_grant() {
        assert_eq!(
            route_actions(&Method::POST, "/api/v1/receiving-visits/{id}/grn-replacement-decisions"),
            Some(&["erp.plant_head_approval"][..])
        );
        let matrix: serde_json::Value =
            serde_json::from_str(include_str!("../../../../frontend/src/auth/role-matrix.json")).unwrap_or_default();
        let holders: Vec<&str> = matrix["roles"].as_object().map(|roles| {
            roles.iter()
                .filter(|(_, grants)| grants.as_array().is_some_and(|g| g.iter().any(|v| v == "erp.plant_head_approval")))
                .map(|(role, _)| role.as_str())
                .collect()
        }).unwrap_or_default();
        assert_eq!(holders, vec!["gate_doc_authority", "ho"]);
    }

    #[test]
    fn multipart_boundary_is_normalised() {
        assert_eq!(replace_all(b"--abc\r\nx--abc--", b"abc", b"B"), b"--B\r\nx--B--".to_vec());
    }

    #[test]
    fn error_codes_cover_axum_defaults() {
        for s in [400u16, 404, 405, 413, 415, 422] {
            assert_ne!(error_code(StatusCode::from_u16(s).unwrap_or(StatusCode::OK)).0, "ERROR");
        }
    }
}
