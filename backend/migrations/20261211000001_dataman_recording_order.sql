-- DataMan work may be completed before staff enter the same visit in KPMPL.
-- An early source GRN is information, and does not require a separate approval.
ALTER TABLE receiving_grn_exceptions
    DROP CONSTRAINT IF EXISTS receiving_grn_exceptions_state_check;
ALTER TABLE receiving_grn_exceptions
    ADD CONSTRAINT receiving_grn_exceptions_state_check
    CHECK (state IN ('pending', 'deferred', 'held', 'void', 'source_recorded'));
ALTER TABLE receiving_grn_exceptions ALTER COLUMN state SET DEFAULT 'source_recorded';

UPDATE receiving_grn_exceptions SET state = 'source_recorded'
WHERE state IN ('pending', 'deferred');

CREATE OR REPLACE FUNCTION kpmpl_grn_exception_blocks(visit uuid, reference text) RETURNS boolean
LANGUAGE sql STABLE PARALLEL SAFE AS $$
    SELECT EXISTS (
        SELECT 1 FROM receiving_grn_exceptions e
        WHERE e.visit_id = visit AND e.state = 'void'
          AND e.grn_key = kpmpl_grn_key(reference)
    )
$$;
