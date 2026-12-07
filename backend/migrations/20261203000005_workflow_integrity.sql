ALTER TABLE qc_revisions
    ADD COLUMN recorded_by_user_id UUID REFERENCES users(id) ON DELETE SET NULL;

CREATE UNIQUE INDEX qc_inspections_one_per_visit ON qc_inspections (visit_id);
CREATE UNIQUE INDEX qc_revisions_one_per_number ON qc_revisions (inspection_id, revision);

CREATE TABLE package_visits (
    package_id UUID NOT NULL REFERENCES document_packages(id) ON DELETE CASCADE,
    visit_id UUID NOT NULL REFERENCES receiving_visits(id),
    PRIMARY KEY (package_id, visit_id),
    UNIQUE (visit_id)
);

LOCK TABLE document_packages IN SHARE ROW EXCLUSIVE MODE;

-- Backfill atomically. Invalid, missing, or multiply linked visit IDs must be
-- reconciled before applying this migration. No existing links are discarded.
INSERT INTO package_visits (package_id, visit_id)
SELECT p.id, link.visit_id::UUID
FROM document_packages p
CROSS JOIN LATERAL jsonb_array_elements_text(p.visit_ids_json::jsonb) link(visit_id);

CREATE FUNCTION sync_package_visits() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    DELETE FROM package_visits WHERE package_id = NEW.id;
    INSERT INTO package_visits (package_id, visit_id)
    SELECT NEW.id, link.visit_id::UUID
    FROM jsonb_array_elements_text(NEW.visit_ids_json::jsonb) link(visit_id);
    RETURN NEW;
END;
$$;

CREATE TRIGGER document_packages_sync_visits
AFTER INSERT OR UPDATE OF visit_ids_json ON document_packages
FOR EACH ROW EXECUTE FUNCTION sync_package_visits();
