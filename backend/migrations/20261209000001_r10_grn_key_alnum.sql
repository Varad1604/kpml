-- Round 10 R8-1: a GRN number is compared on its letters and digits only.
-- New key: ASCII letters upper-cased, everything that is not A-Z or 0-9 removed (dashes,
-- spaces, slashes, dots, underscores, any other punctuation, any non-ASCII character), then
-- the letter O mapped to the digit 0 everywhere (I and S are NOT mapped). NULL when empty.
-- kpmpl_grn_key mirrors kpmpl_domain::normalise::grn_key; change both together (the DB test
-- r10_grn_test.rs checks them against the same table, kpmpl_domain::normalise::GRN_KEY_TABLE).
--
-- A stored generated column is not recomputed when the function it calls is replaced, so
-- official_grn_key is dropped and re-added (same name, same expression): PostgreSQL then
-- computes it again for every row. The unique index is dropped with it and recreated.
-- Trucks whose GRNs only now look the same are flagged, never deleted: the oldest truck
-- (created_at, id) keeps its GRN, the others get grn_duplicate_of and a data_review_flags row
-- (rule 'grn_duplicate_fy_r10').
-- Forward-only. Down/repair note: migrations-down/20261209000001_r10_grn_key_alnum.down.sql

CREATE OR REPLACE FUNCTION kpmpl_grn_key(raw text) RETURNS text
LANGUAGE plpgsql IMMUTABLE PARALLEL SAFE AS $$
DECLARE
    key text;
BEGIN
    key := translate(coalesce(raw, ''), 'abcdefghijklmnopqrstuvwxyz', 'ABCDEFGHIJKLMNOPQRSTUVWXYZ');
    -- Explicit character list (not a range) so the result never depends on collation.
    key := regexp_replace(key, '[^ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789]', '', 'g');
    key := translate(key, 'O', '0');
    RETURN NULLIF(key, '');
END $$;

DROP INDEX IF EXISTS uq_receiving_visits_grn_key_fy;
ALTER TABLE receiving_visits DROP COLUMN IF EXISTS official_grn_key;
ALTER TABLE receiving_visits
    ADD COLUMN official_grn_key TEXT GENERATED ALWAYS AS (kpmpl_grn_key(official_grn_ref)) STORED;

-- Report and resolve GRNs that collide only under the new key. Rows already flagged by
-- Round 9 stay flagged and are left out of the ranking.
WITH ranked AS (
    SELECT id, official_grn_key, grn_fy, official_grn_ref, vehicle_number, official_gate_entry_ref,
           first_value(id) OVER w AS keep_id,
           row_number() OVER w AS rn
    FROM receiving_visits
    WHERE official_grn_key IS NOT NULL AND grn_duplicate_of IS NULL
    WINDOW w AS (PARTITION BY official_grn_key, grn_fy ORDER BY created_at, id)
), flagged AS (
    UPDATE receiving_visits v SET grn_duplicate_of = r.keep_id
    FROM ranked r
    WHERE v.id = r.id AND r.rn > 1
    RETURNING v.id, r.keep_id, r.official_grn_key, r.grn_fy, r.official_grn_ref, r.vehicle_number, r.official_gate_entry_ref
)
INSERT INTO data_review_flags (rule, visit_id, kept_visit_id, match_key, detail)
SELECT 'grn_duplicate_fy_r10', f.id, f.keep_id, f.official_grn_key || '|' || f.grn_fy,
       'GRN ' || f.official_grn_ref || ' on ' || f.vehicle_number || ' (Gate Entry No. ' || f.official_gate_entry_ref
       || ') matches a GRN already used in FY ' || f.grn_fy || '-' || lpad(((f.grn_fy + 1) % 100)::text, 2, '0')
       || ' when compared on letters and digits only (O read as 0). Kept on the oldest truck; review this one.'
FROM flagged f
ON CONFLICT (rule, visit_id) DO NOTHING;

DO $$
DECLARE n integer;
BEGIN
    SELECT count(*) INTO n FROM data_review_flags WHERE rule = 'grn_duplicate_fy_r10' AND resolved_at IS NULL;
    RAISE NOTICE 'R8-1 (Round 10): % truck(s) repeat an official GRN within a financial year under the letters-and-digits key; flagged in data_review_flags for review', n;
END $$;

CREATE UNIQUE INDEX uq_receiving_visits_grn_key_fy
    ON receiving_visits (official_grn_key, grn_fy)
    WHERE official_grn_key IS NOT NULL AND grn_duplicate_of IS NULL;
