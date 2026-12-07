-- R3-M4: bind an Idempotency-Key to the SHA-256 of the request body it answered.
ALTER TABLE idempotency_records ADD COLUMN IF NOT EXISTS request_body_sha256 TEXT;
