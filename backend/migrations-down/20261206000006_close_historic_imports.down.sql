-- Reopen only the visits R4-N3 closed and nobody has changed since.
UPDATE receiving_visits v
SET exit_status = r.previous_exit_status, version = v.version + 1, updated_at = NOW()
FROM r5_closed_imported_visits r
WHERE v.id = r.visit_id AND v.exit_status = 'exited' AND v.physical_exit_at IS NULL
  AND v.version = r.previous_version + 1;
DROP TABLE IF EXISTS r5_closed_imported_visits;
DELETE FROM _sqlx_migrations WHERE version = 20261206000006;
