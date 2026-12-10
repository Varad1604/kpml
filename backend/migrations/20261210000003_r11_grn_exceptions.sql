CREATE TABLE receiving_grn_exceptions (
    visit_id uuid NOT NULL REFERENCES receiving_visits(id),
    grn_key text NOT NULL,
    grn_ref text NOT NULL,
    state text NOT NULL DEFAULT 'pending' CHECK (state IN ('pending', 'deferred', 'held', 'void')),
    detected_at timestamptz NOT NULL DEFAULT now(),
    resolved_by text,
    resolved_at timestamptz,
    reason text,
    PRIMARY KEY (visit_id, grn_key)
);

-- Keep older unresolved visits reviewable without putting them in the day-one queue.
INSERT INTO receiving_grn_exceptions (visit_id, grn_key, grn_ref, state)
SELECT visit.id, kpmpl_grn_key(ref.value), ref.value,
    CASE WHEN (COALESCE(visit.arrived_at, visit.created_at) AT TIME ZONE 'Asia/Kolkata')::date
              >= (CURRENT_TIMESTAMP AT TIME ZONE 'Asia/Kolkata')::date - 2
         THEN 'pending' ELSE 'deferred' END
FROM receiving_visits visit
CROSS JOIN LATERAL (VALUES (visit.official_grn_ref), (visit.handwritten_grn_ref)) ref(value)
LEFT JOIN LATERAL (
    SELECT review.outcome
    FROM qc_reviews review JOIN qc_inspections inspection ON inspection.id = review.inspection_id
    WHERE inspection.visit_id = visit.id ORDER BY review.recorded_at DESC, review.id DESC LIMIT 1
) latest ON true
WHERE visit.qc_status NOT IN ('accepted', 'accepted_with_deduction')
  AND COALESCE(latest.outcome, '') NOT IN ('accepted', 'accepted_with_deduction')
  AND visit.exit_status = 'on_premises' AND visit.physical_exit_at IS NULL
  AND visit.voided_at IS NULL AND visit.gate_duplicate_of IS NULL
  AND kpmpl_grn_key(ref.value) IS NOT NULL
ON CONFLICT DO NOTHING;

CREATE FUNCTION kpmpl_grn_exception_blocks(visit uuid, reference text) RETURNS boolean
LANGUAGE sql STABLE PARALLEL SAFE AS $$
    SELECT EXISTS (
        SELECT 1 FROM receiving_grn_exceptions e WHERE e.visit_id = visit
        AND (e.state IN ('pending','deferred') OR (e.state = 'void' AND e.grn_key = kpmpl_grn_key(reference)))
    )
$$;

CREATE FUNCTION kpmpl_guard_receiving_grn() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE
    official_changed boolean;
    handwritten_changed boolean;
BEGIN
    official_changed := NEW.official_grn_ref IS NOT NULL;
    handwritten_changed := NEW.handwritten_grn_ref IS NOT NULL;
    IF TG_OP = 'UPDATE' THEN
        official_changed := official_changed AND
            (NEW.official_grn_ref IS DISTINCT FROM OLD.official_grn_ref
             OR (NEW.grn_status = 'reference_recorded' AND OLD.grn_status <> 'reference_recorded'));
        handwritten_changed := handwritten_changed AND NEW.handwritten_grn_ref IS DISTINCT FROM OLD.handwritten_grn_ref;
    END IF;
    IF official_changed OR handwritten_changed THEN
        IF NEW.qc_status NOT IN ('accepted', 'accepted_with_deduction') THEN
            RAISE EXCEPTION 'QC_NOT_ACCEPTED' USING ERRCODE = '23514';
        END IF;
        IF (official_changed AND kpmpl_grn_exception_blocks(NEW.id, NEW.official_grn_ref))
            OR (handwritten_changed AND kpmpl_grn_exception_blocks(NEW.id, NEW.handwritten_grn_ref)) THEN
            RAISE EXCEPTION 'GRN_EXCEPTION_BLOCKED' USING ERRCODE = '23514';
        END IF;
    END IF;
    RETURN NEW;
END
$$;

CREATE TRIGGER receiving_grn_qc_guard
BEFORE INSERT OR UPDATE OF official_grn_ref, handwritten_grn_ref, grn_status ON receiving_visits
FOR EACH ROW EXECUTE FUNCTION kpmpl_guard_receiving_grn();
