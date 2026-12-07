//! Application layer - use cases, ports, DTOs, error model
//!
//! This crate contains the application-level abstractions:
//! - Error types (13-code union)
//! - DTOs (data transfer objects)
//! - Use case traits (ports)
//! - Application services
#![allow(async_fn_in_trait)] // ports are used only inside this workspace

pub mod dto;
pub mod error;

pub use dto::*;
pub use error::AppError;

// ============================================================================
// USE CASE TRAITS (PORTS)
// ============================================================================

use kpmpl_domain::*;

/// Visit repository port
pub trait VisitRepo {
    type Error: std::error::Error + Send + Sync + 'static;

    async fn create(&self, visit: Visit) -> Result<Visit, Self::Error>;
    async fn get_by_doc_id(&self, doc_id: &str) -> Result<Option<Visit>, Self::Error>;
    async fn update(&self, visit: &mut Visit) -> Result<(), Self::Error>;
    async fn delete(&self, id: VisitId) -> Result<(), Self::Error>;
    async fn list(&self, limit: i64, offset: i64) -> Result<Vec<Visit>, Self::Error>;
}

/// QC decision repository port
pub trait QcRepo {
    type Error: std::error::Error + Send + Sync + 'static;

    async fn create(&self, decision: NewQcDecision) -> Result<QcDecision, Self::Error>;
    async fn get_by_visit_id(&self, visit_id: VisitId) -> Result<Option<QcDecision>, Self::Error>;
    async fn update(&self, decision: &mut QcDecision) -> Result<(), Self::Error>;
    async fn delete(&self, id: QcDecisionId) -> Result<(), Self::Error>;
}

/// Document package repository port
pub trait PackageRepo {
    type Error: std::error::Error + Send + Sync + 'static;

    async fn create(&self, package: NewPackage) -> Result<Package, Self::Error>;
    async fn get_by_visit_id(&self, visit_id: VisitId) -> Result<Option<Package>, Self::Error>;
    async fn update(&self, package: &mut Package) -> Result<(), Self::Error>;
    async fn delete(&self, id: PackageId) -> Result<(), Self::Error>;
}

/// Document file repository port
pub trait DocumentRepo {
    type Error: std::error::Error + Send + Sync + 'static;

    async fn create(&self, file: NewDocumentFile) -> Result<DocumentFile, Self::Error>;
    async fn get_by_id(&self, id: DocumentFileId) -> Result<Option<DocumentFile>, Self::Error>;
    async fn get_by_package_id(
        &self,
        package_id: PackageId,
    ) -> Result<Vec<DocumentFile>, Self::Error>;
    async fn delete(&self, id: DocumentFileId) -> Result<(), Self::Error>;
}

/// Audit event repository port
pub trait AuditSink {
    type Error: std::error::Error + Send + Sync + 'static;

    async fn log(&self, event: AuditEvent) -> Result<(), Self::Error>;
}

// ============================================================================
// USE CASES
// ============================================================================

/// Create a new receiving visit use case
pub struct CreateVisitUseCase<R, A> {
    visit_repo: R,
    audit_sink: A,
}

impl<R, A> CreateVisitUseCase<R, A>
where
    R: VisitRepo<Error = sqlx::Error>,
    A: AuditSink<Error = sqlx::Error>,
{
    pub fn new(visit_repo: R, audit_sink: A) -> Self {
        Self {
            visit_repo,
            audit_sink,
        }
    }

    pub async fn execute(&self, input: NewVisitInput) -> Result<VisitOutput, AppError> {
        // Create visit entity
        let visit = Visit::new(
            input.doc_id,
            input.v_type,
            input.v_no,
            input.v_date,
            input.v_time,
            input.party_code,
            input.vehicle_no,
            input.material_display_name.clone(),
            input.notes.clone(),
            input.created_by.clone(),
        );

        // Save to repository
        let visit = self.visit_repo.create(visit).await?;

        // Log audit event
        self.audit_sink
            .log(AuditEvent::new(
                Some(input.user_id),
                "ReceivingVisit",
                visit.id.as_uuid(),
                "create",
                None,
                Some(visit.to_json()),
            ))
            .await?;

        Ok(visit.into())
    }
}

// ============================================================================
// DTO TYPES
// ============================================================================

use serde::{Deserialize, Serialize};

/// New visit input
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NewVisitInput {
    pub user_id: UserId,
    pub doc_id: String,
    pub v_type: String,
    pub v_no: Option<i64>,
    pub v_date: String,
    pub v_time: String,
    pub party_code: Option<String>,
    pub vehicle_no: Option<String>,
    pub material_display_name: String,
    pub notes: Option<String>,
    pub created_by: String,
}

/// Visit output
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VisitOutput {
    pub id: String,
    pub doc_id: String,
    pub v_type: String,
    pub v_no: Option<i64>,
    pub v_date: String,
    pub v_time: String,
    pub party_code: Option<String>,
    pub vehicle_no: Option<String>,
    pub material_display_name: String,
    pub notes: Option<String>,
    pub created_by: String,
    pub created_at: String,
    pub updated_at: String,
}

impl From<Visit> for VisitOutput {
    fn from(visit: Visit) -> Self {
        Self {
            id: visit.id.as_uuid().to_string(),
            doc_id: visit.doc_id.clone(),
            v_type: visit.v_type.clone(),
            v_no: visit.v_no,
            v_date: visit.v_date,
            v_time: visit.v_time,
            party_code: visit.party_code,
            vehicle_no: visit.vehicle_no,
            material_display_name: visit.material_display_name,
            notes: visit.notes,
            created_by: visit.created_by,
            created_at: visit.created_at.to_rfc3339(),
            updated_at: visit.updated_at.to_rfc3339(),
        }
    }
}

// ============================================================================
// BASIC ENTITIES (for now - will be moved to domain later)
// ============================================================================

use chrono::{DateTime, Utc};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Visit {
    pub id: VisitId,
    pub doc_id: String,
    pub v_type: String,
    pub v_no: Option<i64>,
    pub v_date: String,
    pub v_time: String,
    pub party_code: Option<String>,
    pub vehicle_no: Option<String>,
    pub material_display_name: String,
    pub notes: Option<String>,
    pub created_by: String,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

impl Visit {
    #[allow(clippy::too_many_arguments)] // mirrors the DataMan visit header columns
    pub fn new(
        doc_id: String,
        v_type: String,
        v_no: Option<i64>,
        v_date: String,
        v_time: String,
        party_code: Option<String>,
        vehicle_no: Option<String>,
        material_display_name: String,
        notes: Option<String>,
        created_by: String,
    ) -> Self {
        let now = Utc::now();
        Self {
            id: VisitId::new(),
            doc_id,
            v_type,
            v_no,
            v_date,
            v_time,
            party_code,
            vehicle_no,
            material_display_name,
            notes,
            created_by,
            created_at: now,
            updated_at: now,
        }
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string(self).unwrap_or_default()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QcDecision {
    pub id: QcDecisionId,
    pub visit_id: VisitId,
    pub moisture_percentage: Option<f64>,
    pub impurity_percentage: Option<f64>,
    pub qc_status: String,
    pub qc_notes: Option<String>,
    pub qc_remarks: Option<String>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Package {
    pub id: PackageId,
    pub visit_id: VisitId,
    pub status: String,
    pub ho_check: bool,
    pub ready_for_gate_check: bool,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub version: i32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DocumentFile {
    pub id: DocumentFileId,
    pub package_id: PackageId,
    pub file_name: String,
    pub file_path: String,
    pub file_size: i64,
    pub file_type: String,
    pub category: String,
    pub scan_status: String,
    pub scan_result: Option<String>,
    pub uploaded_at: DateTime<Utc>,
    pub deleted_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuditEvent {
    pub id: i64,
    pub event_type: String,
    pub user_id: Option<UserId>,
    pub resource_type: Option<String>,
    pub resource_id: Option<String>,
    pub action: String,
    pub previous_state: Option<String>,
    pub new_state: Option<String>,
    pub ip_address: Option<String>,
    pub user_agent: Option<String>,
    pub request_id: Option<String>,
    pub prev_hash: Option<String>,
    pub row_hash: Option<String>,
    pub created_at: DateTime<Utc>,
}

impl AuditEvent {
    pub fn new(
        user_id: Option<UserId>,
        resource_type: &str,
        resource_id: uuid::Uuid,
        action: &str,
        previous_state: Option<String>,
        new_state: Option<String>,
    ) -> Self {
        let now = Utc::now();
        Self {
            id: 0, // Will be set by database
            event_type: resource_type.to_string(),
            user_id,
            resource_type: Some(resource_type.to_string()),
            resource_id: Some(resource_id.to_string()),
            action: action.to_string(),
            previous_state,
            new_state,
            ip_address: None,
            user_agent: None,
            request_id: None,
            prev_hash: None,
            row_hash: None,
            created_at: now,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_visit_creation() {
    let visit = Visit::new(
        "DOC001".to_string(),
        "IN".to_string(),
        Some(1),
        "2026-11-25".to_string(),
        "10:30:00".to_string(),
        Some("PARTY001".to_string()),
        Some("MH12AB1234".to_string()),
        "Materials".to_string(),
        Some("notes".to_string()),
        "system".to_string(),
    );

        assert_eq!(visit.doc_id, "DOC001");
        assert_eq!(visit.v_type, "IN");
        assert_eq!(visit.v_no, Some(1));
    }

    #[test]
    fn test_audit_event_creation() {
        let user_id = UserId::new();
        let event = AuditEvent::new(
            Some(user_id),
            "ReceivingVisit",
            user_id.as_uuid(),
            "create",
            None,
            Some("{}".to_string()),
        );

        assert_eq!(event.event_type, "ReceivingVisit");
        assert_eq!(event.action, "create");
        assert!(event.new_state.is_some());
    }
}
