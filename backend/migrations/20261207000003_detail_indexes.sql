CREATE INDEX idx_qc_reviews_inspection_recorded_at
    ON qc_reviews (inspection_id, recorded_at);
CREATE INDEX idx_document_files_active_package_category
    ON document_files (package_id, category) WHERE deleted_at IS NULL;
