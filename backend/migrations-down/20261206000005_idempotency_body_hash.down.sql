ALTER TABLE idempotency_records DROP COLUMN IF EXISTS request_body_sha256;
DELETE FROM _sqlx_migrations WHERE version = 20261206000005;
