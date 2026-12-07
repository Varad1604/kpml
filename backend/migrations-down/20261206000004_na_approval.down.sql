DROP TRIGGER IF EXISTS trg_package_items_na_approval ON package_items;
DROP FUNCTION IF EXISTS package_items_na_approval_guard();
DROP INDEX IF EXISTS idx_package_items_na_pending;
ALTER TABLE package_items DROP CONSTRAINT IF EXISTS package_items_na_approval_check;
ALTER TABLE package_items DROP COLUMN IF EXISTS na_decision_note, DROP COLUMN IF EXISTS na_decided_at,
    DROP COLUMN IF EXISTS na_decided_by, DROP COLUMN IF EXISTS na_marked_by, DROP COLUMN IF EXISTS na_approval;
DELETE FROM _sqlx_migrations WHERE version = 20261206000004;
