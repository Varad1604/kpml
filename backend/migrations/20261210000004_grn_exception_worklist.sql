-- One unresolved exception per truck. Resolve its displayed reference to
-- surface the next unresolved reference, if there is one.
CREATE VIEW grn_qc_exception_worklist AS
SELECT DISTINCT ON (e.visit_id)
    e.visit_id, e.grn_ref, e.detected_at,
    (e.detected_at AT TIME ZONE 'Asia/Kolkata')::date
        < (CURRENT_TIMESTAMP AT TIME ZONE 'Asia/Kolkata')::date - 2 AS older
FROM receiving_grn_exceptions e
JOIN receiving_visits v ON v.id = e.visit_id
WHERE e.state IN ('pending', 'deferred')
  AND v.voided_at IS NULL AND v.gate_duplicate_of IS NULL
ORDER BY e.visit_id, e.detected_at DESC, e.grn_key;
