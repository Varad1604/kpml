-- Export id, official_gate_entry_ref and gate_duplicate_of before rolling back
-- to retain the duplicate review report. Rollback does not remove any visit.
-- If an exact reference was reused after a void, resolve that policy conflict
-- before rollback. The old unique constraint cannot represent both records.
ALTER TABLE receiving_visits ADD CONSTRAINT receiving_visits_official_gate_entry_ref_key UNIQUE (official_gate_entry_ref);
DROP INDEX receiving_active_gate_entry_key_unique;
DROP INDEX receiving_active_dataman_gate_doc_unique;
ALTER TABLE receiving_visits DROP COLUMN gate_duplicate_of, DROP COLUMN voided_at;
DROP FUNCTION kpmpl_gate_entry_key(text);
