-- SELECT-only report, including the original 109-candidate criteria.
WITH visits AS (
    SELECT v.*, latest.outcome AS latest_qc_outcome,
           row_number() OVER (
               PARTITION BY upper(regexp_replace(v.official_gate_entry_ref,'[[:space:]-]+','','g'))
               ORDER BY v.created_at,v.id
           ) AS gate_rank
    FROM receiving_visits v
    LEFT JOIN LATERAL (
        SELECT qr.outcome FROM qc_reviews qr JOIN qc_inspections qi ON qi.id=qr.inspection_id
        WHERE qi.visit_id=v.id ORDER BY qr.recorded_at DESC,qr.id DESC LIMIT 1
    ) latest ON true
), refs AS (
    SELECT v.id,v.qc_status,v.exit_status,kpmpl_grn_key(ref.value) AS grn_key,
           (COALESCE(v.arrived_at,v.created_at) AT TIME ZONE 'Asia/Kolkata')::date AS arrival_ist,
           CASE WHEN ref.kind='handwritten' OR EXISTS (
                    SELECT 1 FROM timeline_events t WHERE t.visit_id=v.id AND t.source='app'
                    AND t.action IN ('grn_recorded','handwritten_grn_recorded')
                ) THEN 'manual evidence'
                WHEN v.created_by='erp_automation' THEN 'DataMan sync inferred'
                ELSE 'unknown source' END AS grn_source,
           CASE WHEN kpmpl_grn_key(ref.value) IS NULL OR v.gate_rank<>1
                     OR v.exit_status<>'on_premises' OR v.physical_exit_at IS NOT NULL
                     OR COALESCE(v.latest_qc_outcome,'') IN ('accepted','accepted_with_deduction') THEN 'excluded'
                WHEN (COALESCE(v.arrived_at,v.created_at) AT TIME ZONE 'Asia/Kolkata')::date
                     >= (CURRENT_TIMESTAMP AT TIME ZONE 'Asia/Kolkata')::date-2 THEN 'current'
                ELSE 'older' END AS proposed_queue
    FROM visits v
    CROSS JOIN LATERAL (VALUES ('official',v.official_grn_ref),('handwritten',v.handwritten_grn_ref)) ref(kind,value)
    WHERE v.qc_status NOT IN ('accepted','accepted_with_deduction')
      AND NULLIF(BTRIM(ref.value),'') IS NOT NULL
)
SELECT arrival_ist,qc_status,exit_status,grn_source,proposed_queue,
       count(DISTINCT id) AS visits,count(DISTINCT (id,grn_key)) AS references
FROM refs GROUP BY arrival_ist,qc_status,exit_status,grn_source,proposed_queue
ORDER BY arrival_ist,qc_status,exit_status,grn_source,proposed_queue;
