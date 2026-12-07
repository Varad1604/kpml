-- 0002_postgres_canonical.sql - KPMPL canonical PostgreSQL schema
-- Reconciles:
--   migrations/0001_baseline.sql (SQLite baseline, 15 tables)
--   crates/kpmpl-api/src/db.rs (embedded SQLite schema)
-- Version: 2.0
-- Created: 2026-11-27
-- Database: PostgreSQL 16+
--
-- Design decisions:
--   - UUID primary keys with gen_random_uuid() (PostgreSQL 18+ built-in)
--   - TIMESTAMPTZ for all timestamps (timezone-aware)
--   - BOOLEAN for true/false flags (instead of INTEGER 0/1)
--   - TEXT for JSON string columns (compatible with current handler code)
--   - REAL for decimal weights (preserves SQLite REAL semantics)
--   - BYTEA for document file binary content
--   - SERIAL for role/capability surrogate keys
--   - All tables use IF NOT EXISTS for idempotent re-application

-- ============================================================================
-- USERS AND AUTH
-- ============================================================================

-- Users table (reconciled: embedded schema columns take precedence;
-- baseline-only columns email/full_name/role_id retained as nullable)
CREATE TABLE IF NOT EXISTS users (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    username TEXT UNIQUE NOT NULL,
    password_hash TEXT NOT NULL,
    password_salt TEXT NOT NULL,
    display_name TEXT NOT NULL,
    email TEXT,
    full_name TEXT,
    roles_json TEXT NOT NULL DEFAULT '[]',
    synthetic BOOLEAN NOT NULL DEFAULT FALSE,
    active BOOLEAN NOT NULL DEFAULT TRUE,
    must_change_password BOOLEAN NOT NULL DEFAULT FALSE,
    role_id INTEGER,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

-- Roles table
CREATE TABLE IF NOT EXISTS roles (
    id SERIAL PRIMARY KEY,
    name TEXT UNIQUE NOT NULL,
    description TEXT
);

-- Capabilities table
CREATE TABLE IF NOT EXISTS capabilities (
    id SERIAL PRIMARY KEY,
    name TEXT UNIQUE NOT NULL,
    description TEXT
);

-- Role-capability junction table
CREATE TABLE IF NOT EXISTS role_capabilities (
    role_id INTEGER NOT NULL REFERENCES roles(id) ON DELETE CASCADE,
    capability_id INTEGER NOT NULL REFERENCES capabilities(id) ON DELETE CASCADE,
    PRIMARY KEY (role_id, capability_id)
);

-- Sessions table (reconciled: embedded token_hash + baseline ip_address/user_agent)
CREATE TABLE IF NOT EXISTS sessions (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    user_id UUID NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    token_hash TEXT NOT NULL,
    ip_address TEXT,
    user_agent TEXT,
    expires_at TIMESTAMPTZ NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

-- ============================================================================
-- RECEIVING VISIT
-- ============================================================================

-- Receiving visits table (reconciled: embedded schema columns take precedence;
-- matches handler queries in crates/kpmpl-api/src/handlers.rs)
CREATE TABLE IF NOT EXISTS receiving_visits (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    official_gate_entry_ref TEXT UNIQUE NOT NULL,
    vehicle_number TEXT NOT NULL,
    supplier_display_name TEXT NOT NULL,
    material_display_name TEXT NOT NULL,
    challan_ref TEXT,
    po_ref TEXT,
    arrived_at TIMESTAMPTZ,
    gross_weight_value TEXT,
    gross_weight_unit TEXT DEFAULT 'kg',
    tare_weight_value TEXT,
    tare_weight_unit TEXT DEFAULT 'kg',
    notes TEXT,
    qc_status TEXT NOT NULL DEFAULT 'pending',
    exit_status TEXT NOT NULL DEFAULT 'on_premises',
    grn_status TEXT NOT NULL DEFAULT 'not_recorded',
    official_grn_ref TEXT,
    physical_exit_at TIMESTAMPTZ,
    created_by TEXT NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    version INTEGER NOT NULL DEFAULT 1
);

-- Weighment table (from baseline schema; not yet used by handlers)
CREATE TABLE IF NOT EXISTS weighments (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    doc_id UUID NOT NULL REFERENCES receiving_visits(id) ON DELETE CASCADE,
    weigh_slip_no TEXT,
    weigh_date TIMESTAMPTZ,
    weigh_time TIMESTAMPTZ,
    org_in_weight REAL,
    out_weight REAL,
    actual_g_weight REAL,
    doc_g_weight REAL,
    tare_weight REAL,
    net_weight REAL,
    out_tare_weight REAL,
    out_net_weight REAL,
    instrument_id TEXT,
    photo_ref TEXT,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

-- ============================================================================
-- QC
-- ============================================================================

-- QC inspections (embedded schema; replaces baseline qc_decisions)
CREATE TABLE IF NOT EXISTS qc_inspections (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    visit_id UUID NOT NULL REFERENCES receiving_visits(id) ON DELETE CASCADE,
    qc_status TEXT NOT NULL DEFAULT 'pending',
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

-- QC revisions (embedded schema)
CREATE TABLE IF NOT EXISTS qc_revisions (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    inspection_id UUID NOT NULL REFERENCES qc_inspections(id) ON DELETE CASCADE,
    revision INTEGER NOT NULL,
    state TEXT NOT NULL,
    measurements_json TEXT NOT NULL DEFAULT '[]',
    remarks TEXT,
    revision_reason TEXT,
    recorded_by TEXT NOT NULL,
    recorded_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

-- QC reviews (embedded schema)
CREATE TABLE IF NOT EXISTS qc_reviews (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    inspection_id UUID NOT NULL REFERENCES qc_inspections(id) ON DELETE CASCADE,
    outcome TEXT NOT NULL,
    reason TEXT NOT NULL,
    recorded_by TEXT NOT NULL,
    recorded_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    for_revision INTEGER NOT NULL
);

-- ============================================================================
-- DOCUMENTS
-- ============================================================================

-- Document packages table (embedded schema; replaces baseline version)
CREATE TABLE IF NOT EXISTS document_packages (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    package_ref TEXT,
    visit_ids_json TEXT NOT NULL DEFAULT '[]',
    invoice_ref TEXT,
    supplier_display_name TEXT NOT NULL,
    status TEXT NOT NULL DEFAULT 'draft',
    checklist_version TEXT NOT NULL DEFAULT '1',
    submitted_by TEXT,
    submitted_at TIMESTAMPTZ,
    created_by TEXT NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    version INTEGER NOT NULL DEFAULT 1
);

-- Package items / checklist items (embedded schema)
CREATE TABLE IF NOT EXISTS package_items (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    package_id UUID NOT NULL REFERENCES document_packages(id) ON DELETE CASCADE,
    category TEXT NOT NULL,
    state TEXT NOT NULL DEFAULT 'missing',
    not_applicable_reason TEXT,
    ho_check TEXT NOT NULL DEFAULT 'unchecked',
    ho_note TEXT,
    UNIQUE (package_id, category)
);

-- Document files table (reconciled: embedded columns + baseline scan fields)
CREATE TABLE IF NOT EXISTS document_files (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    package_id UUID NOT NULL REFERENCES document_packages(id) ON DELETE CASCADE,
    category TEXT NOT NULL,
    name TEXT NOT NULL,
    file_path TEXT,
    size_bytes INTEGER NOT NULL,
    mime_type TEXT NOT NULL,
    file_type TEXT,
    uploaded_by TEXT NOT NULL,
    uploaded_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    synthetic BOOLEAN NOT NULL DEFAULT FALSE,
    content BYTEA,
    scan_status TEXT DEFAULT 'pending_scan',
    scan_result TEXT,
    deleted_at TIMESTAMPTZ,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

-- Checklist rows table (from baseline schema)
CREATE TABLE IF NOT EXISTS checklist_rows (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    package_id UUID NOT NULL REFERENCES document_packages(id) ON DELETE CASCADE,
    row_type TEXT NOT NULL,
    row_content TEXT,
    row_status TEXT DEFAULT 'pending',
    completed_at TIMESTAMPTZ,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

-- ============================================================================
-- ACCOUNTING
-- ============================================================================

-- Accounting cases table (from baseline schema)
CREATE TABLE IF NOT EXISTS accounting_cases (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    package_id UUID NOT NULL REFERENCES document_packages(id) ON DELETE CASCADE,
    status TEXT DEFAULT 'draft',
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

-- Accounting records table (from baseline schema)
CREATE TABLE IF NOT EXISTS accounting_records (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    case_id UUID NOT NULL REFERENCES accounting_cases(id) ON DELETE CASCADE,
    check_type TEXT NOT NULL,
    check_amount REAL NOT NULL,
    check_status TEXT DEFAULT 'pending',
    check_approved_by TEXT,
    approved_at TIMESTAMPTZ,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

-- ============================================================================
-- ERP MILESTONES / REMINDERS / CORRECTIONS / TIMELINE / REFERENCE / IDEMPOTENCY
-- ============================================================================

-- ERP milestones (embedded schema)
CREATE TABLE IF NOT EXISTS erp_milestones (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    package_id UUID NOT NULL REFERENCES document_packages(id) ON DELETE CASCADE,
    milestone_type TEXT NOT NULL,
    status TEXT NOT NULL DEFAULT 'pending',
    data_man_ref TEXT,
    erp_occurred_at TIMESTAMPTZ,
    note TEXT,
    confirmed_by TEXT,
    confirmed_at TIMESTAMPTZ,
    source TEXT NOT NULL DEFAULT 'manual_staff_confirmation',
    UNIQUE (package_id, milestone_type)
);

-- Reminders (embedded schema)
CREATE TABLE IF NOT EXISTS reminders (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    package_id UUID NOT NULL REFERENCES document_packages(id) ON DELETE CASCADE,
    recipient TEXT NOT NULL,
    note TEXT NOT NULL,
    sent_by TEXT NOT NULL,
    sent_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

-- Corrections (embedded schema)
CREATE TABLE IF NOT EXISTS corrections (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    package_id UUID NOT NULL REFERENCES document_packages(id) ON DELETE CASCADE,
    reason TEXT NOT NULL,
    categories_json TEXT NOT NULL DEFAULT '[]',
    requested_by TEXT NOT NULL,
    requested_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    resolved_at TIMESTAMPTZ,
    response_note TEXT
);

-- Timeline events (embedded schema)
CREATE TABLE IF NOT EXISTS timeline_events (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    visit_id UUID,
    package_id UUID,
    at TIMESTAMPTZ NOT NULL,
    actor TEXT NOT NULL,
    action TEXT NOT NULL,
    detail TEXT,
    source TEXT NOT NULL DEFAULT 'app',
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

-- Reference data (embedded schema)
CREATE TABLE IF NOT EXISTS reference_data (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    kind TEXT NOT NULL,
    value TEXT NOT NULL,
    UNIQUE (kind, value)
);

-- Idempotency records (reconciled: embedded adds response_status/response_body)
CREATE TABLE IF NOT EXISTS idempotency_records (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    user_id UUID,
    method TEXT NOT NULL,
    path TEXT NOT NULL,
    key TEXT NOT NULL,
    response_status INTEGER,
    response_body TEXT,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    UNIQUE (user_id, method, path, key)
);

-- ============================================================================
-- AUDIT
-- ============================================================================

-- Audit events table (reconciled: BIGSERIAL surrogate key from baseline)
CREATE TABLE IF NOT EXISTS audit_events (
    id BIGSERIAL PRIMARY KEY,
    event_type TEXT NOT NULL,
    user_id UUID,
    resource_type TEXT,
    resource_id TEXT,
    action TEXT NOT NULL,
    previous_state TEXT,
    new_state TEXT,
    ip_address TEXT,
    user_agent TEXT,
    request_id TEXT,
    prev_hash TEXT,
    row_hash TEXT,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

-- ============================================================================
-- INSERT DEFAULT DATA
-- ============================================================================

-- Insert default roles
INSERT INTO roles (name, description) VALUES
    ('gate', 'Gate staff'),
    ('gate_doc_authority', 'Gate document authority'),
    ('gate_doc', 'Gate document handler'),
    ('qc', 'Quality control operator'),
    ('ho', 'Head office'),
    ('accountant', 'Accountant'),
    ('admin', 'Administrator')
ON CONFLICT (name) DO NOTHING;

-- Insert default capabilities
INSERT INTO capabilities (name, description) VALUES
    ('CreateVisit', 'Create receiving visit'),
    ('ViewVisit', 'View receiving visit'),
    ('UpdateVisit', 'Update receiving visit'),
    ('DeleteVisit', 'Delete receiving visit'),
    ('CreateQcDecision', 'Create QC decision'),
    ('ViewQcDecision', 'View QC decision'),
    ('UpdateQcDecision', 'Update QC decision'),
    ('DeleteQcDecision', 'Delete QC decision'),
    ('CreateDocumentPackage', 'Create document package'),
    ('ViewDocumentPackage', 'View document package'),
    ('UpdateDocumentPackage', 'Update document package'),
    ('DeleteDocumentPackage', 'Delete document package'),
    ('UploadDocument', 'Upload document'),
    ('DownloadDocument', 'Download document'),
    ('DeleteDocument', 'Delete document'),
    ('CreateAccountingCase', 'Create accounting case'),
    ('ViewAccountingCase', 'View accounting case'),
    ('UpdateAccountingCase', 'Update accounting case'),
    ('DeleteAccountingCase', 'Delete accounting case'),
    ('RecordCheck', 'Record check'),
    ('ApproveCheck', 'Approve check'),
    ('RecordAmount', 'Record amount'),
    ('ApproveAmount', 'Approve amount'),
    ('PostBill', 'Post bill'),
    ('CreateUser', 'Create user'),
    ('ViewUser', 'View user'),
    ('UpdateUser', 'Update user'),
    ('DeleteUser', 'Delete user'),
    ('CreateRole', 'Create role'),
    ('ViewRole', 'View role'),
    ('UpdateRole', 'Update role'),
    ('DeleteRole', 'Delete role'),
    ('CreateCapability', 'Create capability'),
    ('ViewCapability', 'View capability'),
    ('UpdateCapability', 'Update capability'),
    ('DeleteCapability', 'Delete capability'),
    ('ViewReport', 'View report'),
    ('ExportReport', 'Export report')
ON CONFLICT (name) DO NOTHING;

-- Insert default role-capability mappings (gate role gets all capabilities)
INSERT INTO role_capabilities (role_id, capability_id)
SELECT r.id, c.id
FROM roles r
CROSS JOIN capabilities c
WHERE r.name = 'gate'
ON CONFLICT (role_id, capability_id) DO NOTHING;

-- ============================================================================
-- CREATE INDEXES
-- ============================================================================

CREATE INDEX IF NOT EXISTS idx_receiving_visits_official_gate_entry_ref ON receiving_visits(official_gate_entry_ref);
CREATE INDEX IF NOT EXISTS idx_receiving_visits_qc_status ON receiving_visits(qc_status);
CREATE INDEX IF NOT EXISTS idx_receiving_visits_exit_status ON receiving_visits(exit_status);
CREATE INDEX IF NOT EXISTS idx_receiving_visits_grn_status ON receiving_visits(grn_status);
CREATE INDEX IF NOT EXISTS idx_receiving_visits_created_at ON receiving_visits(created_at DESC);
CREATE INDEX IF NOT EXISTS idx_weighments_doc_id ON weighments(doc_id);
CREATE INDEX IF NOT EXISTS idx_qc_inspections_visit_id ON qc_inspections(visit_id);
CREATE INDEX IF NOT EXISTS idx_qc_inspections_qc_status ON qc_inspections(qc_status);
CREATE INDEX IF NOT EXISTS idx_qc_revisions_inspection_id ON qc_revisions(inspection_id);
CREATE INDEX IF NOT EXISTS idx_qc_reviews_inspection_id ON qc_reviews(inspection_id);
CREATE INDEX IF NOT EXISTS idx_document_packages_visit_ids ON document_packages(package_ref);
CREATE INDEX IF NOT EXISTS idx_document_packages_status ON document_packages(status);
CREATE INDEX IF NOT EXISTS idx_document_packages_created_at ON document_packages(created_at DESC);
CREATE INDEX IF NOT EXISTS idx_package_items_package_id ON package_items(package_id);
CREATE INDEX IF NOT EXISTS idx_document_files_package_id ON document_files(package_id);
CREATE INDEX IF NOT EXISTS idx_document_files_category ON document_files(category);
CREATE INDEX IF NOT EXISTS idx_document_files_scan_status ON document_files(scan_status);
CREATE INDEX IF NOT EXISTS idx_document_files_deleted_at ON document_files(deleted_at) WHERE deleted_at IS NOT NULL;
CREATE INDEX IF NOT EXISTS idx_checklist_rows_package_id ON checklist_rows(package_id);
CREATE INDEX IF NOT EXISTS idx_checklist_rows_status ON checklist_rows(row_status);
CREATE INDEX IF NOT EXISTS idx_accounting_cases_package_id ON accounting_cases(package_id);
CREATE INDEX IF NOT EXISTS idx_accounting_cases_status ON accounting_cases(status);
CREATE INDEX IF NOT EXISTS idx_accounting_records_case_id ON accounting_records(case_id);
CREATE INDEX IF NOT EXISTS idx_accounting_records_check_status ON accounting_records(check_status);
CREATE INDEX IF NOT EXISTS idx_audit_events_user_id ON audit_events(user_id);
CREATE INDEX IF NOT EXISTS idx_audit_events_resource_id ON audit_events(resource_id);
CREATE INDEX IF NOT EXISTS idx_audit_events_created_at ON audit_events(created_at DESC);
CREATE INDEX IF NOT EXISTS idx_sessions_user_id ON sessions(user_id);
CREATE INDEX IF NOT EXISTS idx_sessions_expires_at ON sessions(expires_at);
CREATE INDEX IF NOT EXISTS idx_idempotency_records_user_id_key ON idempotency_records(user_id, key);
CREATE INDEX IF NOT EXISTS idx_erp_milestones_package_id ON erp_milestones(package_id);
CREATE INDEX IF NOT EXISTS idx_erp_milestones_status ON erp_milestones(status);
CREATE INDEX IF NOT EXISTS idx_reminders_package_id ON reminders(package_id);
CREATE INDEX IF NOT EXISTS idx_corrections_package_id ON corrections(package_id);
CREATE INDEX IF NOT EXISTS idx_timeline_events_visit_id ON timeline_events(visit_id);
CREATE INDEX IF NOT EXISTS idx_timeline_events_package_id ON timeline_events(package_id);
CREATE INDEX IF NOT EXISTS idx_reference_data_kind_value ON reference_data(kind, value);

-- ============================================================================
-- SCHEMA VERSION MARKER
-- ============================================================================

CREATE TABLE IF NOT EXISTS schema_version (
    version INTEGER PRIMARY KEY,
    applied_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    description TEXT
);

INSERT INTO schema_version (version, description)
VALUES (2, 'Canonical PostgreSQL schema reconciling SQLite baseline and embedded schema')
ON CONFLICT (version) DO NOTHING;