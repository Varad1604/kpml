//! Configuration module

use serde::{Deserialize, Serialize};
use std::env;

/// Application configuration
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Config {
    pub app_env: String,
    pub database_url: String,
    pub web_origin: String,
    pub session_max_per_user: i32,
    pub session_timeout_minutes: i32,
    pub max_upload_mb: i32,
    pub max_file_size_bytes: i64,
    pub argon2_salt_length: u32,
    pub argon2_memory_kib: u32,
    pub argon2_threads: u32,
    pub argon2_iterations: u32,
}

impl Config {
    /// Load configuration from environment variables
    pub fn from_env() -> Result<Self, String> {
        Ok(Self {
            app_env: env::var("APP_ENV").unwrap_or_else(|_| "development".to_string()),
            database_url: env::var("DATABASE_URL")
                .map_err(|_| "DATABASE_URL is required".to_string())?,
            web_origin: env::var("WEB_ORIGIN")
                .unwrap_or_else(|_| "http://localhost:5432".to_string()),
            session_max_per_user: env::var("SESSION_MAX_PER_USER")
                .unwrap_or_else(|_| "5".to_string())
                .parse()
                .map_err(|_| "Invalid SESSION_MAX_PER_USER".to_string())?,
            session_timeout_minutes: env::var("SESSION_TIMEOUT_MINUTES")
                .unwrap_or_else(|_| "12".to_string())
                .parse()
                .map_err(|_| "Invalid SESSION_TIMEOUT_MINUTES".to_string())?,
            max_upload_mb: env::var("MAX_UPLOAD_MB")
                .unwrap_or_else(|_| "10".to_string())
                .parse()
                .map_err(|_| "Invalid MAX_UPLOAD_MB".to_string())?,
            max_file_size_bytes: 10 * 1024 * 1024, // 10 MB default
            argon2_salt_length: 16,
            argon2_memory_kib: 19456,
            argon2_threads: 2,
            argon2_iterations: 2,
        })
    }
}
