-- Architecture V1.4 hardening. Additive and idempotent: safe to run on top of
-- the existing canonical migration(s) in this folder (not included in the
-- Mission 03 review zip; copy them in beside this file before running).

-- Sessions: deterministic SHA-256 token digest (indexed O(1) lookup) and
-- idle-timeout tracking. Old Argon2 session rows cannot be looked up by digest,
-- so they are cleared: every user signs in once after deploy.
ALTER TABLE sessions ADD COLUMN IF NOT EXISTS last_seen_at TIMESTAMPTZ;
UPDATE sessions SET last_seen_at = created_at WHERE last_seen_at IS NULL;
ALTER TABLE sessions ALTER COLUMN last_seen_at SET NOT NULL;
ALTER TABLE sessions ALTER COLUMN last_seen_at SET DEFAULT now();
DELETE FROM sessions WHERE token_hash LIKE '$argon2%';
CREATE UNIQUE INDEX IF NOT EXISTS ux_sessions_token_hash ON sessions (token_hash);
CREATE INDEX IF NOT EXISTS ix_sessions_user_id ON sessions (user_id);

-- Login lockout persisted in PostgreSQL (governor handles per-IP speed).
ALTER TABLE users ADD COLUMN IF NOT EXISTS failed_login_count INTEGER NOT NULL DEFAULT 0;
ALTER TABLE users ADD COLUMN IF NOT EXISTS locked_until TIMESTAMPTZ;

-- Document store on local NTFS: bytes leave PostgreSQL; the row keeps the
-- opaque key and the SHA-256 recorded at upload. Legacy rows keep `content`
-- until migrated by the off-line copy tool, so it becomes nullable.
ALTER TABLE document_files ADD COLUMN IF NOT EXISTS storage_key TEXT;
ALTER TABLE document_files ADD COLUMN IF NOT EXISTS sha256 CHAR(64);
ALTER TABLE document_files ADD COLUMN IF NOT EXISTS scan_result TEXT;
ALTER TABLE document_files ALTER COLUMN content DROP NOT NULL;
CREATE UNIQUE INDEX IF NOT EXISTS ux_document_files_storage_key
    ON document_files (storage_key) WHERE storage_key IS NOT NULL;
ALTER TABLE document_files DROP CONSTRAINT IF EXISTS ck_document_files_has_bytes;
ALTER TABLE document_files ADD CONSTRAINT ck_document_files_has_bytes
    CHECK (content IS NOT NULL OR (storage_key IS NOT NULL AND sha256 IS NOT NULL));
