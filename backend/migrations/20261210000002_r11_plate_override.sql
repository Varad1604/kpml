ALTER TABLE receiving_visits
    ADD COLUMN plate_override boolean NOT NULL DEFAULT false,
    ADD COLUMN plate_override_needs_review boolean NOT NULL DEFAULT false;
