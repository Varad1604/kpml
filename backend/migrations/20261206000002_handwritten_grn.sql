ALTER TABLE receiving_visits
    ADD COLUMN handwritten_grn_ref TEXT,
    ADD COLUMN handwritten_grn_date DATE,
    ADD CONSTRAINT receiving_handwritten_grn_has_number_and_date CHECK (
        (handwritten_grn_ref IS NULL AND handwritten_grn_date IS NULL)
        OR (handwritten_grn_ref IS NOT NULL AND BTRIM(handwritten_grn_ref) <> '' AND handwritten_grn_date IS NOT NULL)
    );
