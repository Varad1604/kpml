-- Rollback for 20261206000003_force_password_change.sql
-- Restores the flag only for users the migration forced and who have not changed since.
UPDATE users u SET must_change_password = f.previous_must_change, updated_at = NOW()
FROM r5_forced_password_change f
WHERE u.id = f.user_id AND u.password_changed_at IS NULL;
DROP TABLE IF EXISTS r5_forced_password_change;
ALTER TABLE users DROP COLUMN IF EXISTS password_changed_at;
DELETE FROM _sqlx_migrations WHERE version = 20261206000003;
