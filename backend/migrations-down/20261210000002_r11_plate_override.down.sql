-- Plate override audit and timeline events remain available after rollback.
ALTER TABLE receiving_visits
    DROP CONSTRAINT receiving_plate_distinct_checker,
    DROP COLUMN plate_override_approved_by,
    DROP COLUMN plate_override_requested_by,
    DROP COLUMN plate_override_needs_review,
    DROP COLUMN plate_override;
