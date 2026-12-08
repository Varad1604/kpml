-- Down / repair note for 20261208000004_r9_grn_unique_per_fy (Round 9 R8-1).
-- Run 20261208000005's down first. No data is lost: official_grn_ref is untouched; the
-- generated key columns, the duplicate marker and the review list are dropped.
-- To keep the review list for audit, export it first:
--   \copy (SELECT * FROM data_review_flags) TO 'data_review_flags.csv' CSV HEADER
DROP INDEX IF EXISTS uq_receiving_visits_grn_key_fy;
ALTER TABLE receiving_visits
    DROP COLUMN IF EXISTS grn_duplicate_of,
    DROP COLUMN IF EXISTS grn_fy,
    DROP COLUMN IF EXISTS official_grn_key;
DROP TABLE IF EXISTS data_review_flags;
DROP FUNCTION IF EXISTS kpmpl_financial_year(timestamptz);
DROP FUNCTION IF EXISTS kpmpl_grn_key(text);
DELETE FROM _sqlx_migrations WHERE version = 20261208000004;
-- Repair without rolling back: to clear one flagged duplicate after review, fix the GRN on
-- the wrong truck, then: UPDATE receiving_visits SET grn_duplicate_of = NULL WHERE id = '<id>';
--   UPDATE data_review_flags SET resolved_at = now(), resolved_by = '<name>' WHERE visit_id = '<id>';
-- (the unique index refuses the first statement while the GRN still clashes).
