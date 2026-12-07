ALTER TABLE document_packages ADD COLUMN IF NOT EXISTS accounting_state JSONB;
ALTER TABLE document_packages ADD COLUMN IF NOT EXISTS accounting_checks JSONB NOT NULL DEFAULT '[]'::jsonb;
