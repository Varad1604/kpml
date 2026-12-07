-- Replay the source gate entries once to backfill missing arrival times.
UPDATE erp_sync_state
SET last_cursor_value = NULL
WHERE table_name = 'GateInOut';
