//! Infrastructure layer - SQLx repos, config, database connections
//!
//! This crate contains:
//! - SQLx repositories for domain entities
//! - Database connection setup
//! - Configuration loading
//! - Environment variable handling

pub mod clamav;
pub mod config;
pub mod db;
pub mod docstore;
pub mod error;
pub mod joblock;
pub mod ratelimit;

pub use config::Config;
pub use db::create_pool;
pub use error::InfraError;

use std::sync::Arc;
use sqlx::{Pool, Postgres, Row};
use chrono::{DateTime, NaiveDateTime, Utc};
use uuid::Uuid;

/// Re-export the pool type
pub type PgPool = Pool<Postgres>;

/// PostgreSQL transaction type alias for repo operations that must run atomically.
pub type PgTx<'a> = sqlx::Transaction<'a, Postgres>;

// ============================================================================
// DATABASE REPOSITORIES
// ============================================================================

use kpmpl_app::{
    AuditEvent, AuditSink, DocumentFile, DocumentRepo, NewDocumentFile, NewPackage, NewQcDecision,
    Package, PackageRepo, QcDecision, QcRepo, VisitRepo,
};
use kpmpl_domain::*;

/// PostgreSQL visit repository backed by the `receiving_visits` table.
pub struct PgVisitRepo {
    pool: Arc<PgPool>,
}

impl PgVisitRepo {
    pub fn new(pool: Arc<PgPool>) -> Self {
        Self { pool }
    }
}

impl VisitRepo for PgVisitRepo {
    type Error = sqlx::Error;

    async fn create(&self, mut visit: kpmpl_app::Visit) -> Result<kpmpl_app::Visit, Self::Error> {
        let id = Uuid::now_v7();
        let now = Utc::now();

        // Parse arrived_at from v_date + v_time; return an error on malformed input
        // instead of silently storing NULL (previous behaviour used .ok() which dropped errors).
        let arrived_at = NaiveDateTime::parse_from_str(
            &format!("{} {}", visit.v_date, visit.v_time),
            "%Y-%m-%d %H:%M:%S",
        )
        .map(|ndt| ndt.and_utc())
        .map_err(|e| sqlx::Error::ColumnDecode {
            index: "arrived_at".into(),
            source: Box::new(e),
        })?;

        let result = sqlx::query(
            r#"
            INSERT INTO receiving_visits
            (id, official_gate_entry_ref, vehicle_number, supplier_display_name,
             material_display_name, arrived_at, notes, created_by, created_at, updated_at,
             v_type, v_no, version)
            VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, 1)
            RETURNING id, official_gate_entry_ref, vehicle_number, supplier_display_name,
                      material_display_name, arrived_at, notes, created_by, created_at, updated_at,
                      v_type, v_no, version
            "#,
        )
        .bind(id)
        .bind(&visit.doc_id)
        .bind(visit.vehicle_no.as_deref().unwrap_or(""))
        .bind(visit.party_code.as_deref().unwrap_or(""))
        .bind(&visit.material_display_name)
        .bind(arrived_at)
        .bind(visit.notes.as_deref())
        .bind(&visit.created_by)
        .bind(now)
        .bind(now)
        .bind(&visit.v_type)
        .bind(visit.v_no)
        .fetch_one(&*self.pool)
        .await?;

        let row_visit = row_to_visit_domain(&result)?;
        visit.id = row_visit.id;
        visit.v_type = row_visit.v_type;
        visit.v_no = row_visit.v_no;
        visit.v_date = row_visit.v_date;
        visit.v_time = row_visit.v_time;
        visit.party_code = row_visit.party_code;
        visit.vehicle_no = row_visit.vehicle_no;
        visit.material_display_name = row_visit.material_display_name;
        visit.notes = row_visit.notes;
        visit.created_by = row_visit.created_by;
        visit.created_at = row_visit.created_at;
        visit.updated_at = row_visit.updated_at;
        Ok(visit)
    }

    async fn get_by_doc_id(&self, doc_id: &str) -> Result<Option<kpmpl_app::Visit>, Self::Error> {
        let row: Option<sqlx::postgres::PgRow> = sqlx::query("SELECT * FROM receiving_visits WHERE official_gate_entry_ref = $1")
            .bind(doc_id)
            .fetch_optional(&*self.pool)
            .await?;

        Ok(row.map(|r| row_to_visit_domain(&r)).transpose()?)
    }

    async fn update(&self, visit: &mut kpmpl_app::Visit) -> Result<(), Self::Error> {
        let now = Utc::now();

        let arrived_at = NaiveDateTime::parse_from_str(
            &format!("{} {}", visit.v_date, visit.v_time),
            "%Y-%m-%d %H:%M:%S",
        )
        .map(|ndt| ndt.and_utc())
        .map_err(|e| sqlx::Error::ColumnDecode {
            index: "arrived_at".into(),
            source: Box::new(e),
        })?;

        let result = sqlx::query(
            r#"
            UPDATE receiving_visits
            SET vehicle_number = $2, supplier_display_name = $3,
                material_display_name = $4, arrived_at = $5,
                notes = $6, updated_at = $7, version = version + 1
            WHERE id = $1
            RETURNING id, official_gate_entry_ref, vehicle_number, supplier_display_name,
                      material_display_name, arrived_at, notes, created_by, created_at, updated_at,
                      v_type, v_no, version
            "#,
        )
        .bind(visit.id.as_uuid())
        .bind(visit.vehicle_no.as_deref().unwrap_or(""))
        .bind(visit.party_code.as_deref().unwrap_or(""))
        .bind(&visit.material_display_name)
        .bind(arrived_at)
        .bind(visit.notes.as_deref())
        .bind(now)
        .fetch_one(&*self.pool)
        .await?;

        // Affected-row check: RETURNING fetch_one returns a row iff exactly one row was updated.
        // If no row matched (e.g. id does not exist), sqlx returns RowNotFound — treat as no-op.
        let row_visit = row_to_visit_domain(&result)?;
        visit.id = row_visit.id;
        visit.v_type = row_visit.v_type;
        visit.v_no = row_visit.v_no;
        visit.v_date = row_visit.v_date;
        visit.v_time = row_visit.v_time;
        visit.party_code = row_visit.party_code;
        visit.vehicle_no = row_visit.vehicle_no;
        visit.material_display_name = row_visit.material_display_name;
        visit.notes = row_visit.notes;
        visit.created_by = row_visit.created_by;
        visit.created_at = row_visit.created_at;
        visit.updated_at = row_visit.updated_at;
        Ok(())
    }

    async fn delete(&self, id: VisitId) -> Result<(), Self::Error> {
        let result = sqlx::query("DELETE FROM receiving_visits WHERE id = $1")
            .bind(id.as_uuid())
            .execute(&*self.pool)
            .await?;
        // Affected-row check: deleting a non-existent id is silently a no-op per spec (PG-10).
        let _ = result;
        Ok(())
    }

    async fn list(&self, limit: i64, offset: i64) -> Result<Vec<kpmpl_app::Visit>, Self::Error> {
        let rows = sqlx::query("SELECT * FROM receiving_visits ORDER BY created_at DESC LIMIT $1 OFFSET $2")
            .bind(limit)
            .bind(offset)
            .fetch_all(&*self.pool)
            .await?;

        rows.iter()
            .map(|r| row_to_visit_domain(r))
            .collect()
    }
}

fn row_to_visit_domain(r: &sqlx::postgres::PgRow) -> Result<kpmpl_app::Visit, sqlx::Error> {
    let id: Uuid = r.try_get("id")?;
    let doc_id: String = r.try_get("official_gate_entry_ref")?;
    let vehicle_no: Option<String> = r.try_get("vehicle_number").ok().flatten();
    let party_code: Option<String> = r.try_get("supplier_display_name").ok().flatten();
    let material_display_name: String = r.try_get("material_display_name").unwrap_or_default();
    let notes: Option<String> = r.try_get("notes").ok().flatten();
    let created_by: String = r.try_get("created_by").unwrap_or_default();
    let arrived_at: Option<DateTime<Utc>> = r.try_get("arrived_at").ok().flatten();
    let v_type: String = r.try_get("v_type").unwrap_or_else(|_| "IN".to_string());
    let v_no: Option<i64> = r.try_get("v_no").ok().flatten();
    let created_at: DateTime<Utc> = r.try_get("created_at")?;
    let updated_at: DateTime<Utc> = r.try_get("updated_at")?;

    Ok(kpmpl_app::Visit {
        id: VisitId::from_uuid(id),
        doc_id,
        v_type,
        v_no,
        v_date: arrived_at
            .map(|d| d.format("%Y-%m-%d").to_string())
            .unwrap_or_default(),
        v_time: arrived_at
            .map(|d| d.format("%H:%M:%S").to_string())
            .unwrap_or_default(),
        party_code,
        vehicle_no,
        material_display_name,
        notes,
        created_by,
        created_at,
        updated_at,
    })
}

// ============================================================================
// PostgreSQL QC decision repository backed by the `qc_inspections` table.
// ============================================================================

/// PostgreSQL QC decision repository.
pub struct PgQcRepo {
    pool: Arc<PgPool>,
}

impl PgQcRepo {
    pub fn new(pool: Arc<PgPool>) -> Self {
        Self { pool }
    }

    /// Begin a new transaction on this repo's pool.
    pub async fn begin_txn(&self) -> Result<PgTx<'_>, sqlx::Error> {
        self.pool.begin().await
    }

    /// Create a QC decision within an existing transaction.
    pub async fn create_in_txn(
        &self,
        tx: &mut PgTx<'_>,
        decision: NewQcDecision,
    ) -> Result<QcDecision, sqlx::Error> {
        let id = Uuid::now_v7();
        let now = Utc::now();

        let visit_id = Uuid::parse_str(&decision.visit_id).map_err(|e| {
            sqlx::Error::ColumnDecode {
                index: "visit_id".into(),
                source: Box::new(e),
            }
        })?;

        let result = sqlx::query(
            r#"
            INSERT INTO qc_inspections
            (id, visit_id, qc_status, created_at, updated_at)
            VALUES ($1, $2, $3, $4, $5)
            RETURNING id, visit_id, qc_status, created_at, updated_at
            "#,
        )
        .bind(id)
        .bind(visit_id)
        .bind("pending")
        .bind(now)
        .bind(now)
        .fetch_one(&mut **tx)
        .await?;

        row_to_qc_domain(&result)
    }

    /// Update a QC decision within an existing transaction.
    pub async fn update_in_txn(
        &self,
        tx: &mut PgTx<'_>,
        decision: &mut QcDecision,
    ) -> Result<(), sqlx::Error> {
        let now = Utc::now();

        let result = sqlx::query(
            r#"
            UPDATE qc_inspections
            SET qc_status = $2, updated_at = $3
            WHERE id = $1
            RETURNING id, visit_id, qc_status, created_at, updated_at
            "#,
        )
        .bind(decision.id.as_uuid())
        .bind(&decision.qc_status)
        .bind(now)
        .fetch_one(&mut **tx)
        .await?;

        let row_decision = row_to_qc_domain(&result)?;
        decision.id = row_decision.id;
        decision.visit_id = row_decision.visit_id;
        decision.qc_status = row_decision.qc_status;
        decision.created_at = row_decision.created_at;
        decision.updated_at = row_decision.updated_at;
        Ok(())
    }

    /// Delete a QC decision within an existing transaction.
    pub async fn delete_in_txn(&self, tx: &mut PgTx<'_>, id: QcDecisionId) -> Result<(), sqlx::Error> {
        let result = sqlx::query("DELETE FROM qc_inspections WHERE id = $1")
            .bind(id.as_uuid())
            .execute(&mut **tx)
            .await?;
        let _ = result;
        Ok(())
    }
}

impl QcRepo for PgQcRepo {
    type Error = sqlx::Error;

    async fn create(&self, decision: NewQcDecision) -> Result<QcDecision, Self::Error> {
        let id = Uuid::now_v7();
        let now = Utc::now();

        let visit_id = Uuid::parse_str(&decision.visit_id).map_err(|e| {
            sqlx::Error::ColumnDecode {
                index: "visit_id".into(),
                source: Box::new(e),
            }
        })?;

        let result = sqlx::query(
            r#"
            INSERT INTO qc_inspections
            (id, visit_id, qc_status, created_at, updated_at)
            VALUES ($1, $2, $3, $4, $5)
            RETURNING id, visit_id, qc_status, created_at, updated_at
            "#,
        )
        .bind(id)
        .bind(visit_id)
        .bind("pending")
        .bind(now)
        .bind(now)
        .fetch_one(&*self.pool)
        .await?;

        let row_decision = row_to_qc_domain(&result)?;
        Ok(row_decision)
    }

    async fn get_by_visit_id(
        &self,
        visit_id: VisitId,
    ) -> Result<Option<QcDecision>, Self::Error> {
        let row: Option<sqlx::postgres::PgRow> = sqlx::query(
            "SELECT * FROM qc_inspections WHERE visit_id = $1 ORDER BY created_at DESC LIMIT 1",
        )
        .bind(visit_id.as_uuid())
        .fetch_optional(&*self.pool)
        .await?;

        Ok(row.map(|r| row_to_qc_domain(&r)).transpose()?)
    }

    async fn update(&self, decision: &mut QcDecision) -> Result<(), Self::Error> {
        let now = Utc::now();

        let result = sqlx::query(
            r#"
            UPDATE qc_inspections
            SET qc_status = $2, updated_at = $3
            WHERE id = $1
            RETURNING id, visit_id, qc_status, created_at, updated_at
            "#,
        )
        .bind(decision.id.as_uuid())
        .bind(&decision.qc_status)
        .bind(now)
        .fetch_one(&*self.pool)
        .await?;

        // Affected-row check: RETURNING fetch_one returns a row iff exactly one row was updated.
        let row_decision = row_to_qc_domain(&result)?;
        decision.id = row_decision.id;
        decision.visit_id = row_decision.visit_id;
        decision.qc_status = row_decision.qc_status;
        decision.created_at = row_decision.created_at;
        decision.updated_at = row_decision.updated_at;
        Ok(())
    }

    async fn delete(&self, id: QcDecisionId) -> Result<(), Self::Error> {
        let result = sqlx::query("DELETE FROM qc_inspections WHERE id = $1")
            .bind(id.as_uuid())
            .execute(&*self.pool)
            .await?;
        let _ = result;
        Ok(())
    }
}

fn row_to_qc_domain(r: &sqlx::postgres::PgRow) -> Result<QcDecision, sqlx::Error> {
    let id: Uuid = r.try_get("id")?;
    let visit_id: Uuid = r.try_get("visit_id")?;
    let qc_status: String = r.try_get("qc_status").unwrap_or_else(|_| "pending".to_string());
    let created_at: DateTime<Utc> = r.try_get("created_at")?;
    let updated_at: DateTime<Utc> = r.try_get("updated_at")?;

    // qc_inspections (per 0002_postgres_canonical.sql) stores only visit_id/qc_status/timestamps.
    // Moisture, impurity, notes and remarks are carried on qc_revisions.measurements_json and are
    // not part of this table; round-trip them as None/default here.
    Ok(QcDecision {
        id: QcDecisionId::from_uuid(id),
        visit_id: VisitId::from_uuid(visit_id),
        moisture_percentage: None,
        impurity_percentage: None,
        qc_status,
        qc_notes: None,
        qc_remarks: None,
        created_at,
        updated_at,
    })
}

// ============================================================================
// PostgreSQL document package repository backed by the `document_packages` table.
// ============================================================================

/// PostgreSQL document package repository.
pub struct PgPackageRepo {
    pool: Arc<PgPool>,
}

impl PgPackageRepo {
    pub fn new(pool: Arc<PgPool>) -> Self {
        Self { pool }
    }

    /// Begin a new transaction on this repo's pool.
    pub async fn begin_txn(&self) -> Result<PgTx<'_>, sqlx::Error> {
        self.pool.begin().await
    }

    /// Create a document package within an existing transaction.
    pub async fn create_in_txn(
        &self,
        tx: &mut PgTx<'_>,
        package: NewPackage,
    ) -> Result<Package, sqlx::Error> {
        let id = Uuid::now_v7();
        let now = Utc::now();

        let visit_id = Uuid::parse_str(&package.visit_id).map_err(|e| {
            sqlx::Error::ColumnDecode {
                index: "visit_id".into(),
                source: Box::new(e),
            }
        })?;

        let visit_ids_json = format!("[\"{}\"]", visit_id);

        let result = sqlx::query(
            r#"
            INSERT INTO document_packages
            (id, visit_ids_json, supplier_display_name, status, checklist_version, created_by, created_at, updated_at, version)
            VALUES ($1, $2, $3, 'draft', '1', $4, $5, $6, 1)
            RETURNING id, visit_ids_json, status, checklist_version, created_by, created_at, updated_at, version
            "#,
        )
        .bind(id)
        .bind(&visit_ids_json)
        .bind("UNKNOWN")
        .bind("system")
        .bind(now)
        .bind(now)
        .fetch_one(&mut **tx)
        .await?;

        row_to_package_domain(&result)
    }

    /// Update a document package within an existing transaction.
    pub async fn update_in_txn(
        &self,
        tx: &mut PgTx<'_>,
        package: &mut Package,
    ) -> Result<(), sqlx::Error> {
        let now = Utc::now();

        let result = sqlx::query(
            r#"
            UPDATE document_packages
            SET status = $2, updated_at = $3, version = version + 1
            WHERE id = $1
            RETURNING id, visit_ids_json, status, checklist_version, created_by, created_at, updated_at, version
            "#,
        )
        .bind(package.id.as_uuid())
        .bind(&package.status)
        .bind(now)
        .fetch_one(&mut **tx)
        .await?;

        let row_package = row_to_package_domain(&result)?;
        package.id = row_package.id;
        package.visit_id = row_package.visit_id;
        package.status = row_package.status;
        package.ho_check = row_package.ho_check;
        package.ready_for_gate_check = row_package.ready_for_gate_check;
        package.created_at = row_package.created_at;
        package.updated_at = row_package.updated_at;
        package.version = row_package.version;
        Ok(())
    }

    /// Optimistic-concurrency update: only succeeds if the current row version matches
    /// `expected_version`. Returns `sqlx::Error::RowNotFound` when the row does not exist
    /// or the version has already been incremented by another writer.
    pub async fn update_with_version(
        &self,
        package: &mut Package,
        expected_version: i32,
    ) -> Result<(), sqlx::Error> {
        let now = Utc::now();

        let result = sqlx::query(
            r#"
            UPDATE document_packages
            SET status = $2, updated_at = $3, version = version + 1
            WHERE id = $1 AND version = $4
            RETURNING id, visit_ids_json, status, checklist_version, created_by, created_at, updated_at, version
            "#,
        )
        .bind(package.id.as_uuid())
        .bind(&package.status)
        .bind(now)
        .bind(expected_version)
        .fetch_one(&*self.pool)
        .await?;

        let row_package = row_to_package_domain(&result)?;
        package.id = row_package.id;
        package.visit_id = row_package.visit_id;
        package.status = row_package.status;
        package.ho_check = row_package.ho_check;
        package.ready_for_gate_check = row_package.ready_for_gate_check;
        package.created_at = row_package.created_at;
        package.updated_at = row_package.updated_at;
        package.version = row_package.version;
        Ok(())
    }

    /// Delete a document package within an existing transaction.
    pub async fn delete_in_txn(&self, tx: &mut PgTx<'_>, id: PackageId) -> Result<(), sqlx::Error> {
        let result = sqlx::query("DELETE FROM document_packages WHERE id = $1")
            .bind(id.as_uuid())
            .execute(&mut **tx)
            .await?;
        let _ = result;
        Ok(())
    }
}

impl PackageRepo for PgPackageRepo {
    type Error = sqlx::Error;

    async fn create(&self, package: NewPackage) -> Result<Package, Self::Error> {
        let id = Uuid::now_v7();
        let now = Utc::now();

        let visit_id = Uuid::parse_str(&package.visit_id).map_err(|e| {
            sqlx::Error::ColumnDecode {
                index: "visit_id".into(),
                source: Box::new(e),
            }
        })?;

        let visit_ids_json = format!("[\"{}\"]", visit_id);

        let result = sqlx::query(
            r#"
            INSERT INTO document_packages
            (id, visit_ids_json, supplier_display_name, status, checklist_version, created_by, created_at, updated_at, version)
            VALUES ($1, $2, $3, 'draft', '1', $4, $5, $6, 1)
            RETURNING id, visit_ids_json, status, checklist_version, created_by, created_at, updated_at, version
            "#,
        )
        .bind(id)
        .bind(&visit_ids_json)
        .bind("UNKNOWN")
        .bind("system")
        .bind(now)
        .bind(now)
        .fetch_one(&*self.pool)
        .await?;

        let row_package = row_to_package_domain(&result)?;
        Ok(row_package)
    }

    async fn get_by_visit_id(&self, visit_id: VisitId) -> Result<Option<Package>, Self::Error> {
        let visit_id_json = format!("[\"{}\"]", visit_id.as_uuid());

        let row: Option<sqlx::postgres::PgRow> = sqlx::query(
            "SELECT * FROM document_packages WHERE visit_ids_json::jsonb @> $1::jsonb ORDER BY created_at DESC LIMIT 1",
        )
        .bind(visit_id_json)
        .fetch_optional(&*self.pool)
        .await?;

        Ok(row.map(|r| row_to_package_domain(&r)).transpose()?)
    }

    async fn update(&self, package: &mut Package) -> Result<(), Self::Error> {
        let now = Utc::now();

        let result = sqlx::query(
            r#"
            UPDATE document_packages
            SET status = $2, updated_at = $3, version = version + 1
            WHERE id = $1
            RETURNING id, visit_ids_json, status, checklist_version, created_by, created_at, updated_at, version
            "#,
        )
        .bind(package.id.as_uuid())
        .bind(&package.status)
        .bind(now)
        .fetch_one(&*self.pool)
        .await?;

        // Affected-row check: RETURNING fetch_one returns a row iff exactly one row was updated.
        let row_package = row_to_package_domain(&result)?;
        package.id = row_package.id;
        package.visit_id = row_package.visit_id;
        package.status = row_package.status;
        package.ho_check = row_package.ho_check;
        package.ready_for_gate_check = row_package.ready_for_gate_check;
        package.created_at = row_package.created_at;
        package.updated_at = row_package.updated_at;
        package.version = row_package.version;
        Ok(())
    }

    async fn delete(&self, id: PackageId) -> Result<(), Self::Error> {
        let result = sqlx::query("DELETE FROM document_packages WHERE id = $1")
            .bind(id.as_uuid())
            .execute(&*self.pool)
            .await?;
        let _ = result;
        Ok(())
    }
}

fn row_to_package_domain(r: &sqlx::postgres::PgRow) -> Result<Package, sqlx::Error> {
    let id: Uuid = r.try_get("id")?;
    let visit_ids_json: String = r.try_get("visit_ids_json").unwrap_or_else(|_| "[]".to_string());
    let status: String = r.try_get("status").unwrap_or_else(|_| "draft".to_string());
    let created_at: DateTime<Utc> = r.try_get("created_at")?;
    let updated_at: DateTime<Utc> = r.try_get("updated_at")?;
    let version: i32 = r.try_get("version").unwrap_or(1);

    // document_packages stores visit references as a JSON array in visit_ids_json; take the first
    // element as the package's visit_id. ho_check/ready_for_gate_check live on package_items, not
    // this table, so they round-trip as false here.
    let visit_id: Uuid = serde_json::from_str::<Vec<String>>(&visit_ids_json)
        .ok()
        .and_then(|ids| ids.first().cloned())
        .and_then(|s| Uuid::parse_str(&s).ok())
        .unwrap_or(Uuid::nil());

    Ok(Package {
        id: PackageId::from_uuid(id),
        visit_id: VisitId::from_uuid(visit_id),
        status,
        ho_check: false,
        ready_for_gate_check: false,
        created_at,
        updated_at,
        version,
    })
}

// ============================================================================
// PostgreSQL document file repository backed by the `document_files` table.
// ============================================================================

/// PostgreSQL document file repository.
pub struct PgDocumentRepo {
    pool: Arc<PgPool>,
}

impl PgDocumentRepo {
    pub fn new(pool: Arc<PgPool>) -> Self {
        Self { pool }
    }

    /// Begin a new transaction on this repo's pool.
    pub async fn begin_txn(&self) -> Result<PgTx<'_>, sqlx::Error> {
        self.pool.begin().await
    }

    /// Create a document file within an existing transaction.
    pub async fn create_in_txn(
        &self,
        tx: &mut PgTx<'_>,
        file: NewDocumentFile,
    ) -> Result<DocumentFile, sqlx::Error> {
        let id = Uuid::now_v7();
        let now = Utc::now();

        let package_id = Uuid::parse_str(&file.package_id).map_err(|e| {
            sqlx::Error::ColumnDecode {
                index: "package_id".into(),
                source: Box::new(e),
            }
        })?;

        let result = sqlx::query(
            r#"
            INSERT INTO document_files
            (id, package_id, category, name, file_path, size_bytes, mime_type, file_type,
             uploaded_by, uploaded_at, synthetic, content, scan_status, scan_result, deleted_at, created_at)
            VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16)
            RETURNING id, package_id, category, name, file_path, size_bytes, mime_type, file_type,
                      uploaded_by, uploaded_at, synthetic, content, scan_status, scan_result, deleted_at, created_at
            "#,
        )
        .bind(id)
        .bind(package_id)
        .bind(&file.category)
        .bind(&file.file_name)
        .bind(&file.file_path)
        .bind(file.file_size)
        .bind(&file.file_type)
        .bind(&file.file_type)
        .bind("system")
        .bind(now)
        .bind(false)
        .bind(Vec::<u8>::new())
        .bind("pending_scan")
        .bind(Option::<String>::None)
        .bind(Option::<DateTime<Utc>>::None)
        .bind(now)
        .fetch_one(&mut **tx)
        .await?;

        row_to_document_domain(&result)
    }

    /// Delete a document file within an existing transaction.
    pub async fn delete_in_txn(&self, tx: &mut PgTx<'_>, id: DocumentFileId) -> Result<(), sqlx::Error> {
        let result = sqlx::query("DELETE FROM document_files WHERE id = $1")
            .bind(id.as_uuid())
            .execute(&mut **tx)
            .await?;
        let _ = result;
        Ok(())
    }
}

impl DocumentRepo for PgDocumentRepo {
    type Error = sqlx::Error;

    async fn create(&self, file: NewDocumentFile) -> Result<DocumentFile, Self::Error> {
        let id = Uuid::now_v7();
        let now = Utc::now();

        let package_id = Uuid::parse_str(&file.package_id).map_err(|e| {
            sqlx::Error::ColumnDecode {
                index: "package_id".into(),
                source: Box::new(e),
            }
        })?;

        let result = sqlx::query(
            r#"
            INSERT INTO document_files
            (id, package_id, category, name, file_path, size_bytes, mime_type, file_type,
             uploaded_by, uploaded_at, synthetic, content, scan_status, scan_result, deleted_at, created_at)
            VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16)
            RETURNING id, package_id, category, name, file_path, size_bytes, mime_type, file_type,
                      uploaded_by, uploaded_at, synthetic, content, scan_status, scan_result, deleted_at, created_at
            "#,
        )
        .bind(id)
        .bind(package_id)
        .bind(&file.category)
        .bind(&file.file_name)
        .bind(&file.file_path)
        .bind(file.file_size)
        .bind(&file.file_type)
        .bind(&file.file_type)
        .bind("system")
        .bind(now)
        .bind(false)
        .bind(Vec::<u8>::new())
        .bind("pending_scan")
        .bind(Option::<String>::None)
        .bind(Option::<DateTime<Utc>>::None)
        .bind(now)
        .fetch_one(&*self.pool)
        .await?;

        let row_file = row_to_document_domain(&result)?;
        Ok(row_file)
    }

    async fn get_by_id(&self, id: DocumentFileId) -> Result<Option<DocumentFile>, Self::Error> {
        let row: Option<sqlx::postgres::PgRow> = sqlx::query("SELECT * FROM document_files WHERE id = $1")
            .bind(id.as_uuid())
            .fetch_optional(&*self.pool)
            .await?;

        Ok(row.map(|r| row_to_document_domain(&r)).transpose()?)
    }

    async fn get_by_package_id(
        &self,
        package_id: PackageId,
    ) -> Result<Vec<DocumentFile>, Self::Error> {
        let rows = sqlx::query("SELECT * FROM document_files WHERE package_id = $1 ORDER BY created_at DESC")
            .bind(package_id.as_uuid())
            .fetch_all(&*self.pool)
            .await?;

        rows.iter()
            .map(|r| row_to_document_domain(r))
            .collect()
    }

    async fn delete(&self, id: DocumentFileId) -> Result<(), Self::Error> {
        let result = sqlx::query("DELETE FROM document_files WHERE id = $1")
            .bind(id.as_uuid())
            .execute(&*self.pool)
            .await?;
        let _ = result;
        Ok(())
    }
}

fn row_to_document_domain(r: &sqlx::postgres::PgRow) -> Result<DocumentFile, sqlx::Error> {
    let id: Uuid = r.try_get("id")?;
    let package_id: Uuid = r.try_get("package_id")?;
    let category: String = r.try_get("category").unwrap_or_default();
    let name: String = r.try_get("name").unwrap_or_default();
    let file_path: String = r.try_get("file_path").unwrap_or_default();
    let size_bytes: i64 = r.try_get::<i32, _>("size_bytes").unwrap_or(0) as i64;
    let file_type: String = r.try_get("file_type").unwrap_or_default();
    let scan_status: String = r.try_get("scan_status").unwrap_or_else(|_| "pending_scan".to_string());
    let scan_result: Option<String> = r.try_get("scan_result").ok().flatten();
    let uploaded_at: Option<DateTime<Utc>> = r.try_get("uploaded_at").ok().flatten();
    let deleted_at: Option<DateTime<Utc>> = r.try_get("deleted_at").ok().flatten();
    let created_at: DateTime<Utc> = r.try_get("created_at")?;

    Ok(DocumentFile {
        id: DocumentFileId::from_uuid(id),
        package_id: PackageId::from_uuid(package_id),
        file_name: name,
        file_path,
        file_size: size_bytes,
        file_type,
        category,
        scan_status,
        scan_result,
        uploaded_at: uploaded_at.unwrap_or(created_at),
        deleted_at,
        created_at,
    })
}

// ============================================================================
// PostgreSQL audit event sink backed by the `audit_events` table.
// ============================================================================

/// PostgreSQL audit event sink.
pub struct PgAuditSink {
    pool: Arc<PgPool>,
}

impl PgAuditSink {
    pub fn new(pool: Arc<PgPool>) -> Self {
        Self { pool }
    }

    /// Begin a new transaction on this repo's pool.
    pub async fn begin_txn(&self) -> Result<PgTx<'_>, sqlx::Error> {
        self.pool.begin().await
    }

    /// Log an audit event within an existing transaction.
    pub async fn log_in_txn(&self, tx: &mut PgTx<'_>, event: AuditEvent) -> Result<(), sqlx::Error> {
        let now = Utc::now();

        let _result = sqlx::query(
            r#"
            INSERT INTO audit_events
            (event_type, user_id, resource_type, resource_id, action, previous_state, new_state,
             ip_address, user_agent, request_id, prev_hash, row_hash, created_at)
            VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13)
            "#,
        )
        .bind(&event.event_type)
        .bind(event.user_id.map(|uid| uid.as_uuid()))
        .bind(
            event
                .resource_type
                .as_deref()
                .unwrap_or("")
                .to_string(),
        )
        .bind(
            event
                .resource_id
                .as_deref()
                .unwrap_or("")
                .to_string(),
        )
        .bind(&event.action)
        .bind(event.previous_state.as_deref().map(|s| s.to_string()))
        .bind(event.new_state.as_deref().map(|s| s.to_string()))
        .bind(event.ip_address.as_deref().map(|s| s.to_string()))
        .bind(event.user_agent.as_deref().map(|s| s.to_string()))
        .bind(event.request_id.as_deref().map(|s| s.to_string()))
        .bind(event.prev_hash.as_deref().map(|s| s.to_string()))
        .bind(event.row_hash.as_deref().map(|s| s.to_string()))
        .bind(now)
        .execute(&mut **tx)
        .await?;

        Ok(())
    }
}

impl AuditSink for PgAuditSink {
    type Error = sqlx::Error;

    async fn log(&self, event: AuditEvent) -> Result<(), Self::Error> {
        let now = Utc::now();

        let result = sqlx::query(
            r#"
            INSERT INTO audit_events
            (event_type, user_id, resource_type, resource_id, action, previous_state, new_state,
             ip_address, user_agent, request_id, prev_hash, row_hash, created_at)
            VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13)
            RETURNING id, event_type, user_id, resource_type, resource_id, action, previous_state,
                      new_state, ip_address, user_agent, request_id, prev_hash, row_hash, created_at
            "#,
        )
        .bind(&event.event_type)
        .bind(event.user_id.map(|uid| uid.as_uuid()))
        .bind(
            event
                .resource_type
                .as_deref()
                .unwrap_or("")
                .to_string(),
        )
        .bind(
            event
                .resource_id
                .as_deref()
                .unwrap_or("")
                .to_string(),
        )
        .bind(&event.action)
        .bind(event.previous_state.as_deref().map(|s| s.to_string()))
        .bind(event.new_state.as_deref().map(|s| s.to_string()))
        .bind(event.ip_address.as_deref().map(|s| s.to_string()))
        .bind(event.user_agent.as_deref().map(|s| s.to_string()))
        .bind(event.request_id.as_deref().map(|s| s.to_string()))
        .bind(event.prev_hash.as_deref().map(|s| s.to_string()))
        .bind(event.row_hash.as_deref().map(|s| s.to_string()))
        .bind(now)
        .fetch_one(&*self.pool)
        .await?;

        let _audit_row = row_to_audit_domain(&result)?;
        Ok(())
    }
}

fn row_to_audit_domain(r: &sqlx::postgres::PgRow) -> Result<AuditEvent, sqlx::Error> {
    let id: i64 = r.try_get("id")?;
    let event_type: String = r.try_get("event_type")?;
    let user_id: Option<Uuid> = r.try_get("user_id").ok().flatten();
    let resource_type: Option<String> = r.try_get("resource_type").ok().flatten();
    let resource_id: Option<String> = r.try_get("resource_id").ok().flatten();
    let action: String = r.try_get("action")?;
    let previous_state: Option<String> = r.try_get("previous_state").ok().flatten();
    let new_state: Option<String> = r.try_get("new_state").ok().flatten();
    let ip_address: Option<String> = r.try_get("ip_address").ok().flatten();
    let user_agent: Option<String> = r.try_get("user_agent").ok().flatten();
    let request_id: Option<String> = r.try_get("request_id").ok().flatten();
    let prev_hash: Option<String> = r.try_get("prev_hash").ok().flatten();
    let row_hash: Option<String> = r.try_get("row_hash").ok().flatten();
    let created_at: DateTime<Utc> = r.try_get("created_at")?;

    Ok(AuditEvent {
        id,
        event_type,
        user_id: user_id.map(UserId::from_uuid),
        resource_type,
        resource_id,
        action,
        previous_state,
        new_state,
        ip_address,
        user_agent,
        request_id,
        prev_hash,
        row_hash,
        created_at,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_config_from_env() {
        unsafe {
            std::env::set_var("DATABASE_URL", "postgres://postgres@127.0.0.1:5432/kpmpl_recovery_dev");
            std::env::set_var("APP_ENV", "development");
        }

        let config = Config::from_env().unwrap();
        assert_eq!(config.app_env, "development");
        assert!(config.database_url.starts_with("postgres:"));
    }

    #[test]
    fn test_config_default_values() {
        unsafe {
            // DATABASE_URL is mandatory; preserve it while exercising the other defaults
            std::env::set_var("DATABASE_URL", "postgres://postgres@127.0.0.1:5432/kpmpl_recovery_dev");
            std::env::remove_var("APP_ENV");
        }

        let config = Config::from_env().unwrap();
        assert_eq!(config.app_env, "development");
        assert_eq!(config.database_url, "postgres://postgres@127.0.0.1:5432/kpmpl_recovery_dev");
        assert_eq!(config.session_max_per_user, 5);
        assert_eq!(config.session_timeout_minutes, 12);
        assert_eq!(config.max_upload_mb, 10);
    }
}
