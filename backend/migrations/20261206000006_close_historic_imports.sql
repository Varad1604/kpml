-- R4-N3: ~24k historic trucks imported from DataMan still show as "on premises".
-- Close imported visits that arrived before a cutoff and were never touched in the app.
-- Cutoff: database setting kpmpl.n3_cutoff if present (set it BEFORE the API starts:
--   ALTER DATABASE <db> SET kpmpl.n3_cutoff = '2026-12-01T00:00:00+05:30';)
-- otherwise 1 Dec 2026 00:00 IST. Reversible: every closed id is kept in
-- r5_closed_imported_visits and migrations-down/20261206000006_*.down.sql reopens them.
CREATE TABLE IF NOT EXISTS r5_closed_imported_visits (
    visit_id UUID PRIMARY KEY REFERENCES receiving_visits(id) ON DELETE CASCADE,
    previous_exit_status TEXT NOT NULL,
    previous_version INTEGER NOT NULL,
    cutoff TIMESTAMPTZ NOT NULL,
    closed_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

WITH cutoff AS (
    SELECT COALESCE(NULLIF(current_setting('kpmpl.n3_cutoff', true), '')::timestamptz,
                    TIMESTAMPTZ '2026-12-01 00:00:00+05:30') AS at
), candidates AS (
    SELECT v.id, v.exit_status, v.version, c.at
    FROM receiving_visits v CROSS JOIN cutoff c
    WHERE v.created_by = 'erp_automation'
      AND v.exit_status = 'on_premises'
      AND COALESCE(v.arrived_at, v.created_at) < c.at
      AND v.qc_status = 'pending'
      AND v.grn_status = 'not_recorded'
      AND NULLIF(BTRIM(v.tare_weight_value), '') IS NULL
      AND v.official_grn_ref IS NULL
), saved AS (
    INSERT INTO r5_closed_imported_visits (visit_id, previous_exit_status, previous_version, cutoff)
    SELECT id, exit_status, version, at FROM candidates
    ON CONFLICT (visit_id) DO NOTHING
    RETURNING visit_id
)
UPDATE receiving_visits v
SET exit_status = 'exited', version = v.version + 1, updated_at = NOW()
FROM saved WHERE v.id = saved.visit_id;
