-- Export receiving_grn_exceptions before rollback to preserve the resolution
-- records. The original visit references and timeline entries are retained.
DROP TRIGGER receiving_grn_qc_guard ON receiving_visits;
DROP FUNCTION kpmpl_guard_receiving_grn();
DROP FUNCTION kpmpl_grn_exception_blocks(uuid, text);
-- Preserve the exception data for audit on rollback.
ALTER TABLE receiving_grn_exceptions RENAME TO receiving_grn_exceptions_archive;
