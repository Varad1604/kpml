//! Local NTFS document store (Architecture V1.4).
//!
//! Files live on a local volume, are named by an opaque UUIDv7 key (never the
//! user's filename) and are written atomically (temp file + fsync + rename).
//! SHA-256 is recorded at write time and re-verified on every read, so the API
//! never serves bytes that changed on disk. The browser never sees a path.
//! The off-host backup copies this directory plus a SHA-256 manifest.

use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use tokio::io::AsyncWriteExt;

#[derive(Debug, thiserror::Error)]
pub enum DocStoreError {
    #[error("document store I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("invalid storage key")]
    InvalidKey,
    #[error("integrity check failed for stored document")]
    IntegrityMismatch,
}

#[derive(Debug, Clone)]
pub struct StoredFile {
    /// Opaque key `<uuid>.pdf`, stored in `document_files.storage_key`.
    pub storage_key: String,
    /// Lower-case hex SHA-256, stored in `document_files.sha256`.
    pub sha256: String,
    pub size_bytes: i64,
}

#[derive(Debug, Clone)]
pub struct DocumentStore {
    root: PathBuf,
}

pub fn sha256_hex(data: &[u8]) -> String {
    Sha256::digest(data).iter().map(|b| format!("{b:02x}")).collect()
}

impl DocumentStore {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    /// `DOCUMENT_STORE_DIR` is required (e.g. `D:\kpmpl\documents`).
    pub fn from_env() -> Result<Self, String> {
        std::env::var("DOCUMENT_STORE_DIR")
            .map(Self::new)
            .map_err(|_| "DOCUMENT_STORE_DIR environment variable is required".to_string())
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Create the root and prove it is writable (startup and /readyz).
    pub async fn ensure_ready(&self) -> Result<(), DocStoreError> {
        tokio::fs::create_dir_all(&self.root).await?;
        let probe = self.root.join(".write-probe");
        tokio::fs::write(&probe, b"ok").await?;
        tokio::fs::remove_file(&probe).await?;
        Ok(())
    }

    fn path_for(&self, key: &str) -> Result<PathBuf, DocStoreError> {
        // Keys are ours: <uuid>.pdf. Anything else is rejected so a tampered
        // DB row can never escape the root.
        let stem = key.strip_suffix(".pdf").ok_or(DocStoreError::InvalidKey)?;
        uuid::Uuid::parse_str(stem).map_err(|_| DocStoreError::InvalidKey)?;
        Ok(self.root.join(key))
    }

    pub async fn put(&self, data: &[u8]) -> Result<StoredFile, DocStoreError> {
        let id = uuid::Uuid::now_v7();
        let key = format!("{id}.pdf");
        let final_path = self.path_for(&key)?;
        let tmp_path = self.root.join(format!("{id}.tmp"));
        let size_bytes = i64::try_from(data.len()).map_err(|_| DocStoreError::InvalidKey)?;
        {
            let mut f = tokio::fs::File::create(&tmp_path).await?;
            f.write_all(data).await?;
            f.sync_all().await?;
        }
        if let Err(e) = tokio::fs::rename(&tmp_path, &final_path).await {
            let _ = tokio::fs::remove_file(&tmp_path).await;
            return Err(e.into());
        }
        Ok(StoredFile { storage_key: key, sha256: sha256_hex(data), size_bytes })
    }

    /// Read and verify against the SHA-256 recorded at upload.
    pub async fn get_verified(&self, key: &str, expected_sha256: &str) -> Result<Vec<u8>, DocStoreError> {
        let data = tokio::fs::read(self.path_for(key)?).await?;
        if !sha256_hex(&data).eq_ignore_ascii_case(expected_sha256) {
            return Err(DocStoreError::IntegrityMismatch);
        }
        Ok(data)
    }

    /// Used only to clean up a file whose DB insert failed.
    pub async fn delete(&self, key: &str) -> Result<(), DocStoreError> {
        tokio::fs::remove_file(self.path_for(key)?).await?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn roundtrip_and_tamper_detection() -> Result<(), DocStoreError> {
        let dir = std::env::temp_dir().join(format!("kpmpl-docstore-{}", uuid::Uuid::now_v7()));
        let store = DocumentStore::new(&dir);
        store.ensure_ready().await?;
        let f = store.put(b"%PDF-1.7 hello").await?;
        assert_eq!(store.get_verified(&f.storage_key, &f.sha256).await?, b"%PDF-1.7 hello");
        tokio::fs::write(dir.join(&f.storage_key), b"%PDF-1.7 evil").await?;
        assert!(matches!(
            store.get_verified(&f.storage_key, &f.sha256).await,
            Err(DocStoreError::IntegrityMismatch)
        ));
        assert!(matches!(store.get_verified("../x.pdf", "").await, Err(DocStoreError::InvalidKey)));
        let _ = tokio::fs::remove_dir_all(&dir).await;
        Ok(())
    }
}
