-- Round 9 S7-1: every vehicle number keeps its display value (vehicle_number) and gets a
-- normalised comparison key used for search and for the one-open-visit-per-plate rule.
-- kpmpl_plate_key mirrors kpmpl_domain::normalise::plate_key; change both together.
-- Forward-only. Down/repair note: migrations-down/20261208000005_r9_plate_key.down.sql

CREATE OR REPLACE FUNCTION kpmpl_plate_key(raw text) RETURNS text
LANGUAGE plpgsql IMMUTABLE PARALLEL SAFE AS $$
DECLARE
    c text;
    rest text;
    district text;
    num text;
    series text;
BEGIN
    c := translate(coalesce(raw, ''), 'abcdefghijklmnopqrstuvwxyz', 'ABCDEFGHIJKLMNOPQRSTUVWXYZ');
    c := regexp_replace(c, '[^A-Z0-9]', '', 'g');
    -- Bharat series: YY BH NNNN L[L]
    IF c ~ '^[0-9OI]{2}BH[0-9OI]{4}[A-Z]{1,2}$' THEN
        RETURN translate(substr(c, 1, 2), 'OI', '01') || 'BH' || translate(substr(c, 5, 4), 'OI', '01') || substr(c, 9);
    END IF;
    -- Standard: SS DD [LLL] NNNN
    IF c !~ '^[A-Z]{2}' THEN RETURN c; END IF;
    rest := substr(c, 3);
    district := substring(rest FROM '^[0-9OI]{1,2}');
    IF district IS NULL THEN RETURN c; END IF;
    rest := substr(rest, length(district) + 1);
    num := substring(rest FROM '[0-9OI]{1,4}$');
    IF num IS NULL THEN RETURN c; END IF;
    series := substr(rest, 1, length(rest) - length(num));
    IF series !~ '^[A-Z]{0,3}$' THEN RETURN c; END IF;
    RETURN substr(c, 1, 2) || translate(district, 'OI', '01') || series || translate(num, 'OI', '01');
END $$;

ALTER TABLE receiving_visits
    ADD COLUMN IF NOT EXISTS vehicle_number_key TEXT
        GENERATED ALWAYS AS (kpmpl_plate_key(vehicle_number)) STORED;

CREATE INDEX IF NOT EXISTS idx_receiving_visits_vehicle_key ON receiving_visits (vehicle_number_key);
CREATE INDEX IF NOT EXISTS idx_receiving_visits_vehicle_key_open
    ON receiving_visits (vehicle_number_key) WHERE exit_status = 'on_premises';

-- Report existing open visits that share a plate. Nothing is changed or closed: the oldest
-- stays as is, the others are listed for review.
WITH ranked AS (
    SELECT id, vehicle_number, vehicle_number_key, official_gate_entry_ref,
           first_value(id) OVER w AS keep_id, row_number() OVER w AS rn
    FROM receiving_visits
    WHERE exit_status = 'on_premises' AND vehicle_number_key <> ''
    WINDOW w AS (PARTITION BY vehicle_number_key ORDER BY COALESCE(arrived_at, created_at), created_at, id)
)
INSERT INTO data_review_flags (rule, visit_id, kept_visit_id, match_key, detail)
SELECT 'open_plate_duplicate', id, keep_id, vehicle_number_key,
       'Vehicle ' || vehicle_number || ' (Gate Entry No. ' || official_gate_entry_ref
       || ') was already open on the premises under another visit when Round 9 was installed. Review it.'
FROM ranked WHERE rn > 1
ON CONFLICT (rule, visit_id) DO NOTHING;

DO $$
DECLARE n integer;
BEGIN
    SELECT count(*) INTO n FROM data_review_flags WHERE rule = 'open_plate_duplicate' AND resolved_at IS NULL;
    RAISE NOTICE 'S7-1: % open visit(s) share a vehicle number with an older open visit; listed in data_review_flags', n;
END $$;
