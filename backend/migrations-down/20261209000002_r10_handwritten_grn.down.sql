-- Down / repair note for 20261209000002_r10_handwritten_grn (Round 10 R9-1).
-- No GRN is lost: official_grn_ref, handwritten_grn_ref and handwritten_grn_date are untouched.
-- A pending official-over-handwritten request (grn_replacement_*) is dropped; export it first
-- if it matters, and note that the audit log and timeline keep every request and decision:
--   \copy (SELECT id, grn_replacement_ref, grn_replacement_reason, grn_replacement_requested_by_name,
--          grn_replacement_requested_at FROM receiving_visits WHERE grn_replacement_ref IS NOT NULL) TO 'r10_pending.csv' CSV HEADER
--   \copy (SELECT * FROM data_review_flags WHERE rule LIKE 'handwritten_grn_%_r10') TO 'r10_hw_flags.csv' CSV HEADER
-- Official GRNs marked grn_duplicate_of by this migration stay marked (review them as in the
-- Round 9 note).
DROP TRIGGER IF EXISTS trg_receiving_visits_grn_claims_update ON receiving_visits;
DROP TRIGGER IF EXISTS trg_receiving_visits_grn_claims_insert ON receiving_visits;
DROP FUNCTION IF EXISTS kpmpl_sync_grn_key_claims();
DROP TABLE IF EXISTS grn_key_claims;
DROP INDEX IF EXISTS idx_receiving_visits_handwritten_grn_key_fy;
ALTER TABLE receiving_visits
    DROP CONSTRAINT IF EXISTS receiving_grn_replacement_complete,
    DROP COLUMN IF EXISTS grn_replacement_requested_at,
    DROP COLUMN IF EXISTS grn_replacement_requested_by_name,
    DROP COLUMN IF EXISTS grn_replacement_requested_by,
    DROP COLUMN IF EXISTS grn_replacement_reason,
    DROP COLUMN IF EXISTS grn_replacement_ref,
    DROP COLUMN IF EXISTS handwritten_grn_duplicate_of,
    DROP COLUMN IF EXISTS handwritten_grn_key;
DELETE FROM _sqlx_migrations WHERE version = 20261209000002;
