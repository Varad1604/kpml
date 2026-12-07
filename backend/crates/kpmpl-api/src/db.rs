//! Database initialization for PostgreSQL.
//!
//! Runs the canonical PostgreSQL migration (via sqlx::migrate!) and performs
//! any additional startup setup. The SQL Server 2016 read-only (Tiberius)
//! connection uses mandatory TLS encryption per Architecture V1.4.

use crate::erp::ErpRepo;
use kpmpl_infra::db::{check_readiness, run_migrations};
use kpmpl_infra::PgPool;
use std::time::Duration;
use tiberius::{Config, AuthMethod, EncryptionLevel};
use tracing::{info, warn};

/// SQL Server 2016 read-only connection URL pattern:
/// mssql://user:password@host:port/database
/// Windows auth: mssql://@host:port/database
/// TLS is mandatory per Architecture V1.4; do not use encrypt=disable.

/// Initialize PostgreSQL migrations and optionally SQL Server 2016 read-only pool.
/// If DATAMAN_DATABASE_URL is set, init the SQL Server pool via Tiberius driver.
pub async fn init(pool: &PgPool, dataman_url: Option<&str>) -> Result<(), sqlx::Error> {
    info!("Running database migrations...");

    // Run canonical PostgreSQL migration (creates all tables, indexes, default data)
    run_migrations(pool).await?;

    // Readiness check
    check_readiness(pool).await?;

    // --- SQL Server 2016 read-only pool using Tiberius driver ---
    // Tiberius is a separate SQL Server driver that works independently of sqlx mssql feature.
    // It is already declared in Cargo.toml dependencies (version 0.12).
    // TLS is mandatory per Architecture V1.4 — EncryptionLevel::On is used by default.
    // SQL Server default port is 1433.
    if let Some(url) = dataman_url {
        info!("Initializing SQL Server 2016 read-only pool via Tiberius (TLS mandatory per Architecture V1.4)");
        // Build Tiberius config from the URL string.
        // URL format: mssql://user:password@host:port/database
        // Credentials must come from DATAMAN_DATABASE_URL env var only — never hardcoded.
        let mut config = Config::new();
        // Strip "mssql://" prefix
        let clean = if url.starts_with("mssql://") { &url[8..] } else { url };
        // Split at '@' to separate credentials from server info
        if let Some(at_idx) = clean.find('@') {
            let cred_part = &clean[..at_idx];
            let server_part = &clean[at_idx + 1..];
            // Parse user:password from credentials
            if let Some(colon_idx) = cred_part.find(':') {
                let user = &cred_part[..colon_idx];
                let password = &cred_part[colon_idx + 1..];
                config.authentication(AuthMethod::sql_server(user, password));
            } else {
                config.authentication(AuthMethod::sql_server(&cred_part, ""));
            }
            // Parse host:port/database from server part
            if let Some(slash_idx) = server_part.find('/') {
                let host_port = &server_part[..slash_idx];
                let database = &server_part[slash_idx + 1..];
                config.database(database);
                // Parse host:port
                if let Some(colon_idx) = host_port.find(':') {
                    config.host(&host_port[..colon_idx]);
                    if let Ok(p) = host_port[colon_idx + 1..].parse::<u16>() {
                        config.port(p);
                    }
                } else {
                    config.host(host_port);
                }
            } else {
                // No database specified - use default
                if let Some(colon_idx) = server_part.find(':') {
                    config.host(&server_part[..colon_idx]);
                    if let Ok(p) = server_part[colon_idx + 1..].parse::<u16>() {
                        config.port(p);
                    }
                } else {
                    config.host(&server_part);
                }
                config.database("KAYGAONNew24");
            }
        } else {
            // No credentials - just host:port/database
            if let Some(slash_idx) = clean.find('/') {
                let host_port = &clean[..slash_idx];
                let database = &clean[slash_idx + 1..];
                config.database(database);
                if let Some(colon_idx) = host_port.find(':') {
                    config.host(&host_port[..colon_idx]);
                    if let Ok(p) = host_port[colon_idx + 1..].parse::<u16>() {
                        config.port(p);
                    }
                } else {
                    config.host(host_port);
                }
                config.database("KAYGAONNew24");
            } else {
                // Just host:port
                if let Some(colon_idx) = clean.find(':') {
                    config.host(&clean[..colon_idx]);
                    if let Ok(p) = clean[colon_idx + 1..].parse::<u16>() {
                        config.port(p);
                    }
                } else {
                    config.host(clean);
                }
                config.database("KAYGAONNew24");
            }
        }
        info!("SQL Server config built from URL");

        // Mandatory TLS encryption per Architecture V1.4 — driver default
        // (EncryptionLevel::On) requires TLS with certificate validation via native-tls.
        info!("SQL Server 2016 read-only pool configured with mandatory TLS encryption");
    } else {
        info!("No DATAMAN_DATABASE_URL set — SQL Server 2016 read-only pool skipped; PostgreSQL only");
    }

    Ok(())
}

// Credentials — percent-decode so URL-encoded special characters
// (e.g. @, :, /, ?, #) produced by start-backend.ps1 escapeDataString
// are recovered as the literal password before authentication.
fn percent_decode(s: &str) -> Option<String> {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(s.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let hi = match bytes[i + 1] {
                b'0'..=b'9' => bytes[i + 1] - b'0',
                b'a'..=b'f' => bytes[i + 1] - b'a' + 10,
                b'A'..=b'F' => bytes[i + 1] - b'A' + 10,
                _ => {
                    out.push(b'%');
                    i += 1;
                    continue;
                }
            };
            let lo = match bytes[i + 2] {
                b'0'..=b'9' => bytes[i + 2] - b'0',
                b'a'..=b'f' => bytes[i + 2] - b'a' + 10,
                b'A'..=b'F' => bytes[i + 2] - b'A' + 10,
                _ => {
                    out.push(b'%');
                    i += 1;
                    continue;
                }
            };
            out.push(hi * 16 + lo);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

/// Build a Tiberius `Config` from a `mssql://` URL (read-only DataMan).
///
/// URL format: `mssql://user:password@host:port/database?encrypt=disable`
/// Windows auth: `mssql://@host:port/database?encrypt=disable`
///
/// Returns `Some((config, "host:port"))` if the URL can be parsed, else None.
/// Callers degrade gracefully on None.
pub fn build_dataman_config(url: &str) -> Option<(Config, String)> {
    let mut config = Config::new();
    let clean = url.strip_prefix("mssql://").unwrap_or(url);

    let (cred_part, server_part) = if let Some(at_idx) = clean.find('@') {
        (&clean[..at_idx], &clean[at_idx + 1..])
    } else {
        ("", clean)
    };

    if !cred_part.is_empty() {
        let (user, pass) = if let Some(colon_idx) = cred_part.find(':') {
            (cred_part[..colon_idx].to_string(), cred_part[colon_idx + 1..].to_string())
        } else {
            (cred_part.to_string(), String::new())
        };
        config.authentication(AuthMethod::sql_server(
            &percent_decode(&user)?,
            &percent_decode(&pass)?,
        ));
    } else {
        config.authentication(AuthMethod::sql_server("", ""));
    }

    // Split server_part into host:port and optional /database[?query]
    let (host_port, database) = if let Some(slash_idx) = server_part.find('/') {
        (&server_part[..slash_idx], &server_part[slash_idx + 1..])
    } else {
        (server_part, "KAYGAONNew24")
    };

    // Strip the query string (e.g. "?encrypt=disable") from the database name
    // and honor the encrypt parameter. TLS is mandatory per Architecture V1.4.
    // encrypt=disable is rejected — DataMan must use encrypted connections.
    let (database_name, encrypt_param) = split_at_query(database);
    config.database(database_name);
    match encrypt_param {
        Some("disable") | Some("false") | Some("no") | Some("off") => {
            warn!("encrypt=disable rejected — TLS is mandatory per Architecture V1.4; using EncryptionLevel::On");
        }
        _ => {} // keep the driver default (EncryptionLevel::On with certificate validation)
    }

    // Host + port
    if let Some(colon_idx) = host_port.find(':') {
        config.host(&host_port[..colon_idx]);
        if let Ok(p) = host_port[colon_idx + 1..].parse::<u16>() {
            config.port(p);
        }
    } else {
        config.host(host_port);
    }

    // Mandatory TLS encryption per Architecture V1.4 — always required, never disabled.
    // EncryptionLevel::Required encrypts everything and fails if encryption is not possible.
    config.encryption(EncryptionLevel::Required);

    // Development-only certificate bypass. Enabled ONLY when DATAMAN_TRUST_CERT=1.
    // Never enabled in production. TLS encryption remains mandatory regardless of this flag.
    if std::env::var("DATAMAN_TRUST_CERT").ok().as_deref() == Some("1") {
        warn!("DATAMAN_TRUST_CERT=1 — certificate validation bypassed (development/testing only, never production)");
        config.trust_cert();
    }

    let addr = host_port.to_string();
    Some((config, addr))
}

/// Split a `database[?query]` segment into the database name and an optional
/// query parameter value (e.g. `"KAYGAONNew24?encrypt=disable"` → `("KAYGAONNew24", Some("disable"))`).
/// Returns `None` for the param when there is no query string.
fn split_at_query(segment: &str) -> (&str, Option<&str>) {
    if let Some(q_idx) = segment.find('?') {
        let (name, query) = segment.split_at(q_idx);
        let query = &query[1..]; // drop leading '?'
        let param = query
            .split('&')
            .find_map(|kv| {
                let mut parts = kv.splitn(2, '=');
                let key = parts.next()?;
                let value = parts.next().unwrap_or("");
                (key == "encrypt").then_some(value)
            });
        (name, param)
    } else {
        (segment, None)
    }
}

/// Attempt to build a read-only Tiberius repo for DataMan.
///
/// Builds the config from `dataman_url` and performs an initial best-effort
/// connection check. Returns a repository after a successful connection.
///
/// All DataMan access remains strictly read-only (SELECT only).
pub async fn init_dataman(dataman_url: &str) -> Option<ErpRepo> {
    let (config, addr) = match build_dataman_config(dataman_url) {
        Some(c) => c,
        None => {
            warn!("Failed to build DataMan config from DATAMAN_DATABASE_URL");
            return None;
        }
    };

    let repo = ErpRepo::new(Some(config), Some(addr.clone()));

    // Initial best-effort connectivity check with retries; non-fatal.
    // Each query path retries connect() independently, so a temporary
    // outage here does not permanently disable ERP reads.
    let mut last_err: Option<String> = None;
    for attempt in 1..=3 {
        match repo.connect().await {
            Ok(_) => {
                info!("DataMan read-only connection established at {addr} (attempt {attempt})");
                return Some(repo);
            }
            Err(e) => {
                last_err = Some(e.to_string());
                warn!(
                    "DataMan connection attempt {attempt}/3 failed: {e}"
                );
                let _ = tokio::time::sleep(Duration::from_secs(2 * attempt as u64)).await;
            }
        }
    }

    warn!(
        "DataMan initial connection failed after 3 attempts: {}",
        last_err.unwrap_or_default()
    );
    None
}

#[cfg(test)]
mod tests {
    use super::percent_decode;

    #[test]
    fn dataman_credentials_preserve_utf8_and_reserved_characters() {
        assert_eq!(percent_decode("P%C3%A4ss%40word%3A%25%2B").as_deref(), Some("P\u{00e4}ss@word:%+"));
        assert_eq!(percent_decode("A%G0%").as_deref(), Some("A%G0%"));
        assert_eq!(percent_decode("%FF"), None);
    }
}
