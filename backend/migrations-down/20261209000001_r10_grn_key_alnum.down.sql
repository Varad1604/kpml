-- Down / repair note for 20261209000001_r10_grn_key_alnum (Round 10 R8-1).
-- No data is lost going back: official_grn_ref is untouched. Going back restores the Round 9
-- key (trim, collapse spaces, lower-case) and recomputes the stored key.
-- Trucks flagged by this migration stay marked (grn_duplicate_of) so the Round 9 index can be
-- rebuilt; review them first or clear the marker per truck as in the Round 9 note.
-- To keep the review list for audit, export it first:
--   \copy (SELECT * FROM data_review_flags WHERE rule = 'grn_duplicate_fy_r10') TO 'r10_grn_flags.csv' CSV HEADER
CREATE OR REPLACE FUNCTION kpmpl_grn_key(raw text) RETURNS text
LANGUAGE plpgsql IMMUTABLE PARALLEL SAFE AS $$
DECLARE
    ws constant text := '[' || chr(32) || chr(9) || chr(10) || chr(12) || chr(13) || ']+';
    key text;
BEGIN
    key := btrim(regexp_replace(coalesce(raw, ''), ws, ' ', 'g'), ' ');
    key := translate(key, 'ABCDEFGHIJKLMNOPQRSTUVWXYZ', 'abcdefghijklmnopqrstuvwxyz');
    RETURN NULLIF(key, '');
END $$;
DROP INDEX IF EXISTS uq_receiving_visits_grn_key_fy;
ALTER TABLE receiving_visits DROP COLUMN IF EXISTS official_grn_key;
ALTER TABLE receiving_visits
    ADD COLUMN official_grn_key TEXT GENERATED ALWAYS AS (kpmpl_grn_key(official_grn_ref)) STORED;
CREATE UNIQUE INDEX uq_receiving_visits_grn_key_fy
    ON receiving_visits (official_grn_key, grn_fy)
    WHERE official_grn_key IS NOT NULL AND grn_duplicate_of IS NULL;
DELETE FROM _sqlx_migrations WHERE version = 20261209000001;
