-- Round 10 R9-1: handwritten GRN rules.
-- * handwritten_grn_key: the same comparison key as the official GRN (kpmpl_grn_key: A-Z and
--   0-9 only, O read as 0), so a handwritten slip number and an official GRN No. compare alike.
-- * grn_key_claims: one row per (GRN key, financial year) naming the truck that holds it,
--   whether as its official GRN or its handwritten GRN. Its primary key is the single
--   database-level guarantee that a GRN key is used by one truck per financial year across
--   BOTH kinds, also against races and against writers that bypass the API (DataMan sync,
--   direct SQL). A truck's own official GRN may equal its own handwritten GRN (same paper):
--   the truck then holds one claim. The table is maintained only by the trigger below.
--   Chosen over an advisory lock + check because a lock only protects code paths that take
--   it; the claims table also protects the DataMan sync and any direct UPDATE.
-- * handwritten_grn_duplicate_of: set (never deleted) on a handwritten GRN found in conflict;
--   such a GRN holds no claim. Rows already marked grn_duplicate_of hold no official claim.
-- * grn_replacement_*: an official GRN submitted over a handwritten GRN waits here for a
--   Document Authority's approval (one pending request per truck); grn_status is unchanged
--   until it is approved.
-- Existing conflicts are flagged in data_review_flags, nothing is deleted:
--   'handwritten_grn_duplicate_fy_r10': the oldest truck (created_at, id) keeps the key;
--   'handwritten_grn_invalid_r10': a stored handwritten GRN that breaks the new format rule or
--   the date window (arrival day IST .. today IST). Informational only.
-- Forward-only. Down/repair note: migrations-down/20261209000002_r10_handwritten_grn.down.sql

ALTER TABLE receiving_visits
    ADD COLUMN handwritten_grn_key TEXT GENERATED ALWAYS AS (kpmpl_grn_key(handwritten_grn_ref)) STORED,
    ADD COLUMN handwritten_grn_duplicate_of UUID REFERENCES receiving_visits(id),
    ADD COLUMN grn_replacement_ref TEXT,
    ADD COLUMN grn_replacement_reason TEXT,
    ADD COLUMN grn_replacement_requested_by TEXT,
    ADD COLUMN grn_replacement_requested_by_name TEXT,
    ADD COLUMN grn_replacement_requested_at TIMESTAMPTZ,
    ADD CONSTRAINT receiving_grn_replacement_complete CHECK (
        (grn_replacement_ref IS NULL AND grn_replacement_reason IS NULL
            AND grn_replacement_requested_by IS NULL AND grn_replacement_requested_at IS NULL)
        OR (grn_replacement_ref IS NOT NULL AND grn_replacement_reason IS NOT NULL
            AND grn_replacement_requested_by IS NOT NULL AND grn_replacement_requested_at IS NOT NULL)
    );

CREATE INDEX idx_receiving_visits_handwritten_grn_key_fy
    ON receiving_visits (handwritten_grn_key, grn_fy) WHERE handwritten_grn_key IS NOT NULL;

CREATE TABLE grn_key_claims (
    grn_key TEXT NOT NULL,
    grn_fy INTEGER NOT NULL,
    visit_id UUID NOT NULL REFERENCES receiving_visits(id) ON DELETE CASCADE,
    CONSTRAINT uq_grn_key_claims_key_fy PRIMARY KEY (grn_key, grn_fy)
);
CREATE INDEX idx_grn_key_claims_visit ON grn_key_claims (visit_id);

-- Existing conflicts between handwritten GRNs and other trucks' handwritten or official GRNs.
CREATE TEMP TABLE r10_grn_entries ON COMMIT DROP AS
WITH entries AS (
    SELECT id AS visit_id, official_grn_key AS grn_key, grn_fy, created_at, true AS official, false AS handwritten
    FROM receiving_visits
    WHERE official_grn_key IS NOT NULL AND grn_fy IS NOT NULL AND grn_duplicate_of IS NULL
    UNION ALL
    SELECT id, handwritten_grn_key, grn_fy, created_at, false, true
    FROM receiving_visits
    WHERE handwritten_grn_key IS NOT NULL AND grn_fy IS NOT NULL
), per_truck AS (
    SELECT visit_id, grn_key, grn_fy, min(created_at) AS created_at,
           bool_or(official) AS official, bool_or(handwritten) AS handwritten
    FROM entries GROUP BY visit_id, grn_key, grn_fy
)
SELECT p.*, first_value(visit_id) OVER w AS keep_id, row_number() OVER w AS rn
FROM per_truck p
WINDOW w AS (PARTITION BY grn_key, grn_fy ORDER BY created_at, visit_id);

UPDATE receiving_visits v SET handwritten_grn_duplicate_of = e.keep_id
FROM r10_grn_entries e
WHERE e.rn > 1 AND e.handwritten AND v.id = e.visit_id AND v.handwritten_grn_key = e.grn_key;

-- An official GRN that repeats an older truck's handwritten GRN (official-vs-official clashes
-- were already resolved by the unique index) is marked like any other official duplicate.
UPDATE receiving_visits v SET grn_duplicate_of = e.keep_id
FROM r10_grn_entries e
WHERE e.rn > 1 AND e.official AND v.id = e.visit_id AND v.official_grn_key = e.grn_key;

INSERT INTO data_review_flags (rule, visit_id, kept_visit_id, match_key, detail)
SELECT 'handwritten_grn_duplicate_fy_r10', e.visit_id, e.keep_id, e.grn_key || '|' || e.grn_fy,
       'GRN ' || coalesce(CASE WHEN e.handwritten THEN v.handwritten_grn_ref END, v.official_grn_ref)
       || ' on ' || v.vehicle_number || ' (Gate Entry No. ' || v.official_gate_entry_ref
       || ') matches a handwritten or official GRN of ' || k.vehicle_number || ' (Gate Entry No. ' || k.official_gate_entry_ref
       || ') in FY ' || e.grn_fy || '-' || lpad(((e.grn_fy + 1) % 100)::text, 2, '0')
       || '. Kept on the oldest truck; review this one.'
FROM r10_grn_entries e
JOIN receiving_visits v ON v.id = e.visit_id
JOIN receiving_visits k ON k.id = e.keep_id
WHERE e.rn > 1
ON CONFLICT (rule, visit_id) DO NOTHING;

-- Stored handwritten GRNs that break the Round 10 format rule or date window (review only).
INSERT INTO data_review_flags (rule, visit_id, match_key, detail)
SELECT 'handwritten_grn_invalid_r10', v.id, coalesce(v.handwritten_grn_key, ''),
       'Handwritten GRN ' || v.handwritten_grn_ref || ' dated ' || v.handwritten_grn_date || ' on ' || v.vehicle_number
       || ' (Gate Entry No. ' || v.official_gate_entry_ref || ') breaks the Round 10 rule: '
       || CASE WHEN NOT (btrim(v.handwritten_grn_ref) ~ '^[ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789][ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789./ -]*$'
                          AND char_length(btrim(v.handwritten_grn_ref)) BETWEEN 3 AND 20
                          AND position('  ' IN btrim(v.handwritten_grn_ref)) = 0
                          AND btrim(v.handwritten_grn_ref) ~ '[0123456789]')
               THEN 'format (3-20 characters: letters, digits, - / . and single spaces, at least one digit)'
               ELSE 'date outside arrival day to today (IST)' END
FROM receiving_visits v
WHERE v.handwritten_grn_ref IS NOT NULL
  AND (NOT (btrim(v.handwritten_grn_ref) ~ '^[ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789][ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789./ -]*$'
            AND char_length(btrim(v.handwritten_grn_ref)) BETWEEN 3 AND 20
            AND position('  ' IN btrim(v.handwritten_grn_ref)) = 0
            AND btrim(v.handwritten_grn_ref) ~ '[0123456789]')
       OR v.handwritten_grn_date < ((COALESCE(v.arrived_at, v.created_at) AT TIME ZONE 'UTC') + interval '330 minutes')::date
       OR v.handwritten_grn_date > ((now() AT TIME ZONE 'UTC') + interval '330 minutes')::date)
ON CONFLICT (rule, visit_id) DO NOTHING;

DO $$
DECLARE dup integer; bad integer;
BEGIN
    SELECT count(*) INTO dup FROM data_review_flags WHERE rule = 'handwritten_grn_duplicate_fy_r10' AND resolved_at IS NULL;
    SELECT count(*) INTO bad FROM data_review_flags WHERE rule = 'handwritten_grn_invalid_r10' AND resolved_at IS NULL;
    RAISE NOTICE 'R9-1 (Round 10): % truck(s) repeat a GRN across handwritten/official GRNs, % handwritten GRN(s) break the new rules; flagged in data_review_flags for review', dup, bad;
END $$;

CREATE OR REPLACE FUNCTION kpmpl_sync_grn_key_claims() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
    DELETE FROM grn_key_claims WHERE visit_id = NEW.id;
    IF NEW.grn_fy IS NOT NULL THEN
        INSERT INTO grn_key_claims (grn_key, grn_fy, visit_id)
        SELECT DISTINCT t.k, NEW.grn_fy, NEW.id
        FROM (VALUES
            (CASE WHEN NEW.grn_duplicate_of IS NULL THEN NEW.official_grn_key END),
            (CASE WHEN NEW.handwritten_grn_duplicate_of IS NULL THEN NEW.handwritten_grn_key END)
        ) AS t(k)
        WHERE t.k IS NOT NULL;
    END IF;
    RETURN NULL;
END $$;

INSERT INTO grn_key_claims (grn_key, grn_fy, visit_id)
SELECT DISTINCT t.k, v.grn_fy, v.id
FROM receiving_visits v
CROSS JOIN LATERAL (VALUES
    (CASE WHEN v.grn_duplicate_of IS NULL THEN v.official_grn_key END),
    (CASE WHEN v.handwritten_grn_duplicate_of IS NULL THEN v.handwritten_grn_key END)
) AS t(k)
WHERE t.k IS NOT NULL AND v.grn_fy IS NOT NULL;

CREATE TRIGGER trg_receiving_visits_grn_claims_insert
    AFTER INSERT ON receiving_visits
    FOR EACH ROW EXECUTE FUNCTION kpmpl_sync_grn_key_claims();
CREATE TRIGGER trg_receiving_visits_grn_claims_update
    AFTER UPDATE ON receiving_visits
    FOR EACH ROW
    WHEN (OLD.official_grn_key IS DISTINCT FROM NEW.official_grn_key
       OR OLD.handwritten_grn_key IS DISTINCT FROM NEW.handwritten_grn_key
       OR OLD.grn_fy IS DISTINCT FROM NEW.grn_fy
       OR OLD.grn_duplicate_of IS DISTINCT FROM NEW.grn_duplicate_of
       OR OLD.handwritten_grn_duplicate_of IS DISTINCT FROM NEW.handwritten_grn_duplicate_of)
    EXECUTE FUNCTION kpmpl_sync_grn_key_claims();
