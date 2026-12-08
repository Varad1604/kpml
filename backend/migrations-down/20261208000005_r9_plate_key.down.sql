-- Down / repair note for 20261208000005_r9_plate_key (Round 9 S7-1).
-- The display value vehicle_number is untouched; only the generated key and its indexes go.
-- The API of Round 9 needs this column: roll the executable back to v0.6.4 first.
DROP INDEX IF EXISTS idx_receiving_visits_vehicle_key_open;
DROP INDEX IF EXISTS idx_receiving_visits_vehicle_key;
ALTER TABLE receiving_visits DROP COLUMN IF EXISTS vehicle_number_key;
DROP FUNCTION IF EXISTS kpmpl_plate_key(text);
DELETE FROM data_review_flags WHERE rule = 'open_plate_duplicate';
DELETE FROM _sqlx_migrations WHERE version = 20261208000005;
