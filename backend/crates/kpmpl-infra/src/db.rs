//! Database connection and pool management for PostgreSQL.

use sqlx::postgres::PgPoolOptions;
use sqlx::{Pool, Postgres, Row};
use std::sync::Arc;
use tracing::info;

/// PostgreSQL connection pool type alias (re-exported from lib.rs as PgPool)
pub type PgPool = Pool<Postgres>;

/// Create a PostgreSQL connection pool from connection string
pub async fn create_pool(conn_str: &str, max_size: u32) -> Result<Arc<PgPool>, sqlx::Error> {
    let pool = PgPoolOptions::new()
        .max_connections(max_size)
        .min_connections(1)
        .connect(conn_str)
        .await?;

    info!("PostgreSQL pool created with {} connections", max_size);

    Ok(Arc::new(pool))
}

/// Create a connection pool with default settings
pub async fn create_default_pool(conn_str: &str) -> Result<Arc<PgPool>, sqlx::Error> {
    create_pool(conn_str, 10).await
}

/// Run database migrations against the given pool.
/// Applies the canonical PostgreSQL migration from the `migrations/` directory.
pub async fn run_migrations(pool: &PgPool) -> Result<(), sqlx::Error> {
    info!("Running PostgreSQL migrations...");
    // 0001 was a SQLite baseline and is not part of the PostgreSQL-only
    // V1.4 stack; databases that recorded it must not fail on its absence.
    let mut migrator = sqlx::migrate!("../../migrations");
    migrator.set_ignore_missing(true);
    migrator.run(pool).await?;
    info!("PostgreSQL migrations completed");
    Ok(())
}

/// Perform a readiness check against the PostgreSQL database.
/// Runs a simple `SELECT 1` to verify the connection is alive.
pub async fn check_readiness(pool: &PgPool) -> Result<(), sqlx::Error> {
    let row = sqlx::query("SELECT 1 as ready").fetch_one(pool).await?;
    let _ready: i32 = row.try_get("ready")?;
    info!("PostgreSQL readiness check passed");
    Ok(())
}
