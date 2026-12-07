//! Background jobs guarded by database locks (Architecture V1.4).
//!
//! Wrap every scheduled job (ERP automation, cleanup) in `with_job_lock` so
//! only one instance runs at a time, even if a second API process starts.
//! Uses a PostgreSQL session advisory lock held on one pooled connection.

use sqlx::PgPool;
use std::future::Future;

/// Stable 64-bit lock id derived from the job name.
pub fn lock_id(job: &str) -> i64 {
    let d = crate::docstore::sha256_hex(job.as_bytes());
    let hi = u64::from_str_radix(d.get(..16).unwrap_or("0"), 16).unwrap_or(0);
    i64::from_ne_bytes(hi.to_ne_bytes())
}

/// Runs `job` only if this process wins the lock; returns `Ok(None)` if
/// another runner already holds it.
pub async fn with_job_lock<F, T>(pool: &PgPool, job: &str, f: F) -> Result<Option<T>, sqlx::Error>
where
    F: Future<Output = T>,
{
    let id = lock_id(job);
    let mut conn = pool.acquire().await?;
    let got: bool = sqlx::query_scalar("SELECT pg_try_advisory_lock($1)")
        .bind(id)
        .fetch_one(&mut *conn)
        .await?;
    if !got {
        return Ok(None);
    }
    let out = f.await;
    let _ = sqlx::query("SELECT pg_advisory_unlock($1)").bind(id).execute(&mut *conn).await;
    Ok(Some(out))
}

#[cfg(test)]
mod tests {
    #[test]
    fn lock_id_is_stable() {
        assert_eq!(super::lock_id("erp-sync"), super::lock_id("erp-sync"));
        assert_ne!(super::lock_id("erp-sync"), super::lock_id("cleanup"));
    }
}
