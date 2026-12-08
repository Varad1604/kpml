-- Round 9 R8-1: an official GRN number is unique per financial year (April-March, IST),
-- compared case-insensitively after trimming and collapsing whitespace.
-- The functions mirror kpmpl_domain::normalise::{grn_key, financial_year}; change both together.
-- Forward-only. Down/repair note: migrations-down/20261208000004_r9_grn_unique_per_fy.down.sql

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

CREATE OR REPLACE FUNCTION kpmpl_financial_year(at timestamptz) RETURNS integer
LANGUAGE plpgsql IMMUTABLE PARALLEL SAFE AS $$
DECLARE
    ist timestamp;
BEGIN
    IF at IS NULL THEN RETURN NULL; END IF;
    ist := (at AT TIME ZONE 'UTC') + interval '330 minutes';
    RETURN CASE WHEN extract(month FROM ist) >= 4 THEN extract(year FROM ist)::int
                ELSE extract(year FROM ist)::int - 1 END;
END $$;

-- Rows the Round 9 rules found in conflict. Nothing is deleted: the oldest row keeps the
-- value, later rows are listed here (and, for GRNs, marked grn_duplicate_of) for review.
CREATE TABLE IF NOT EXISTS data_review_flags (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    rule TEXT NOT NULL,
    visit_id UUID NOT NULL REFERENCES receiving_visits(id) ON DELETE CASCADE,
    kept_visit_id UUID REFERENCES receiving_visits(id) ON DELETE SET NULL,
    match_key TEXT NOT NULL,
    detail TEXT,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    resolved_at TIMESTAMPTZ,
    resolved_by TEXT,
    UNIQUE (rule, visit_id)
);

ALTER TABLE receiving_visits
    ADD COLUMN IF NOT EXISTS official_grn_key TEXT
        GENERATED ALWAYS AS (kpmpl_grn_key(official_grn_ref)) STORED,
    ADD COLUMN IF NOT EXISTS grn_fy INTEGER
        GENERATED ALWAYS AS (kpmpl_financial_year(COALESCE(arrived_at, created_at))) STORED,
    ADD COLUMN IF NOT EXISTS grn_duplicate_of UUID REFERENCES receiving_visits(id);

-- Report and resolve existing duplicates: keep the oldest truck, flag the rest.
WITH ranked AS (
    SELECT id, official_grn_key, grn_fy, official_grn_ref, vehicle_number, official_gate_entry_ref,
           first_value(id) OVER w AS keep_id,
           row_number() OVER w AS rn
    FROM receiving_visits
    WHERE official_grn_key IS NOT NULL
    WINDOW w AS (PARTITION BY official_grn_key, grn_fy ORDER BY created_at, id)
), flagged AS (
    UPDATE receiving_visits v SET grn_duplicate_of = r.keep_id
    FROM ranked r
    WHERE v.id = r.id AND r.rn > 1
    RETURNING v.id, r.keep_id, r.official_grn_key, r.grn_fy, r.official_grn_ref, r.vehicle_number, r.official_gate_entry_ref
)
INSERT INTO data_review_flags (rule, visit_id, kept_visit_id, match_key, detail)
SELECT 'grn_duplicate_fy', f.id, f.keep_id, f.official_grn_key || '|' || f.grn_fy,
       'GRN ' || f.official_grn_ref || ' on ' || f.vehicle_number || ' (Gate Entry No. ' || f.official_gate_entry_ref
       || ') repeats a GRN already used in FY ' || f.grn_fy || '-' || lpad(((f.grn_fy + 1) % 100)::text, 2, '0')
       || '. Kept on the oldest truck; review this one.'
FROM flagged f
ON CONFLICT (rule, visit_id) DO NOTHING;

DO $$
DECLARE n integer;
BEGIN
    SELECT count(*) INTO n FROM data_review_flags WHERE rule = 'grn_duplicate_fy' AND resolved_at IS NULL;
    RAISE NOTICE 'R8-1: % truck(s) repeat an official GRN within a financial year; flagged in data_review_flags for review', n;
END $$;

CREATE UNIQUE INDEX IF NOT EXISTS uq_receiving_visits_grn_key_fy
    ON receiving_visits (official_grn_key, grn_fy)
    WHERE official_grn_key IS NOT NULL AND grn_duplicate_of IS NULL;
