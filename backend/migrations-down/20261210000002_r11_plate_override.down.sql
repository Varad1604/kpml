-- Plate override audit and timeline events remain available after rollback.
ALTER TABLE receiving_visits
    DROP COLUMN plate_override_needs_review,
    DROP COLUMN plate_override;
