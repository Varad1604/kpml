-- 0003_lossless_domain.sql - Add lossless domain columns to receiving_visits
-- Version: 3.0
-- Created: 2026-11-27
-- Database: PostgreSQL 16+
--
-- Adds v_type and v_no columns so the Visit domain round-trips losslessly
-- instead of being hardcoded on read. All statements use IF NOT EXISTS /
-- ADD COLUMN IF NOT EXISTS for idempotent re-application.

-- Add v_type column (visit type, e.g. "IN", "OUT")
ALTER TABLE receiving_visits
    ADD COLUMN IF NOT EXISTS v_type TEXT NOT NULL DEFAULT 'IN';

-- Add v_no column (visit number, optional)
ALTER TABLE receiving_visits
    ADD COLUMN IF NOT EXISTS v_no INTEGER;

-- Index on v_type for common query patterns
CREATE INDEX IF NOT EXISTS idx_receiving_visits_v_type ON receiving_visits(v_type);

-- Update schema version marker
INSERT INTO schema_version (version, description)
VALUES (3, 'Lossless domain: v_type and v_no columns added to receiving_visits')
ON CONFLICT (version) DO NOTHING;
