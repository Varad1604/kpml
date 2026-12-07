-- 0004_erp_automation.sql - ERP automation engine tables
-- Version: 4.0
-- Created: 2026-11-30
-- Database: PostgreSQL 18+
--
-- Tables for the centralized ERP reconciliation engine:
--   erp_sync_state    - tracks last polled cursor per ERP table type
--   erp_sync_log      - audit log of sync operations
--   erp_reconciliation_queue - items needing manual reconciliation
--
-- All tables use IF NOT EXISTS for idempotent re-application.

-- ============================================================================
-- ERP SYNC STATE
-- ============================================================================

-- Tracks the last polled cursor for each ERP table type, enabling incremental
-- (bounded) polling so we never re-fetch already-processed rows.
CREATE TABLE IF NOT EXISTS erp_sync_state (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    table_name TEXT NOT NULL UNIQUE,
    last_cursor_value TEXT,        -- last doc_id or timestamp seen
    last_cursor_type TEXT NOT NULL DEFAULT 'timestamp', -- 'timestamp' | 'doc_id'
    records_synced INTEGER NOT NULL DEFAULT 0,
    last_sync_at TIMESTAMPTZ,
    last_sync_status TEXT NOT NULL DEFAULT 'pending', -- 'pending' | 'success' | 'failed'
    last_error TEXT,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

-- ============================================================================
-- ERP SYNC LOG
-- ============================================================================

-- Audit log of every sync operation. Append-only; never updated.
CREATE TABLE IF NOT EXISTS erp_sync_log (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    table_name TEXT NOT NULL,
    operation_type TEXT NOT NULL, -- 'poll' | 'reconcile' | 'manual_sync'
    records_found INTEGER NOT NULL DEFAULT 0,
    records_processed INTEGER NOT NULL DEFAULT 0,
    records_created INTEGER NOT NULL DEFAULT 0,
    records_updated INTEGER NOT NULL DEFAULT 0,
    records_skipped INTEGER NOT NULL DEFAULT 0,
    status TEXT NOT NULL, -- 'success' | 'partial' | 'failed'
    error_message TEXT,
    started_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    completed_at TIMESTAMPTZ,
    duration_ms INTEGER
);

-- ============================================================================
-- ERP RECONCILIATION QUEUE
-- ============================================================================

-- Items detected during sync that need manual staff review / reconciliation.
-- E.g., a GateInOut entry whose supplier or material doesn't match any known
-- reference data, or a weight discrepancy between ERP and local weighment.
CREATE TABLE IF NOT EXISTS erp_reconciliation_queue (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    table_name TEXT NOT NULL, -- 'GateInOut' | 'PChallan' | 'PurBill' | etc.
    erp_ref TEXT NOT NULL,    -- ERP doc_id / bill_ref / etc.
    local_ref TEXT,           -- matching local record ref, if any
    discrepancy_type TEXT NOT NULL, -- 'unmatched_supplier' | 'unmatched_material' | 'weight_mismatch' | 'duplicate_visit' | 'missing_po' | 'missing_challan'
    discrepancy_detail TEXT NOT NULL,
    status TEXT NOT NULL DEFAULT 'open', -- 'open' | 'resolved' | 'dismissed'
    resolved_at TIMESTAMPTZ,
    resolved_by TEXT,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

-- ============================================================================
-- INDEXES
-- ============================================================================

CREATE INDEX IF NOT EXISTS idx_erp_sync_state_table_name ON erp_sync_state(table_name);
CREATE INDEX IF NOT EXISTS idx_erp_sync_log_table_name ON erp_sync_log(table_name);
CREATE INDEX IF NOT EXISTS idx_erp_sync_log_started_at ON erp_sync_log(started_at DESC);
CREATE INDEX IF NOT EXISTS idx_erp_reconciliation_queue_status ON erp_reconciliation_queue(status);
CREATE INDEX IF NOT EXISTS idx_erp_reconciliation_queue_table_name ON erp_reconciliation_queue(table_name);
CREATE INDEX IF NOT EXISTS idx_erp_reconciliation_queue_created_at ON erp_reconciliation_queue(created_at DESC);

-- ============================================================================
-- SCHEMA VERSION MARKER
-- ============================================================================

CREATE TABLE IF NOT EXISTS schema_version (
    version INTEGER PRIMARY KEY,
    applied_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    description TEXT
);

INSERT INTO schema_version (version, description)
VALUES (4, 'ERP automation engine: sync state, sync log, reconciliation queue')
ON CONFLICT (version) DO NOTHING;
