ALTER TABLE receiving_visits
    ADD COLUMN plate_override boolean NOT NULL DEFAULT false,
    ADD COLUMN plate_override_needs_review boolean NOT NULL DEFAULT false,
    ADD COLUMN plate_override_requested_by text,
    ADD COLUMN plate_override_approved_by text,
    ADD CONSTRAINT receiving_plate_distinct_checker CHECK (
        plate_override_approved_by IS NULL OR
        (plate_override_requested_by IS NOT NULL AND plate_override_approved_by <> plate_override_requested_by)
    );
