//! ERP automation engine — centralized reconciliation against DataMan (SQL Server 2016).
//!
//! Runs as a Tokio background task that polls DataMan incrementally (cursor-based),
//! detects new/changed ERP records, populates receiving_visits, associates POs/GRNs/vouchers,
//! and writes discrepancies to erp_reconciliation_queue for manual review.
//!
//! All DataMan access is strictly read-only (SELECT only).

use crate::erp::{dataman_local_time, ErpError, ErpRepo};
use crate::types::*;
use chrono::{DateTime, Utc};
use sqlx::PgPool;
use std::time::Instant;
use tokio::sync::broadcast;
use tokio::time::Duration;
use tracing::{error, info};
use uuid::Uuid;

/// Time between sync sweeps. Screens read DataMan live; the sync only keeps the list pages
/// current, and every sweep is work for DataMan.
const DEFAULT_POLL_INTERVAL_SECS: u64 = 120;

/// Light sweeps between two refreshes of the trucks' DataMan fields (weights, PO, GRN).
const ENRICH_EVERY_LIGHT_SWEEPS: u8 = 2;

/// Wait after a sweep that failed: DataMan is slow or the link is bad, and repeating the
/// heavy reads a minute later only makes it slower.
const FAILURE_BACKOFF_SECS: u64 = 300;

/// Time one table read may take. Past it the read is abandoned (its connection closes, so
/// SQL Server cancels it) and counts as a failure.
const TABLE_READ_LIMIT: Duration = Duration::from_secs(45);

/// How often every table is read in full and 120 days of truck fields are refreshed.
/// The sweeps in between only follow the gate register and truck fields of the last
/// [`RECENT_DAYS`] days: reading seven whole tables every minute kept DataMan so busy that
/// the screens' own lookups timed out.
const FULL_SWEEP_EVERY: Duration = Duration::from_secs(900);
const RECENT_DAYS: u16 = 7;
const FULL_HISTORY_DAYS: u16 = 120;

/// Default connect/query timeout: 3 seconds (matches ErpRepo).
#[allow(dead_code)]
const DEFAULT_TIMEOUT_SECS: u64 = 3;

/// ERP tables polled in order, each with a cursor type and cursor column.
const ERP_TABLES: &[ErpPollTable] = &[
    ErpPollTable {
        table_name: "GateInOut",
        cursor_type: "timestamp",
        cursor_column: "entry_time",
        id_column: "doc_id",
    },
    ErpPollTable {
        table_name: "POrd",
        cursor_type: "timestamp",
        cursor_column: "date",
        id_column: "doc_id",
    },
    ErpPollTable {
        table_name: "PChallan",
        cursor_type: "timestamp",
        cursor_column: "date",
        id_column: "doc_id",
    },
    ErpPollTable {
        table_name: "PurBill",
        cursor_type: "timestamp",
        cursor_column: "date",
        id_column: "doc_id",
    },
    ErpPollTable {
        table_name: "ItemMast",
        cursor_type: "doc_id",
        cursor_column: "item_code",
        id_column: "item_code",
    },
];

#[allow(dead_code)]
struct ErpPollTable {
    table_name: &'static str,
    cursor_type: &'static str,
    cursor_column: &'static str,
    id_column: &'static str,
}

/// Sync result for one ERP table polled.
struct SyncResult {
    table_name: String,
    records_found: i32,
    records_processed: i32,
    records_created: i32,
    records_updated: i32,
    records_skipped: i32,
    status: String, // 'success' | 'partial' | 'failed'
    error_message: Option<String>,
    new_cursor: Option<String>,
}

/// Automation engine state shared between the background task and API handlers.
#[derive(Clone)]
pub struct ErpAutomation {
    pub pool: PgPool,
    pub erp: Option<ErpRepo>,
    pub poll_interval_secs: u64,
    /// Broadcast channel to signal a manual sync on demand.
    pub manual_sync_tx: broadcast::Sender<()>,
}

/// Start the background ERP automation task.
/// Returns a handle so API handlers can trigger manual syncs.
pub async fn start(pool: PgPool, erp: Option<ErpRepo>) -> ErpAutomation {
    let (manual_sync_tx, _rx) = broadcast::channel(16);

    let engine = ErpAutomation {
        pool: pool.clone(),
        erp,
        poll_interval_secs: DEFAULT_POLL_INTERVAL_SECS,
        manual_sync_tx: manual_sync_tx.clone(),
    };

    let engine_clone = engine.clone();
    tokio::spawn(async move {
        engine_clone.run_loop().await;
    });

    info!("ERP automation engine started (background task)");
    engine
}

/// ERP DTOs as JSON rows, for uniform row processing.
fn rows_as_values<T: serde::Serialize>(
    rows: Result<Vec<T>, ErpError>,
    name: &str,
) -> Result<Vec<serde_json::Value>, String> {
    rows.map(|rows| {
        rows.into_iter()
            .filter_map(|r| serde_json::to_value(r).ok())
            .collect()
    })
    .map_err(|e| format!("{name} query failed: {e}"))
}

impl ErpAutomation {
    /// Main polling loop. Most sweeps are light (gate register and truck fields of the last
    /// few days); every [`FULL_SWEEP_EVERY`] one sweep reads every table in full. A manual
    /// sync request always runs a full sweep and wakes the loop immediately.
    async fn run_loop(&self) {
        // Do an immediate first sync so new deployments get current data quickly. It is a
        // light one: the heavy reads follow later, and do not compete with people signing in.
        let mut last_full = Instant::now();
        let mut manual_rx = self.manual_sync_tx.subscribe();
        // Truck fields (weights, PO, GRN) are refreshed on every other light sweep; the gate
        // register itself is followed on each one. Screens read DataMan live anyway, so this
        // only sets how fresh the list pages are.
        let mut light_sweeps_since_enrich = ENRICH_EVERY_LIGHT_SWEEPS;
        loop {
            let full = last_full.elapsed() >= FULL_SWEEP_EVERY;
            let enrich = full || light_sweeps_since_enrich >= ENRICH_EVERY_LIGHT_SWEEPS;
            if full {
                info!("Full DataMan sweep");
                last_full = Instant::now();
            }
            light_sweeps_since_enrich = if enrich {
                0
            } else {
                light_sweeps_since_enrich + 1
            };
            let ok = self.run_sync_cycle(full, enrich).await;
            let wait = Duration::from_secs(if ok {
                self.poll_interval_secs
            } else {
                FAILURE_BACKOFF_SECS
            });
            tokio::select! {
                _ = tokio::time::sleep(wait) => {}
                _ = manual_rx.recv() => {
                    info!("Manual ERP sync triggered");
                    let manual_ok = self.run_sync_cycle(true, true).await;
                    let manual_wait = if manual_ok {
                        self.poll_interval_secs
                    } else {
                        FAILURE_BACKOFF_SECS
                    };
                    tokio::time::sleep(Duration::from_secs(manual_wait)).await;
                    while manual_rx.try_recv().is_ok() {}
                }
            }
        }
    }

    /// Run one sync cycle, but only if no other API process is already running
    /// one (PostgreSQL advisory lock; Architecture V1.4 "jobs guarded by DB locks").
    /// Returns whether DataMan answered every read (a skipped cycle counts as answered).
    async fn run_sync_cycle(&self, full: bool, enrich: bool) -> bool {
        match kpmpl_infra::joblock::with_job_lock(
            &self.pool,
            "erp-sync",
            self.run_sync_cycle_locked(full, enrich),
        )
        .await
        {
            Ok(Some(all_ok)) => all_ok,
            Ok(None) => {
                info!("ERP sync skipped: another runner holds the lock");
                true
            }
            Err(e) => {
                tracing::error!("ERP sync lock unavailable: {e}");
                true
            }
        }
    }

    /// Run one sync cycle across the ERP tables (caller holds the lock). A light cycle only
    /// polls the gate register, for the last [`RECENT_DAYS`] days; a full one polls every
    /// table in full. Returns whether DataMan answered every read.
    async fn run_sync_cycle_locked(&self, full: bool, enrich: bool) -> bool {
        if self.erp.is_none() {
            // DataMan not configured — nothing to poll.
            return true;
        }
        let mut all_ok = true;
        let mut any_read = false;
        let mut partial = false;
        let mut polled_gate_register = false;

        for table in ERP_TABLES {
            // Keep the transactional ERP headers incremental between refreshes.
            // Weightment is not consumed by its row processor and truck fields are
            // refreshed through the bounded receiving-enrichment query instead.
            if !full
                && !matches!(
                    table.table_name,
                    "GateInOut" | "POrd" | "PChallan" | "PurBill"
                )
            {
                continue;
            }
            if table.table_name == "ItemMast" {
                let refreshed_today = match sqlx::query_scalar::<_, bool>(
                    "SELECT EXISTS (SELECT 1 FROM erp_sync_log WHERE table_name = 'ItemMast' AND status = 'success' AND completed_at > NOW() - INTERVAL '1 day')",
                )
                .fetch_one(&self.pool)
                .await
                {
                    Ok(refreshed) => refreshed,
                    Err(error) => {
                        error!(%error, "DataMan item master refresh schedule lookup failed");
                        all_ok = false;
                        continue;
                    }
                };
                if refreshed_today {
                    continue;
                }
            }
            let gate_poll_succeeded;
            match self.poll_table(table, full).await {
                Ok(result) => {
                    any_read = true;
                    partial |= result.status != "success";
                    gate_poll_succeeded = table.table_name == "GateInOut";
                    self.record_sync_log(&result).await;
                    if let Some(new_cursor) = &result.new_cursor {
                        self.update_cursor(table.table_name, new_cursor).await;
                    }
                    info!(
                        "ERP sync {}: found={} processed={} created={} updated={} skipped={} status={}",
                        result.table_name,
                        result.records_found,
                        result.records_processed,
                        result.records_created,
                        result.records_updated,
                        result.records_skipped,
                        result.status,
                    );
                }
                Err(e) => {
                    error!("ERP sync {} failed: {}", table.table_name, e);
                    all_ok = false;
                    let result = SyncResult {
                        table_name: table.table_name.to_string(),
                        records_found: 0,
                        records_processed: 0,
                        records_created: 0,
                        records_updated: 0,
                        records_skipped: 0,
                        status: "failed".to_string(),
                        error_message: Some(e.to_string()),
                        new_cursor: None,
                    };
                    self.record_sync_log(&result).await;
                    break;
                }
            }
            if table.table_name == "GateInOut" {
                polled_gate_register = true;
            }
            if table.table_name == "GateInOut" && enrich && gate_poll_succeeded {
                match self
                    .enrich_receiving_visits(if full { FULL_HISTORY_DAYS } else { RECENT_DAYS })
                    .await
                {
                    Ok(updated) => info!(updated, "DataMan receiving fields refreshed"),
                    Err(error) => {
                        error!(%error, "DataMan receiving field refresh failed");
                        all_ok = false;
                        break;
                    }
                }
            } else if table.table_name == "GateInOut" && enrich {
                info!("DataMan receiving fields not refreshed because the gate read failed");
            }
        }
        if polled_gate_register && !enrich {
            info!("DataMan receiving fields not refreshed this sweep");
        }
        let status = if all_ok && !partial { "ok" } else if any_read { "degraded" } else { "down" };
        if let Err(error) = sqlx::query("INSERT INTO dataman_cycle_health (singleton,status,completed_at)
            VALUES (true,$1,clock_timestamp()) ON CONFLICT (singleton) DO UPDATE
            SET status=excluded.status, completed_at=excluded.completed_at")
            .bind(status).execute(&self.pool).await {
            error!(%error, "Could not record DataMan cycle health");
        }
        all_ok
    }

    /// Truck fields (weights, PO, challan, GRN, exit) for the gate entries dated in the last
    /// `days` days.
    async fn enrich_receiving_visits(&self, days: u16) -> Result<u64, String> {
        let erp = self.erp.as_ref().ok_or("ERP not configured")?;
        let rows =
            match tokio::time::timeout(TABLE_READ_LIMIT, erp.receiving_enrichment(days)).await {
                Ok(rows) => rows.map_err(|error| error.to_string())?,
                Err(_) => {
                    return Err(format!(
                        "DataMan did not answer the truck-field read within {} s",
                        TABLE_READ_LIMIT.as_secs()
                    ))
                }
            };
        self.apply_receiving_enrichment(&rows).await
    }

    async fn apply_receiving_enrichment(&self, rows: &[serde_json::Value]) -> Result<u64, String> {
        let mut tx = self.pool.begin().await.map_err(|error| error.to_string())?;
        sqlx::query(
            "INSERT INTO receiving_grn_exceptions (visit_id,grn_key,grn_ref,state)
             SELECT v.id,kpmpl_grn_key(s.grn_ref),BTRIM(s.grn_ref),
                    'source_recorded'
             FROM jsonb_to_recordset($1) AS s(doc_id text, grn_ref text, exited_at timestamptz)
             JOIN receiving_visits v ON v.official_gate_entry_ref=s.doc_id
             WHERE kpmpl_grn_key(s.grn_ref) IS NOT NULL
               AND v.qc_status NOT IN ('accepted','accepted_with_deduction')
               AND v.voided_at IS NULL AND v.gate_duplicate_of IS NULL
             ORDER BY v.id FOR UPDATE OF v ON CONFLICT DO NOTHING",
        ).bind(sqlx::types::Json(rows)).execute(&mut *tx).await.map_err(|error| error.to_string())?;
        let result = sqlx::query(
        r#"
        -- DataMan is the source of truth, the same rule the detail screen (get_visit) uses:
        -- whatever DataMan holds for a gate entry replaces what the app has; a value DataMan
        -- does not hold keeps the value in the app (empty, or a manual override). A row is written
        -- only when a value actually changes, so the version does not move on every sync.
        WITH source AS (
            SELECT * FROM jsonb_to_recordset($1) AS s(
                doc_id text, party_code text, supplier text, material text, remark text, gross text, tare text,
                po_ref text, challan_ref text, grn_ref text, exited_at timestamptz
            )
        ), calc0 AS (
            SELECT visit.id, visit.grn_fy, visit.created_at AS visit_created_at,
                visit.official_grn_ref AS app_grn_ref, visit.grn_status AS app_grn_status,
                COALESCE(NULLIF(BTRIM(source.supplier), ''), visit.supplier_display_name) AS supplier,
                COALESCE(NULLIF(BTRIM(source.material), ''), visit.material_display_name) AS material,
                COALESCE(NULLIF(BTRIM(source.gross), ''), visit.gross_weight_value) AS gross,
                COALESCE(NULLIF(BTRIM(source.tare), ''), visit.tare_weight_value) AS tare,
                COALESCE(NULLIF(BTRIM(source.po_ref), ''), visit.po_ref) AS po_ref,
                COALESCE(NULLIF(BTRIM(source.challan_ref), ''), visit.challan_ref) AS challan_ref,
                CASE WHEN grn.can_attach THEN BTRIM(source.grn_ref) ELSE visit.official_grn_ref END AS grn_ref,
                CASE WHEN grn.can_attach THEN 'reference_recorded' ELSE visit.grn_status END AS grn_status,
                -- The gate remark (GateInOut.Remark) replaces only an empty note or the sync
                -- placeholder; a note written in the app (e.g. a manual-override reason) stays.
                CASE WHEN NULLIF(BTRIM(source.remark), '') IS NOT NULL
                      AND (visit.notes IS NULL OR BTRIM(visit.notes) = '' OR visit.notes LIKE 'Auto-populated from DataMan%')
                     THEN BTRIM(source.remark) ELSE visit.notes END AS notes,
                COALESCE(visit.physical_exit_at, source.exited_at) AS exited_at,
                CASE WHEN source.exited_at IS NOT NULL THEN 'exited' ELSE visit.exit_status END AS exit_status
            FROM receiving_visits AS visit
            JOIN source ON visit.official_gate_entry_ref = source.doc_id
            CROSS JOIN LATERAL (SELECT NULLIF(BTRIM(source.grn_ref), '') IS NOT NULL
                AND visit.qc_status IN ('accepted','accepted_with_deduction')
                AND NOT kpmpl_grn_exception_blocks(visit.id, source.grn_ref) AS can_attach) grn
            WHERE visit.gate_duplicate_of IS NULL AND visit.voided_at IS NULL
        ), ranked AS (
            SELECT calc0.*, kpmpl_grn_key(calc0.grn_ref) AS grn_key,
                row_number() OVER (PARTITION BY kpmpl_grn_key(calc0.grn_ref), calc0.grn_fy
                                   ORDER BY calc0.visit_created_at, calc0.id) AS grn_rank
            FROM calc0
        ), calc AS (
            -- R8-1: a DataMan GRN already used on another truck in the same financial year (or
            -- given to two trucks in this batch) is not linked; the app value stays and the
            -- clash is queued for reconciliation below. This keeps the unique index from
            -- failing the whole sync.
            SELECT checked.id, checked.supplier, checked.material, checked.gross, checked.tare,
                checked.po_ref, checked.challan_ref, checked.notes, checked.exited_at, checked.exit_status,
                CASE WHEN checked.ok THEN checked.grn_ref ELSE checked.app_grn_ref END AS grn_ref,
                CASE WHEN checked.ok THEN checked.grn_status ELSE checked.app_grn_status END AS grn_status
            FROM (
                SELECT ranked.*,
                    (ranked.grn_key IS NULL OR ranked.grn_key IS NOT DISTINCT FROM kpmpl_grn_key(ranked.app_grn_ref)
                     OR (ranked.grn_rank = 1 AND NOT EXISTS (
                        SELECT 1 FROM receiving_visits other
                        WHERE other.official_grn_key = ranked.grn_key AND other.grn_fy = ranked.grn_fy
                          AND other.id <> ranked.id AND other.grn_duplicate_of IS NULL)
                        -- Round 10 R9-1: nor another truck's handwritten GRN (grn_key_claims holds
                        -- both kinds; its primary key would otherwise fail the whole sync).
                        AND NOT EXISTS (
                        SELECT 1 FROM grn_key_claims claim
                        WHERE claim.grn_key = ranked.grn_key AND claim.grn_fy = ranked.grn_fy
                          AND claim.visit_id <> ranked.id))) AS ok
                FROM ranked
            ) AS checked
        )
        UPDATE receiving_visits AS visit
        SET supplier_display_name = calc.supplier,
            material_display_name = calc.material,
            gross_weight_value = calc.gross,
            tare_weight_value = calc.tare,
            po_ref = calc.po_ref,
            challan_ref = calc.challan_ref,
            -- Use the target row so a concurrent handwritten save also prevents auto-linking.
            official_grn_ref = CASE WHEN visit.handwritten_grn_ref IS NULL THEN calc.grn_ref ELSE visit.official_grn_ref END,
            grn_status = CASE WHEN visit.handwritten_grn_ref IS NULL THEN calc.grn_status ELSE visit.grn_status END,
            notes = calc.notes,
            physical_exit_at = calc.exited_at,
            exit_status = calc.exit_status,
            updated_at = NOW(),
            version = visit.version + 1
        FROM calc
        WHERE visit.id = calc.id
          AND (
               visit.supplier_display_name IS DISTINCT FROM calc.supplier
            OR visit.material_display_name IS DISTINCT FROM calc.material
            OR visit.gross_weight_value IS DISTINCT FROM calc.gross
            OR visit.tare_weight_value IS DISTINCT FROM calc.tare
            OR visit.po_ref IS DISTINCT FROM calc.po_ref
            OR visit.challan_ref IS DISTINCT FROM calc.challan_ref
            OR (visit.handwritten_grn_ref IS NULL AND (
                visit.official_grn_ref IS DISTINCT FROM calc.grn_ref OR visit.grn_status IS DISTINCT FROM calc.grn_status
            ))
            OR visit.notes IS DISTINCT FROM calc.notes
            OR visit.physical_exit_at IS DISTINCT FROM calc.exited_at
            OR visit.exit_status IS DISTINCT FROM calc.exit_status
          )
        "#,
    )
    .bind(sqlx::types::Json(rows))
    .execute(&mut *tx)
    .await
    .map_err(|error| error.to_string())?;
        sqlx::query("UPDATE erp_reconciliation_queue q
            SET status='resolved', resolved_at=now(), resolved_by='erp_automation', updated_at=now()
            FROM jsonb_to_recordset($1) AS source(doc_id text, exited_at timestamptz)
            WHERE q.table_name='GateInOut' AND q.discrepancy_type='missing_exit' AND q.status='open'
              AND kpmpl_gate_entry_key(q.erp_ref)=kpmpl_gate_entry_key(source.doc_id)
              AND source.exited_at IS NOT NULL")
            .bind(sqlx::types::Json(rows)).execute(&mut *tx).await
            .map_err(|error| error.to_string())?;
        sqlx::query("WITH verified AS (
            UPDATE receiving_visits v SET plate_override=false, plate_override_needs_review=false,
                updated_at=now(), version=version+1
            FROM jsonb_to_recordset($1) AS s(doc_id text, vehicle text)
            WHERE v.official_gate_entry_ref=s.doc_id AND v.plate_override_needs_review
              AND v.voided_at IS NULL AND v.gate_duplicate_of IS NULL
              AND NULLIF(BTRIM(s.vehicle),'') IS NOT NULL
              AND v.vehicle_number_key=kpmpl_plate_key(s.vehicle)
            RETURNING v.id,v.vehicle_number,v.official_gate_entry_ref
        ), timeline AS (
            INSERT INTO timeline_events (visit_id,at,actor,action,detail,source)
            SELECT id,now(),'DataMan sync','dataman_plate_verified',
                'Vehicle number matches DataMan gate entry ' || official_gate_entry_ref,'erp'
            FROM verified RETURNING visit_id
        )
        INSERT INTO audit_events (event_type,resource_type,resource_id,action,previous_state,new_state)
        SELECT 'receiving','receiving_visit',id::text,'receiving.dataman_plate_verified',
            '{\"plateOverrideNeedsReview\":true}',
            jsonb_build_object('vehicleNumber',vehicle_number,'source','DataMan','gateEntryRef',official_gate_entry_ref)::text
        FROM verified")
            .bind(sqlx::types::Json(rows)).execute(&mut *tx).await
            .map_err(|error| error.to_string())?;
        tx.commit().await.map_err(|error| error.to_string())?;
        // R8-1: queue every DataMan GRN the update above did not link because another truck
        // already holds it in the same financial year (flag only; nothing is deleted).
        let _ = sqlx::query(
            r#"
            INSERT INTO erp_reconciliation_queue (id, table_name, erp_ref, local_ref, discrepancy_type, discrepancy_detail, status, created_at, updated_at)
            SELECT gen_random_uuid(), 'GateInOut', v.official_gate_entry_ref, v.id::text, 'grn_duplicate',
                   'DataMan GRN ' || BTRIM(s.grn_ref) || ' for ' || v.vehicle_number || ' is already linked to '
                   || other.vehicle_number || ' (Gate Entry No. ' || other.official_gate_entry_ref || ') in the same financial year',
                   'open', now(), now()
            FROM jsonb_to_recordset($1) AS s(doc_id text, grn_ref text)
            JOIN receiving_visits v ON v.official_gate_entry_ref = s.doc_id
            JOIN LATERAL (
                SELECT o.vehicle_number, o.official_gate_entry_ref FROM receiving_visits o
                WHERE (o.official_grn_key = kpmpl_grn_key(s.grn_ref) OR o.handwritten_grn_key = kpmpl_grn_key(s.grn_ref))
                  AND o.grn_fy = v.grn_fy AND o.id <> v.id
                ORDER BY o.created_at, o.id LIMIT 1
            ) other ON TRUE
            WHERE kpmpl_grn_key(s.grn_ref) IS NOT NULL
              AND v.official_grn_key IS DISTINCT FROM kpmpl_grn_key(s.grn_ref)
              AND v.handwritten_grn_ref IS NULL
              AND NOT EXISTS (SELECT 1 FROM erp_reconciliation_queue q
                              WHERE q.local_ref = v.id::text AND q.discrepancy_type = 'grn_duplicate' AND q.status = 'open')
            "#,
        )
        .bind(sqlx::types::Json(&rows))
        .execute(&self.pool)
        .await;
        // V-7: KPMPL's flow is Gate -> QC -> GRN, and the truck leaves only after the
        // GRN (questionnaire A11, amendment 5). A DataMan GRN on a truck whose QC is
        // not decided is flagged for reconciliation (flag only, nothing is blocked).
        let _ = sqlx::query(
            r#"
            INSERT INTO erp_reconciliation_queue (id, table_name, erp_ref, local_ref, discrepancy_type, discrepancy_detail, status, created_at, updated_at)
            SELECT gen_random_uuid(), 'GateInOut', v.official_gate_entry_ref, v.id::text, 'grn_before_qc',
                   'GRN ' || coalesce(v.official_grn_ref, '') || ' is in DataMan but the QC decision is still ' || v.qc_status,
                   'open', now(), now()
            FROM receiving_visits v
            WHERE v.created_by = 'erp_automation'
              AND NULLIF(BTRIM(v.official_grn_ref), '') IS NOT NULL
              AND v.qc_status NOT IN ('accepted', 'accepted_with_deduction')
              AND v.arrived_at > now() - interval '30 days'
              AND NOT EXISTS (SELECT 1 FROM erp_reconciliation_queue q
                              WHERE q.erp_ref = v.official_gate_entry_ref AND q.discrepancy_type = 'grn_before_qc' AND q.status = 'open')
            "#,
        )
        .execute(&self.pool)
        .await;
        Ok(result.rows_affected())
    }

    /// Poll one ERP table incrementally using its last stored cursor. A light sweep reads only the
    /// gate entries of the last [`RECENT_DAYS`] days; a full one reads the whole table.
    async fn poll_table(&self, table: &ErpPollTable, full: bool) -> Result<SyncResult, String> {
        let erp = self.erp.as_ref().ok_or("ERP not configured")?;

        // Load last cursor from erp_sync_state.
        let last_cursor = sqlx::query_scalar::<_, Option<String>>(
            "SELECT last_cursor_value FROM erp_sync_state WHERE table_name = $1",
        )
        .bind(table.table_name)
        .fetch_optional(&self.pool)
        .await
        .map_err(|e| format!("cursor load failed: {e}"))?
        .flatten();

        // Push the header-table cursors into SQL Server rather than downloading whole OLTP
        // tables on each sweep. ERP DTOs are serialized for uniform row processing.
        let read = async {
            match table.table_name {
                "GateInOut" if full && last_cursor.is_none() => {
                    rows_as_values(erp.gate_in_out(None).await, "gate_in_out")
                }
                "GateInOut" => {
                    rows_as_values(
                        erp.gate_in_out_recent_for_sync(
                            RECENT_DAYS,
                            last_cursor.as_deref(),
                        )
                        .await,
                        "gate_in_out",
                    )
                }
                "POrd" => rows_as_values(
                    erp.purchase_orders_since(last_cursor.as_deref()).await,
                    "purchase_orders",
                ),
                "PChallan" => {
                    rows_as_values(erp.challans_since(last_cursor.as_deref()).await, "challans")
                }
                "PurBill" => rows_as_values(
                    erp.purchase_bills_since(last_cursor.as_deref()).await,
                    "purchase_bills",
                ),
                "ItemMast" => rows_as_values(erp.item_mast().await, "item_mast"),
                _ => Ok(Vec::new()),
            }
        };
        let rows: Vec<serde_json::Value> = match tokio::time::timeout(TABLE_READ_LIMIT, read).await
        {
            Ok(Ok(rows)) => rows,
            Ok(Err(error)) => return Err(error),
            Err(_) => {
                return Err(format!(
                    "{}: DataMan did not answer within {} s",
                    table.table_name,
                    TABLE_READ_LIMIT.as_secs()
                ))
            }
        };

        let records_found = rows.len() as i32;

        // Apply cursor filter: keep rows strictly after last_cursor.
        // DataMan gate entries are often saved a day or more after their gate date (V_Date), so a
        // late-saved entry sorts below the cursor and was never picked up. Gate entries dated in the
        // last 7 days are therefore always re-checked; creating a visit is idempotent.
        let recent_floor = (Utc::now() - chrono::Duration::days(7))
            .format("%Y-%m-%d")
            .to_string();
        let filtered: Vec<_> = match &last_cursor {
            Some(lc) => rows
                .into_iter()
                .filter(|r| {
                    let cursor = self.cursor_value(r, table.cursor_column);
                    cursor.as_deref() > Some(lc.as_str())
                        || (table.table_name == "GateInOut"
                            && cursor
                                .as_deref()
                                .is_some_and(|c| c >= recent_floor.as_str()))
                })
                .collect(),
            None => rows,
        };

        let mut records_created = 0i32;
        let mut records_updated = 0i32;
        let mut records_skipped = 0i32;
        let mut first_error = None;

        for row in &filtered {
            let id_value = self.cursor_value(row, table.id_column);
            match self.process_row(table.table_name, row).await {
                Ok(created) => {
                    if created {
                        records_created += 1;
                    } else {
                        records_updated += 1;
                    }
                }
                Err(error) => {
                    records_skipped += 1;
                    first_error.get_or_insert(error);
                } // Idempotency: a row already synced is treated as skipped, not an error.
            }
            let _ = id_value;
        }

        // Determine new cursor: the max cursor column value among processed rows.
        let new_cursor = if first_error.is_none() {
            // Never move the cursor backwards (re-checked recent gate entries can sort below it).
            filtered
                .iter()
                .filter_map(|r| self.cursor_value(r, table.cursor_column))
                .chain(
                    last_cursor
                        .clone()
                        .filter(|_| table.table_name == "GateInOut"),
                )
                .max()
        } else {
            None
        };
        let status = if first_error.is_none() {
            "success"
        } else if records_created + records_updated > 0 {
            "partial"
        } else {
            "failed"
        };

        Ok(SyncResult {
            table_name: table.table_name.to_string(),
            records_found,
            records_processed: filtered.len() as i32,
            records_created,
            records_updated,
            records_skipped,
            status: status.to_string(),
            error_message: first_error,
            new_cursor,
        })
    }

    /// Extract the cursor column value from an ERP row DTO by matching known shapes.
    fn cursor_value(&self, row: &serde_json::Value, column: &str) -> Option<String> {
        // ERP DTOs are serialized to JSON via serde_json; we inspect by column name.
        let v = serde_json::to_value(row).ok()?;
        v.get(column)
            .and_then(|v| v.as_str())
            .map(|s| s.to_string())
    }

    /// Process one ERP row: create or update the corresponding local record.
    /// Returns Ok(true) if a new record was created, Ok(false) if updated.
    async fn process_row(&self, table_name: &str, row: &serde_json::Value) -> Result<bool, String> {
        let now = Utc::now();

        match table_name {
            "GateInOut" => self.process_gate_in_out(row, now).await,
            "POrd" => self.process_purchase_order(row, now).await,
            "PChallan" => self.process_challan(row, now).await,
            "PurBill" => self.process_purchase_bill(row, now).await,
            "Weightment" => self.process_weightment(row, now).await,
            "ItemMast" => self.process_item_mast(row, now).await,
            _ => Err(format!("unknown table: {table_name}")),
        }
    }

    // ---------------------------------------------------------------------------
    // Row processors — each maps an ERP DTO into PostgreSQL-owned records.
    // ---------------------------------------------------------------------------

    async fn process_gate_in_out(
        &self,
        row: &serde_json::Value,
        now: DateTime<Utc>,
    ) -> Result<bool, String> {
        let doc_id: String = field(row, "doc_id")?;
        let vehicle: String = kpmpl_domain::plate_key(&field(row, "vehicle_number")?);
        let supplier: String = field(row, "supplier_name")?;
        let material: String = field(row, "material_name")?;
        let challan_ref: Option<String> = opt_field(row, "challan_ref");
        let po_ref: Option<String> = opt_field(row, "po_ref");
        let entry_time: Option<String> = opt_field(row, "entry_time");
        let gross_weight: Option<String> =
            opt_field(row, "gross_weight").filter(|value| !value.trim().is_empty());
        let _tare_weight: Option<String> = opt_field(row, "tare_weight");

        let arrived_at = entry_time
            .as_deref()
            .and_then(|s| DateTime::parse_from_rfc3339(s).ok())
            .map(|dt| dt.to_utc())
            .or_else(|| {
                let date_time = entry_time.as_deref()?;
                let (date, time) = date_time.split_once(' ')?;
                dataman_local_time(date, time)
            });

        // Idempotency: official_gate_entry_ref is UNIQUE in receiving_visits.
        let existing: Option<Uuid> = sqlx::query_scalar(
            "SELECT id FROM receiving_visits WHERE kpmpl_gate_entry_key(official_gate_entry_ref) = kpmpl_gate_entry_key($1) AND gate_duplicate_of IS NULL AND voided_at IS NULL",
        )
        .bind(&doc_id)
        .fetch_optional(&self.pool)
        .await
        .map_err(|e| format!("duplicate check failed: {e}"))?;

        if let Some(id) = existing {
            if let Some(arrived_at) = arrived_at {
                sqlx::query(
                "UPDATE receiving_visits SET arrived_at = $1, updated_at = $2, version = version + 1
                 WHERE id = $3 AND created_by = 'erp_automation' AND arrived_at IS NULL",
            )
            .bind(arrived_at)
            .bind(now)
            .bind(id)
            .execute(&self.pool)
            .await
            .map_err(|e| format!("arrival timestamp backfill failed: {e}"))?;
            }
            return Ok(false);
        }

        let id = Uuid::now_v7();
        let _gross_qty = gross_weight.as_ref().map(|v| Quantity {
            value: v.clone(),
            unit: "kg".to_string(),
        });

        let inserted = sqlx::query(
        r#"
        INSERT INTO receiving_visits (
            id, official_gate_entry_ref, vehicle_number, supplier_display_name, material_display_name,
            challan_ref, po_ref, arrived_at, gross_weight_value, gross_weight_unit,
            notes, qc_status, exit_status, grn_status, created_by, created_at, updated_at, version
        ) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, 'kg', $10, 'pending', 'on_premises', 'not_recorded', 'erp_automation', $11, $12, 1)
        ON CONFLICT DO NOTHING
        "#,
    )
    .bind(&id)
    .bind(&doc_id)
    .bind(&vehicle)
    .bind(&supplier)
    .bind(&material)
    .bind(&challan_ref)
    .bind(&po_ref)
    .bind(arrived_at)
    .bind(&gross_weight)
    .bind(&format!("Auto-populated from DataMan GateInOut doc_id={doc_id}"))
    .bind(&now)
    .bind(&now)
    .execute(&self.pool)
    .await
    .map_err(|e| format!("insert receiving_visits failed: {e}"))?;
        if inserted.rows_affected() == 0 { return Ok(false); }

        // Reconciliation: check supplier/material against reference_data.
        let supplier_known: Option<i64> = sqlx::query_scalar(
            "SELECT COUNT(*) FROM reference_data WHERE kind = 'supplier' AND value = $1",
        )
        .bind(&supplier)
        .fetch_optional(&self.pool)
        .await
        .ok()
        .flatten();
        if supplier_known.unwrap_or(0) == 0 {
            self.enqueue_reconciliation(
                "GateInOut",
                &doc_id,
                None,
                "unmatched_supplier",
                &format!("Supplier '{supplier}' not found in local reference_data"),
            )
            .await;
        }
        let material_known: Option<i64> = sqlx::query_scalar(
            "SELECT COUNT(*) FROM reference_data WHERE kind = 'material' AND value = $1",
        )
        .bind(&material)
        .fetch_optional(&self.pool)
        .await
        .ok()
        .flatten();
        if material_known.unwrap_or(0) == 0 {
            self.enqueue_reconciliation(
                "GateInOut",
                &doc_id,
                None,
                "unmatched_material",
                &format!("Material '{material}' not found in local reference_data"),
            )
            .await;
        }

        // PO/GRN auto-association: if po_ref present, link it.
        if let Some(po) = &po_ref {
            let _ = self.associate_po(po, &id).await;
        }

        // Add timeline event
        let _ = crate::handlers::add_timeline_event(
            &self.pool,
            Some(&id),
            None,
            "erp_automation",
            "created",
            Some(&format!("auto-populated from DataMan GateInOut {doc_id}")),
            "erp_automation",
        )
        .await;

        Ok(true)
    }

    async fn process_purchase_order(
        &self,
        row: &serde_json::Value,
        _now: DateTime<Utc>,
    ) -> Result<bool, String> {
        let _doc_id: String = field(row, "doc_id")?;
        let po_ref: String = field(row, "po_ref")?;

        // POs are reference data; store as reference_data entries for lookup during association.
        let existing: Option<String> = sqlx::query_scalar(
            "SELECT value FROM reference_data WHERE kind = 'po_ref' AND value = $1",
        )
        .bind(&po_ref)
        .fetch_optional(&self.pool)
        .await
        .ok()
        .flatten();

        if existing.is_some() {
            return Ok(false);
        }

        sqlx::query("INSERT INTO reference_data (id, kind, value) VALUES ($1, 'po_ref', $2)")
            .bind(Uuid::now_v7())
            .bind(&po_ref)
            .execute(&self.pool)
            .await
            .map_err(|e| format!("insert po_ref reference_data failed: {e}"))?;

        Ok(true)
    }

    async fn process_challan(
        &self,
        row: &serde_json::Value,
        _now: DateTime<Utc>,
    ) -> Result<bool, String> {
        let _doc_id: String = field(row, "doc_id")?;
        let challan_ref: String = field(row, "challan_ref")?;

        let existing: Option<String> = sqlx::query_scalar(
            "SELECT value FROM reference_data WHERE kind = 'challan_ref' AND value = $1",
        )
        .bind(&challan_ref)
        .fetch_optional(&self.pool)
        .await
        .ok()
        .flatten();

        if existing.is_some() {
            return Ok(false);
        }

        sqlx::query("INSERT INTO reference_data (id, kind, value) VALUES ($1, 'challan_ref', $2)")
            .bind(Uuid::now_v7())
            .bind(&challan_ref)
            .execute(&self.pool)
            .await
            .map_err(|e| format!("insert challan_ref reference_data failed: {e}"))?;

        Ok(true)
    }

    async fn process_purchase_bill(
        &self,
        row: &serde_json::Value,
        _now: DateTime<Utc>,
    ) -> Result<bool, String> {
        let _doc_id: String = field(row, "doc_id")?;
        let bill_ref: String = field(row, "bill_ref")?;

        let existing: Option<String> = sqlx::query_scalar(
            "SELECT value FROM reference_data WHERE kind = 'bill_ref' AND value = $1",
        )
        .bind(&bill_ref)
        .fetch_optional(&self.pool)
        .await
        .ok()
        .flatten();

        if existing.is_some() {
            return Ok(false);
        }

        sqlx::query("INSERT INTO reference_data (id, kind, value) VALUES ($1, 'bill_ref', $2)")
            .bind(Uuid::now_v7())
            .bind(&bill_ref)
            .execute(&self.pool)
            .await
            .map_err(|e| format!("insert bill_ref reference_data failed: {e}"))?;

        Ok(true)
    }

    async fn process_weightment(
        &self,
        _row: &serde_json::Value,
        _now: DateTime<Utc>,
    ) -> Result<bool, String> {
        // Weighments are read-only reference data for now; no local writes.
        Ok(false)
    }

    async fn process_item_mast(
        &self,
        row: &serde_json::Value,
        now: DateTime<Utc>,
    ) -> Result<bool, String> {
        let _item_code: String = field(row, "item_code")?;
        let item_name: String = field(row, "item_name")?;

        let group = opt_field(row, "subgroup_code").filter(|g| !g.trim().is_empty());
        sqlx::query("INSERT INTO master_items(kind,value,source,item_group) VALUES ('material',$1,'dataman',$2)
            ON CONFLICT(kind,normalized_value) DO UPDATE SET item_group=excluded.item_group
            WHERE master_items.approved_by IS NULL AND excluded.item_group IS NOT NULL
            AND master_items.item_group IS DISTINCT FROM excluded.item_group")
            .bind(&item_name).bind(group).execute(&self.pool).await.map_err(|e| e.to_string())?;
        // Preserve the legacy reference for reconciliation.
        let existing: Option<String> = sqlx::query_scalar(
            "SELECT value FROM reference_data WHERE kind = 'material' AND value = $1",
        )
        .bind(&item_name)
        .fetch_optional(&self.pool)
        .await
        .ok()
        .flatten();

        if existing.is_some() {
            return Ok(false);
        }

        sqlx::query("INSERT INTO reference_data (id, kind, value) VALUES ($1, 'material', $2)")
            .bind(Uuid::now_v7())
            .bind(&item_name)
            .execute(&self.pool)
            .await
            .map_err(|e| format!("insert material reference_data failed: {e}"))?;

        let _ = now;
        Ok(true)
    }

    /// Associate a PO ref with a receiving visit by updating po_ref if not already set.
    async fn associate_po(&self, po_ref: &str, visit_id: &Uuid) {
        let _ =
            sqlx::query("UPDATE receiving_visits SET po_ref = $1 WHERE id = $2 AND po_ref IS NULL")
                .bind(po_ref)
                .bind(visit_id)
                .execute(&self.pool)
                .await;
    }

    /// Enqueue a reconciliation item for manual staff review.
    async fn enqueue_reconciliation(
        &self,
        table_name: &str,
        erp_ref: &str,
        local_ref: Option<&str>,
        discrepancy_type: &str,
        discrepancy_detail: &str,
    ) {
        // Avoid duplicate open queue entries for the same (erp_ref, discrepancy_type).
        let exists: Option<i64> = sqlx::query_scalar(
        "SELECT COUNT(*) FROM erp_reconciliation_queue WHERE table_name = $1 AND erp_ref = $2 AND discrepancy_type = $3 AND status = 'open'",
    )
    .bind(table_name)
    .bind(erp_ref)
    .bind(discrepancy_type)
    .fetch_optional(&self.pool)
    .await
    .ok()
    .flatten();

        if exists.unwrap_or(0) > 0 {
            return;
        }

        let now = Utc::now();
        let _ = sqlx::query(
        r#"
        INSERT INTO erp_reconciliation_queue (id, table_name, erp_ref, local_ref, discrepancy_type, discrepancy_detail, status, created_at, updated_at)
        VALUES ($1, $2, $3, $4, $5, $6, 'open', $7, $8)
        "#,
    )
    .bind(Uuid::now_v7())
    .bind(table_name)
    .bind(erp_ref)
    .bind(local_ref)
    .bind(discrepancy_type)
    .bind(discrepancy_detail)
    .bind(&now)
    .bind(&now)
    .execute(&self.pool)
    .await;
    }

    /// Record a sync log entry (append-only audit).
    async fn record_sync_log(&self, result: &SyncResult) {
        let started_at = Utc::now();
        let _ = sqlx::query(
        r#"
        INSERT INTO erp_sync_log (id, table_name, operation_type, records_found, records_processed,
            records_created, records_updated, records_skipped, status, error_message, started_at, completed_at, duration_ms)
        VALUES ($1, $2, 'poll', $3, $4, $5, $6, $7, $8, $9, $10, $10, 0)
        "#,
    )
    .bind(Uuid::now_v7())
    .bind(&result.table_name)
    .bind(result.records_found)
    .bind(result.records_processed)
    .bind(result.records_created)
    .bind(result.records_updated)
    .bind(result.records_skipped)
    .bind(&result.status)
    .bind(&result.error_message)
    .bind(&started_at)
    .execute(&self.pool)
    .await;
    }

    /// Update the cursor for a table in erp_sync_state (upsert).
    async fn update_cursor(&self, table_name: &str, new_cursor: &str) {
        let now = Utc::now();
        let status: Option<String> =
            sqlx::query_scalar("SELECT last_sync_status FROM erp_sync_state WHERE table_name = $1")
                .bind(table_name)
                .fetch_optional(&self.pool)
                .await
                .ok()
                .flatten();

        if status.is_some() {
            let _ = sqlx::query(
                r#"
            UPDATE erp_sync_state SET last_cursor_value = $1, last_sync_at = $2,
                last_sync_status = 'success', records_synced = records_synced + 1, updated_at = $2
            WHERE table_name = $3
            "#,
            )
            .bind(new_cursor)
            .bind(&now)
            .bind(table_name)
            .execute(&self.pool)
            .await;
        } else {
            let _ = sqlx::query(
            r#"
            INSERT INTO erp_sync_state (id, table_name, last_cursor_value, last_cursor_type, last_sync_at, last_sync_status, records_synced, created_at, updated_at)
            VALUES ($1, $2, $3, 'timestamp', $4, 'success', 1, $4, $4)
            "#,
        )
        .bind(Uuid::now_v7())
        .bind(table_name)
        .bind(new_cursor)
        .bind(&now)
        .execute(&self.pool)
        .await;
        }
    }

    /// Trigger a manual sync cycle (called by API handler).
    pub async fn trigger_manual_sync(&self) {
        let _ = self.manual_sync_tx.send(());
    }
}

/// Helper: extract a required string field from an ERP row value.
fn field(row: &serde_json::Value, name: &str) -> Result<String, String> {
    row.get(name)
        .and_then(|v| v.as_str())
        .map(|s| s.to_string())
        .ok_or_else(|| format!("missing field '{name}'"))
}

/// Helper: extract an optional string field.
fn opt_field(row: &serde_json::Value, name: &str) -> Option<String> {
    row.get(name)
        .and_then(|v| v.as_str())
        .map(|s| s.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[sqlx::test(migrations = "../../migrations")]
    #[ignore = "requires disposable PostgreSQL"]
    async fn dataman_vehicle_number_reconciles_only_matching_reviews(pool: PgPool) -> Result<(), Box<dyn std::error::Error>> {
        let (manual_sync_tx, _) = broadcast::channel(1);
        let automation = ErpAutomation { pool: pool.clone(), erp: None, poll_interval_secs: 60, manual_sync_tx };
        for (index, source_plate) in [Some("KA562181"),Some("MH20AB1234"),None].into_iter().enumerate() {
            let reference = format!("QA-SOURCE-PLATE-{index}");
            let id: Uuid = sqlx::query_scalar("INSERT INTO receiving_visits
                (official_gate_entry_ref,vehicle_number,supplier_display_name,material_display_name,created_by,
                 plate_override,plate_override_needs_review)
                VALUES ($1,'KA562181','QA supplier','WASTE KRAFT','gate',true,true) RETURNING id")
                .bind(&reference).fetch_one(&pool).await?;
            let rows = [serde_json::json!({"doc_id":reference,"vehicle":source_plate})];
            automation.apply_receiving_enrichment(&rows).await?;
            automation.apply_receiving_enrichment(&rows).await?;
            let review: bool = sqlx::query_scalar("SELECT plate_override_needs_review FROM receiving_visits WHERE id=$1")
                .bind(id).fetch_one(&pool).await?;
            assert_eq!(review,index!=0);
            let audit_count: i64 = sqlx::query_scalar("SELECT count(*) FROM audit_events
                WHERE resource_id=$1 AND action='receiving.dataman_plate_verified'")
                .bind(id.to_string()).fetch_one(&pool).await?;
            assert_eq!(audit_count,i64::from(index==0));
        }
        Ok(())
    }

    #[sqlx::test(migrations = "../../migrations")]
    #[ignore = "requires disposable PostgreSQL"]
    async fn missing_exit_review_resolves_only_after_source_exit(pool: PgPool) -> Result<(), Box<dyn std::error::Error>> {
        let reference = "QA-MISSING-EXIT";
        let id: Uuid = sqlx::query_scalar("INSERT INTO receiving_visits
            (official_gate_entry_ref,vehicle_number,supplier_display_name,material_display_name,created_by)
            VALUES ($1,'MH04HD8800','QA supplier','WASTE KRAFT','erp_automation') RETURNING id")
            .bind(reference).fetch_one(&pool).await?;
        sqlx::query("INSERT INTO erp_reconciliation_queue
            (table_name,erp_ref,local_ref,discrepancy_type,discrepancy_detail)
            VALUES ('GateInOut',$1,$2,'missing_exit','Exit unknown')")
            .bind(reference).bind(id.to_string()).execute(&pool).await?;
        let (manual_sync_tx, _) = broadcast::channel(1);
        let automation = ErpAutomation { pool: pool.clone(), erp: None, poll_interval_secs: 60, manual_sync_tx };
        let mut rows = [serde_json::json!({"doc_id":reference,"exited_at":null})];
        automation.apply_receiving_enrichment(&rows).await?;
        let status: String = sqlx::query_scalar("SELECT status FROM erp_reconciliation_queue WHERE local_ref=$1")
            .bind(id.to_string()).fetch_one(&pool).await?;
        assert_eq!(status, "open");
        rows[0]["exited_at"] = serde_json::json!(Utc::now());
        automation.apply_receiving_enrichment(&rows).await?;
        automation.apply_receiving_enrichment(&rows).await?;
        let (status, actor): (String, Option<String>) = sqlx::query_as(
            "SELECT status,resolved_by FROM erp_reconciliation_queue WHERE local_ref=$1")
            .bind(id.to_string()).fetch_one(&pool).await?;
        assert_eq!(status, "resolved");
        assert_eq!(actor.as_deref(), Some("erp_automation"));
        Ok(())
    }

    #[sqlx::test(migrations = "../../migrations")]
    #[ignore = "requires disposable PostgreSQL"]
    async fn dataman_grn_is_flagged_but_not_recorded_until_qc_acceptance(
        pool: PgPool,
    ) -> Result<(), Box<dyn std::error::Error>> {
        let gate_ref = format!("QA-C3-{}", Uuid::now_v7());
        let visit_id: Uuid = sqlx::query_scalar(
            "INSERT INTO receiving_visits
                (official_gate_entry_ref, vehicle_number, supplier_display_name, material_display_name,
                 created_by, qc_status, exit_status, arrived_at)
             VALUES ($1,'MH20AB1234','QA supplier','WASTE KRAFT','erp_automation','pending','on_premises',now())
             RETURNING id",
        )
        .bind(&gate_ref)
        .fetch_one(&pool)
        .await?;
        let (manual_sync_tx, _) = broadcast::channel(1);
        let automation = ErpAutomation {
            pool: pool.clone(),
            erp: None,
            poll_interval_secs: 60,
            manual_sync_tx,
        };
        let rows = [serde_json::json!({
            "doc_id": gate_ref,
            "supplier": "QA supplier",
            "material": "WASTE KRAFT",
            "gross": "21000",
            "grn_ref": "QA-C3-GRN"
        })];

        automation.apply_receiving_enrichment(&rows).await?;
        let state: (String, Option<String>) = sqlx::query_as(
            "SELECT grn_status, official_grn_ref FROM receiving_visits WHERE id=$1",
        )
        .bind(visit_id)
        .fetch_one(&pool)
        .await?;
        assert_eq!(state, ("not_recorded".to_owned(), None));
        let flag_count: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM receiving_grn_exceptions
             WHERE visit_id=$1 AND grn_ref='QA-C3-GRN' AND state='source_recorded'",
        )
        .bind(visit_id)
        .fetch_one(&pool)
        .await?;
        assert_eq!(flag_count, 1);
        let denied = sqlx::query("UPDATE receiving_visits SET official_grn_ref='QA-C3-GRN' WHERE id=$1")
            .bind(visit_id).execute(&pool).await;
        assert!(denied.is_err(), "pre-QC GRN writes must fail at the database boundary");

        sqlx::query("UPDATE receiving_visits SET qc_status='accepted' WHERE id=$1")
            .bind(visit_id)
            .execute(&pool)
            .await?;
        automation.apply_receiving_enrichment(&rows).await?;
        let status: String =
            sqlx::query_scalar("SELECT grn_status FROM receiving_visits WHERE id=$1")
                .bind(visit_id)
                .fetch_one(&pool)
                .await?;
        assert_eq!(status, "reference_recorded");
        Ok(())
    }
}
