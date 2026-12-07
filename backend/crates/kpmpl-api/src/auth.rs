//! Authentication and session management.
//!
//! Sessions are server-side, stored in PostgreSQL. The session ID is an
//! opaque token in the `__Host-kpmpl_sid` cookie. The cookie is HttpOnly,
//! SameSite=Lax, Path=/. On localhost (dev) the Secure flag is omitted because
//! Chrome/Firefox accept Secure cookies on http://localhost, but Safari does not.
//!
//! Passwords are hashed with Argon2id. Session tokens are high-entropy random
//! values stored as a SHA-256 digest (indexed lookup); see `hash_token`.

use crate::types::*;
use argon2::{
    Argon2, PasswordHasher, PasswordVerifier,
    password_hash::{SaltString, PasswordHash, rand_core::OsRng},
};
use axum::http::HeaderMap;
use sqlx::PgPool;
use std::time::{SystemTime, UNIX_EPOCH};
use uuid::Uuid;

pub const COOKIE_NAME: &str = "__Host-kpmpl_sid";
pub const SESSION_IDLE_SECS: u64 = 2 * 60 * 60; // 2 h
pub const SESSION_ABSOLUTE_SECS: u64 = 12 * 60 * 60; // 12 h

/// Digest a session token for storage (the raw token is never stored).
///
/// The token is 32 characters drawn by a CSPRNG from a 56-symbol alphabet
/// (~186 bits), so a fast keyed-free SHA-256 is the correct construction: it
/// gives an indexed O(1) lookup. A salted Argon2 hash here forced every request
/// to verify against every live session (CPU/memory DoS) and is removed.
pub fn hash_token(token: &str) -> String {
    kpmpl_infra::docstore::sha256_hex(token.as_bytes())
}

/// Create a new session for a user; returns the raw token (set in cookie).
pub async fn create_session<'e>(
    pool: impl sqlx::Executor<'e, Database = sqlx::Postgres>,
    user_id: &str,
) -> Result<String, sqlx::Error> {
    let token: String = random_password(32);
    let token_hash = hash_token(&token);
    let now = chrono::Utc::now();
    let expires = now + chrono::Duration::seconds(SESSION_ABSOLUTE_SECS as i64);
    let user_id_uuid = Uuid::parse_str(user_id)
        .map_err(|_| sqlx::Error::RowNotFound)?;

    sqlx::query(
        "INSERT INTO sessions (id, user_id, token_hash, created_at, expires_at, last_seen_at) VALUES ($1, $2, $3, $4, $5, $4)",
    )
    .bind(Uuid::now_v7())
    .bind(user_id_uuid)
    .bind(&token_hash)
    .bind(now)
    .bind(expires)
    .execute(pool)
    .await
    .map_err(|e| {
        tracing::error!("create_session DB error: {e:?}");
        e
    })?;

    Ok(token)
}

/// Look up a user by session token. Returns None if unknown, past its
/// absolute expiry, idle longer than `SESSION_IDLE_SECS`, or the user is
/// deactivated. A valid hit slides the idle window.
pub async fn user_from_token(pool: &PgPool, token: &str) -> Option<User> {
    let now = chrono::Utc::now();
    let idle_cutoff = now - chrono::Duration::seconds(SESSION_IDLE_SECS as i64);
    let token_hash = hash_token(token);
    let row = sqlx::query_as::<_, (uuid::Uuid, uuid::Uuid, String, String, String, bool, bool, Option<bool>)>(
        r#"
        SELECT s.id, u.id, u.username, u.display_name, u.roles_json, u.synthetic, u.active, u.must_change_password
        FROM sessions s JOIN users u ON u.id = s.user_id
        WHERE s.token_hash = $1 AND s.expires_at > $2 AND s.last_seen_at > $3 AND u.active = true
        "#,
    )
    .bind(&token_hash)
    .bind(now)
    .bind(idle_cutoff)
    .fetch_optional(pool)
    .await
    .ok()??;

    let (session_id, id_uuid, username, display_name, roles_json, synthetic, active, must_change) = row;
    let _ = sqlx::query("UPDATE sessions SET last_seen_at = $1 WHERE id = $2")
        .bind(now)
        .bind(session_id)
        .execute(pool)
        .await;

    Some(User {
        id: id_uuid.to_string(),
        username,
        display_name,
        roles_json,
        synthetic,
        active,
        must_change_password: must_change,
    })
}

/// Revoke a session (logout).
pub async fn revoke_session(
    pool: &PgPool,
    token: &str,
) -> Result<(), sqlx::Error> {
    sqlx::query("DELETE FROM sessions WHERE token_hash = $1")
        .bind(hash_token(token))
        .execute(pool)
        .await?;
    Ok(())
}

/// Revoke all sessions for a user.
pub async fn revoke_all_sessions<'e>(
    pool: impl sqlx::Executor<'e, Database = sqlx::Postgres>,
    user_id: &str,
) -> Result<(), sqlx::Error> {
    let user_id_uuid = Uuid::parse_str(user_id)
        .map_err(|_| sqlx::Error::RowNotFound)?;
    sqlx::query("DELETE FROM sessions WHERE user_id = $1")
        .bind(&user_id_uuid)
        .execute(pool)
        .await?;
    Ok(())
}

/// Hash a password with Argon2id and a randomly generated salt.
///
/// The `salt` parameter is accepted for API compatibility but is ignored —
/// Argon2id generates its own cryptographically random salt internally, which
/// is embedded in the returned PHC-encoded hash string.
pub fn hash_password(
    password: &str,
    _salt: &str,
) -> Result<String, argon2::password_hash::Error> {
    let argon2 = Argon2::default();
    let salt = SaltString::generate(&mut OsRng);
    argon2.hash_password(password.as_bytes(), &salt).map(|h| h.to_string())
}

/// Verify a password against a stored Argon2id PHC hash using constant-time
/// comparison performed by the argon2 library.
///
/// The `salt` parameter is accepted for API compatibility but is ignored —
/// the salt is extracted from the stored PHC hash.
pub fn verify_password(
    password: &str,
    _salt: &str,
    expected_hash: &str,
) -> bool {
    let parsed_hash = match PasswordHash::new(expected_hash) {
        Ok(h) => h,
        Err(_) => return false,
    };
    Argon2::default()
        .verify_password(password.as_bytes(), &parsed_hash)
        .is_ok()
}

/// Extract the session cookie from the request headers.
pub fn extract_token(headers: &HeaderMap) -> Option<String> {
    let cookie = headers.get("cookie")?.to_str().ok()?;
    for part in cookie.split(';') {
        let part = part.trim();
        if let Some(rest) = part.strip_prefix(&format!("{}=", COOKIE_NAME)) {
            return Some(rest.to_string());
        }
    }
    None
}

/// Session cookie name on a plain-http address that is not localhost: browsers drop
/// `Secure` cookies there, and the `__Host-` prefix requires `Secure`.
pub const COOKIE_NAME_LAN: &str = "kpmpl_sid";

/// Build the Set-Cookie header value for a session.
///
/// `__Host-` cookies need the `Secure` flag, and browsers accept `Secure` cookies only
/// on https or http://localhost. Behind Caddy (https) and on localhost this keeps today's
/// cookie. On a plain-http private address (the app shared on the plant's Wi-Fi) the
/// session uses the shorter name without `Secure`, so the browser keeps it.
pub fn cookie_value(token: &str, headers: &HeaderMap) -> String {
    let host = headers.get(axum::http::header::HOST).and_then(|v| v.to_str().ok());
    let https = headers
        .get(axum::http::header::FORWARDED)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|f| f.to_ascii_lowercase().contains("proto=https"));
    let localhost = host.is_some_and(|h| {
        let h = h.split(':').next().unwrap_or("");
        h == "localhost" || h == "127.0.0.1" || h == "::1"
    });
    if https || localhost {
        format!("{}={}; Path=/; HttpOnly; SameSite=Lax; Secure", COOKIE_NAME, token)
    } else {
        format!("{}={}; Path=/; HttpOnly; SameSite=Lax", COOKIE_NAME_LAN, token)
    }
}

/// The expiry form of [`cookie_value`] for the same request.
pub fn expired_cookie_value(headers: &HeaderMap) -> String {
    format!("{}; Max-Age=0", cookie_value("", headers))
}

/// Get current UTC timestamp as unix seconds.
#[allow(dead_code)]
pub fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}
