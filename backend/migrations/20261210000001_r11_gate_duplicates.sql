CREATE FUNCTION kpmpl_gate_entry_key(reference text) RETURNS text
LANGUAGE sql IMMUTABLE STRICT PARALLEL SAFE AS $$
    SELECT upper(regexp_replace(reference, '[[:space:]-]+', '', 'g'))
$$;

ALTER TABLE receiving_visits
    ADD COLUMN gate_duplicate_of uuid REFERENCES receiving_visits(id),
    ADD COLUMN voided_at timestamptz;

WITH ranked AS (
    SELECT id, first_value(id) OVER (
        PARTITION BY kpmpl_gate_entry_key(official_gate_entry_ref)
        ORDER BY created_at, id
    ) AS primary_id
    FROM receiving_visits
)
UPDATE receiving_visits AS visit
SET gate_duplicate_of = ranked.primary_id
FROM ranked
WHERE visit.id = ranked.id AND ranked.id <> ranked.primary_id;

-- The DataMan gate-out fields live on GateInOut. Its full DocId is the reference,
-- including the accounting year. Never use the repeating gate serial on its own.
CREATE UNIQUE INDEX receiving_active_dataman_gate_doc_unique
ON receiving_visits ((upper(btrim(official_gate_entry_ref))))
WHERE voided_at IS NULL AND gate_duplicate_of IS NULL
  AND upper(left(btrim(official_gate_entry_ref), 7)) = 'DHOGATE';

CREATE UNIQUE INDEX receiving_active_gate_entry_key_unique
ON receiving_visits (kpmpl_gate_entry_key(official_gate_entry_ref))
WHERE voided_at IS NULL AND gate_duplicate_of IS NULL;

ALTER TABLE receiving_visits DROP CONSTRAINT receiving_visits_official_gate_entry_ref_key;
