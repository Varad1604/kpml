//! API types matching the frontend contract (src/domain/types.ts)
//!
//! Field names and shapes mirror the frontend exactly so the HTTP adapter
//! parses them without transformation.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize, Serializer};
use serde_json::Value;

// ============================================================================
// PRIMITIVES
// ============================================================================

pub type Iso8601 = String;
pub type DecimalString = String;

// ============================================================================
// USER / AUTH
// ============================================================================

#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct User {
    pub id: String,
    pub username: String,
    pub display_name: String,
    #[serde(rename = "roles", serialize_with = "serialize_roles_as_array")]
    pub roles_json: String, // stored as JSON array, serialized as JSON array
    pub synthetic: bool,
    pub active: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub must_change_password: Option<bool>,
}

impl User {
    /// Parse roles from the stored JSON array.
    pub fn roles(&self) -> Vec<String> {
        serde_json::from_str(&self.roles_json).unwrap_or_default()
    }
}

/// Serialize a `roles_json` String (which holds a JSON array like `["gate"]`)
/// as a real JSON array so the frontend receives `roles: ["gate"]` rather
/// than a JSON-encoded string `"roles": "[\"gate\"]"`.
fn serialize_roles_as_array<S>(s: &str, serializer: S) -> Result<S::Ok, S::Error>
where
    S: Serializer,
{
    let v: Value = serde_json::from_str(s).map_err(serde::ser::Error::custom)?;
    v.serialize(serializer)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreatedUser {
    #[serde(flatten)]
    pub user: User,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub temporary_password: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LoginInput {
    pub username: String,
    pub password: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChangePasswordInput {
    pub current_password: String,
    pub new_password: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateUserInput {
    pub username: String,
    pub display_name: String,
    pub roles: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateUserInput {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub display_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub roles: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub active: Option<bool>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TemporaryPasswordResult {
    pub temporary_password: String,
}

// ============================================================================
// RECEIVING VISIT
// ============================================================================

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Quantity {
    pub value: DecimalString,
    pub unit: String, // "kg"
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReceivingEligibility {
    pub qc_accepted: bool,
    pub needs_tare: bool,
    pub ready_exit: bool,
    pub needs_grn: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct ReceivingVisit {
    #[serde(default)]
    #[sqlx(skip)]
    pub eligibility: ReceivingEligibility,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub grn_qc_exception: Option<String>,
    #[serde(default)]
    pub plate_override: bool,
    #[serde(default)]
    pub plate_override_needs_review: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[sqlx(skip)]
    pub plate_override_requested_by: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[sqlx(skip)]
    pub gate_duplicate_of: Option<String>,
    pub id: String,
    pub official_gate_entry_ref: String,
    pub vehicle_number: String,
    pub supplier_display_name: String,
    pub material_display_name: String,
    pub challan_ref: Option<String>,
    pub po_ref: Option<String>,
    pub arrived_at: Option<Iso8601>,
    pub gross_weight: Option<Quantity>,
    pub tare_weight: Option<Quantity>,
    pub notes: Option<String>,
    pub qc_status: String,
    pub exit_status: String,
    pub grn_status: String,
    pub official_grn_ref: Option<String>,
    pub handwritten_grn_ref: Option<String>,
    pub handwritten_grn_date: Option<String>,
    /// Round 10 R9-1: an official GRN waiting for approval to replace the handwritten GRN.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[sqlx(skip)]
    pub pending_grn_replacement: Option<PendingGrnReplacement>,
    pub physical_exit_at: Option<Iso8601>,
    pub created_at: Iso8601,
    pub created_by: String,
    pub updated_at: Iso8601,
    pub version: i64,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateReceivingVisitInput {
    pub official_gate_entry_ref: String,
    pub vehicle_number: String,
    pub supplier_display_name: String,
    pub material_display_name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub challan_ref: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub po_ref: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub arrived_at: Option<Iso8601>,
    pub gross_weight: Quantity,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub notes: Option<String>,
    /// U11: the gate may correct a wrong DataMan plate, with a reason (10-300 chars).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vehicle_override_reason: Option<String>,
    /// Correct a DataMan supplier in this receiving record only, with a reason (10-300 chars).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub supplier_override_reason: Option<String>,
    /// S7-1: a supervisor may record a second open visit for the same plate, with a reason (10-300 chars).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duplicate_override_reason: Option<String>,
    /// Round 10 R10-1: a supervisor may accept a typed vehicle number that is not in an Indian
    /// format, with a reason (10-300 chars).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plate_format_override_reason: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CorrectVisitInput {
    pub vehicle_number: String,
    pub supplier_display_name: String,
    pub material_display_name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub challan_ref: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub po_ref: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub notes: Option<String>,
    pub gross_weight: Quantity,
    pub reason: String,
    /// S7-1: see CreateReceivingVisitInput::duplicate_override_reason.
    #[serde(default)]
    pub duplicate_override_reason: Option<String>,
    /// Round 10 R10-1: see CreateReceivingVisitInput::plate_format_override_reason.
    #[serde(default)]
    pub plate_format_override_reason: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[allow(dead_code)]
pub struct RecordTareInput {
    /// R4-G7: only "tare" is recorded here; gross comes from the gate entry. Absent = tare.
    #[serde(default)]
    pub kind: Option<String>,
    pub value: DecimalString,
    pub unit: String, // "kg"
    /// The web app sends `correctionReason`; the old snake_case name is still accepted.
    #[serde(default, alias = "correctionReason")]
    pub correction_reason: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecordExitInput {
    pub physical_exit_at: Iso8601,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub remarks: Option<String>,
    pub mill_checks_confirmed: bool,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(untagged, rename_all_fields = "camelCase")]
pub enum RecordGrnInput {
    Handwritten { handwritten_grn_ref: String, handwritten_grn_date: String },
    Official {
        official_grn_ref: String,
        verified_in_data_man_by_staff: bool,
        /// Round 10 R9-1: required (10-300 characters) when the truck already has a handwritten
        /// GRN; the official GRN then waits for a Document Authority's approval.
        #[serde(default)]
        replacement_reason: Option<String>,
    },
}

/// Round 10 R9-1: an approver's decision on an official GRN waiting to replace a handwritten GRN.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GrnReplacementDecisionInput {
    /// "approve" or "reject".
    pub decision: String,
    #[serde(default)]
    pub note: Option<String>,
}

/// Round 10 R9-1: an official GRN submitted over a handwritten GRN, waiting for approval.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct PendingGrnReplacement {
    pub official_grn_ref: String,
    pub reason: String,
    pub requested_by_id: String,
    pub requested_by: String,
    pub requested_at: Option<Iso8601>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VisitListQuery {
    pub gate_entry_no: Option<String>,
    pub gate_work: Option<String>,
    pub search: Option<String>,
    pub exit_status: Option<String>,
    pub grn_status: Option<String>,
    pub page: Option<i64>,
    pub page_size: Option<i64>,
    /// Only trucks that arrived in the last N days (the work lists). Older trucks are found
    /// with `search`.
    pub since_days: Option<i64>,
    /// Round 6.2 (U2): newest | oldest | gateEntry | vehicle | supplier | supplierDesc.
    pub sort: Option<String>,
}

/// GET /receiving-visits/counts
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VisitCountsQuery {
    /// How many days back to count (default 7).
    pub days: Option<i64>,
}

/// The Gate work lists as numbers, counted over trucks that arrived in the last `days` days.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VisitCounts {
    /// Trucks that arrived today (IST).
    pub today: i64,
    /// On the premises and not yet weighed empty.
    pub needs_tare: i64,
    /// On the premises and weighed empty: ready to leave.
    pub ready_exit: i64,
    /// Weighed empty, GRN No. not yet in DataMan.
    pub grn_pending: i64,
    /// Still on the premises, whatever the step.
    pub on_premises: i64,
    /// Out and with the GRN No. in DataMan: the "Done" list.
    pub done: i64,
    pub days: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Page<T> {
    pub data: Vec<T>,
    pub page: i64,
    pub page_size: i64,
    pub total: i64,
}

// ============================================================================
// QC
// ============================================================================

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Measurement {
    pub code: String, // "moisture" | "impurity"
    pub value: DecimalString,
    pub unit: String, // "percent"
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QcRevision {
    pub revision: i64,
    pub state: String, // "draft" | "submitted"
    pub measurements: Vec<Measurement>,
    pub remarks: Option<String>,
    pub revision_reason: Option<String>,
    pub recorded_by: String,
    pub recorded_at: Iso8601,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QcReviewNote {
    pub outcome: String, // returned | accepted | accepted_with_deduction | rejected
    pub reason: String,
    pub demonstration_only: bool,
    pub recorded_by: String,
    pub recorded_at: Iso8601,
    pub for_revision: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QcInspection {
    pub inspection_id: String,
    pub visit_id: String,
    pub qc_status: String,
    pub revisions: Vec<QcRevision>,
    pub reviews: Vec<QcReviewNote>,
    pub deduction_calculation: DeductionCalculation,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeductionCalculation {
    pub status: String, // "not_configured"
    pub value: Option<serde_json::Value>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QcSubmitInput {
    pub measurements: Vec<Measurement>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub remarks: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub revision_reason: Option<String>,
    pub intent: String, // "draft" | "submit"
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QcReviewInput {
    pub outcome: String,
    pub reason: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct QcQueueItem {
    pub visit: ReceivingVisit,
    pub latest_revision: Option<i64>,
    pub last_return_reason: Option<String>,
}

// ============================================================================
// TIMELINE / REFERENCE
// ============================================================================

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TimelineEvent {
    pub id: String,
    pub at: Iso8601,
    pub actor: String,
    pub action: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    pub source: String, // "app" | "manual_staff_confirmation"
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReferenceData {
    pub suppliers: Vec<String>,
    pub materials: Vec<String>,
}

// ============================================================================
// OVERVIEW
// ============================================================================

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OverviewData {
    pub generated_at: Iso8601,
    pub receiving: OverviewReceiving,
    pub qc: OverviewQc,
    pub gate: OverviewGate,
    pub documents: OverviewDocuments,
    pub erp: OverviewErp,
    pub oldest_awaiting_qc: Vec<ReceivingVisit>,
    pub longest_on_premises: Vec<ReceivingVisit>,
    pub grn_pending_list: Vec<ReceivingVisit>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OverviewReceiving {
    pub total: i64,
    pub today: i64,
    pub on_premises: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OverviewQc {
    pub awaiting_inspection: i64,
    pub in_progress: i64,
    pub returned: i64,
    pub awaiting_review: i64,
    pub decided: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OverviewGate {
    pub needs_tare: i64,
    pub ready_to_exit: i64,
    pub exited_today: i64,
    pub grn_pending: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OverviewDocuments {
    pub draft: i64,
    pub with_ho: i64,
    pub correction_requested: i64,
    pub verified: i64,
    pub with_accounting: i64,
    pub bill_posted: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OverviewErp {
    pub approval_pending: i64,
    pub voucher_pending: i64,
    pub posting_pending: i64,
    pub posted: i64,
}

// ============================================================================
// DOCUMENT PACKAGES
// ============================================================================

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DocumentFile {
    pub id: String,
    pub name: String,
    pub size_bytes: i64,
    pub mime_type: String,
    pub uploaded_at: Iso8601,
    pub uploaded_by: String,
    pub synthetic: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DocumentItem {
    pub category: String,
    pub state: String, // missing | attached | not_applicable
    pub files: Vec<DocumentFile>,
    pub not_applicable_reason: Option<String>,
    /// pending_approval | approved, only while state is not_applicable
    pub na_approval: Option<String>,
    pub na_decision_note: Option<String>,
    pub ho_check: String, // unchecked | ok | issue
    pub ho_note: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CorrectionRequest {
    pub id: String,
    pub reason: String,
    pub categories: Vec<String>,
    pub requested_by: String,
    pub requested_at: Iso8601,
    pub resolved_at: Option<Iso8601>,
    pub response_note: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ErpMilestone {
    #[serde(rename = "type")]
    pub milestone_type: String,
    pub status: String, // pending | confirmed
    pub data_man_ref: Option<String>,
    pub erp_occurred_at: Option<Iso8601>,
    pub note: Option<String>,
    pub confirmed_by: Option<String>,
    pub confirmed_at: Option<Iso8601>,
    pub source: String, // manual_staff_confirmation | staff_confirmed
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Reminder {
    pub id: String,
    pub recipient: String,
    pub note: String,
    pub sent_by: String,
    pub sent_at: Iso8601,
}

// ============================================================================
// ERP AUTOMATION TYPES
// ============================================================================

#[derive(Debug, Clone, Serialize)]
pub struct ErpSyncState {
    pub table_name: String,
    pub last_cursor_value: Option<String>,
    pub last_cursor_type: String,
    pub records_synced: i32,
    pub last_sync_at: Option<Iso8601>,
    pub last_sync_status: String,
    pub last_error: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ErpSyncLogEntry {
    pub id: String,
    pub table_name: String,
    pub operation_type: String,
    pub records_found: i32,
    pub records_processed: i32,
    pub records_created: i32,
    pub records_updated: i32,
    pub records_skipped: i32,
    pub status: String,
    pub error_message: Option<String>,
    pub started_at: Iso8601,
    pub completed_at: Option<Iso8601>,
    pub duration_ms: Option<i32>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ErpReconciliationItem {
    pub id: String,
    pub table_name: String,
    pub erp_ref: String,
    pub local_ref: Option<String>,
    pub discrepancy_type: String,
    pub discrepancy_detail: String,
    pub status: String,
    pub resolved_at: Option<Iso8601>,
    pub resolved_by: Option<String>,
    pub created_at: Iso8601,
    pub updated_at: Iso8601,
}

#[derive(Debug, Clone, Deserialize)]
#[allow(dead_code)]
pub struct ErpManualSyncInput {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub table: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DocumentPackage {
    pub id: String,
    pub package_ref: String,
    pub visit_ids: Vec<String>,
    pub invoice_ref: Option<String>,
    pub supplier_display_name: String,
    pub status: String,
    pub checklist_version: String,
    pub items: Vec<DocumentItem>,
    pub submitted_by: Option<String>,
    pub submitted_at: Option<Iso8601>,
    pub corrections: Vec<CorrectionRequest>,
    pub erp: Vec<ErpMilestone>,
    pub reminders: Vec<Reminder>,
    pub history: Vec<TimelineEvent>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub accounting: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub accounting_checks: Option<Value>,
    pub created_by: String,
    pub created_at: Iso8601,
    pub updated_at: Iso8601,
    pub version: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DocumentPackageView {
    #[serde(flatten)]
    pub package_data: DocumentPackage,
    pub visits: Vec<ReceivingVisit>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreatePackageInput {
    pub visit_ids: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub invoice_ref: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdatePackageInput {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub visit_ids: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub invoice_ref: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[allow(dead_code)]
#[serde(rename_all = "camelCase")]
pub struct ErpMilestoneInput {
    #[serde(rename = "type")]
    pub milestone_type: String,
    pub action: String, // confirm | reverse
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data_man_ref: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub erp_occurred_at: Option<Iso8601>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    pub verified_in_data_man_by_staff: bool,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HoCheckInput {
    pub package_id: String,
    pub category: String,
    pub check: String,
    pub note: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReminderInput {
    pub note: String,
}

// ============================================================================
// ERP DATA SHAPES (SQL Server 2016 read-only)
// These DTOs mirror the 14 ERP table columns; all numeric/decimal fields
// are String to preserve precision (e.g. "15000.000") and dates are date-only
// strings "YYYY-MM-DD" when times are meaningless.
// ============================================================================

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ErpGateInOut {
    /// Primary key from ERP
    pub doc_id: String,
    pub gate_no: String,
    pub vehicle_number: String,
    pub supplier_name: String,
    pub material_name: String,
    /// GRNo often blank/NULL in ERP
    pub grn_status: String,
    pub status: String,
    /// Date-only without meaningful time; stored as "YYYY-MM-DD" in API
    pub entry_time: String,
    /// Gross weight as string to preserve decimal precision "15000.000"
    pub gross_weight: String,
    pub gross_weight_unit: String, // "kg"
    /// Tare weight as string to preserve decimal precision
    pub tare_weight: String,
    pub tare_weight_unit: String, // "kg"
    pub notes: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ErpWeightment {
    pub v_no: String,
    pub v_prefix: String,
    /// Gross weight as string "15000.000"
    pub gross_weight: String,
    /// Tare weight as string "4000.000"
    pub tare_weight: String,
    /// Net weight as string
    pub net_weight: String,
    /// Weighed at as date-only string "YYYY-MM-DD"
    pub weighed_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ErpPChallan {
    pub doc_id: String,
    pub challan_ref: String,
    pub supplier_name: String,
    pub material_name: String,
    pub quantity: String,
    pub rate: String,
    pub amount: String,
    pub date: String, // date-only "YYYY-MM-DD"
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ErpPChallanDetail {
    pub doc_id: String,
    pub item_code: String,
    pub description: String,
    pub quantity: String,
    pub rate: String,
    pub amount: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ErpPOrd {
    pub doc_id: String,
    pub po_ref: String,
    pub supplier_name: String,
    pub material_name: String,
    pub quantity: String,
    pub rate: String,
    pub amount: String,
    pub date: String, // date-only "YYYY-MM-DD"
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ErpPOrdDetail {
    pub doc_id: String,
    pub item_code: String,
    pub description: String,
    pub quantity: String,
    pub rate: String,
    pub amount: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ErpPurBill {
    pub doc_id: String,
    pub bill_ref: String,
    pub supplier_name: String,
    pub material_name: String,
    pub quantity: String,
    pub rate: String,
    pub amount: String,
    pub date: String, // date-only "YYYY-MM-DD"
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ErpPurBillDet {
    pub doc_id: String,
    pub item_code: String,
    pub description: String,
    pub quantity: String,
    pub rate: String,
    pub amount: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ErpGSTPurchase {
    pub doc_id: String,
    pub invoice_ref: String,
    pub supplier_name: String,
    pub rate_percent: String, // e.g. "18.0"
    pub amount: String,
    pub date: String, // date-only "YYYY-MM-DD"
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ErpStockHead {
    pub item_code: String,
    pub description: String,
    pub current_stock: String, // as string to preserve precision
    pub reorder_level: String, // as string
    pub min_stock_level: String, // as string
    pub max_stock_level: String, // as string
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ErpVoucherType {
    pub voucher_type_id: String,
    pub voucher_type_name: String,
    pub prefix: String,
    /// Next number as string to preserve sequence
    pub next_number: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ErpSubGroup {
    pub subgroup_code: String,
    pub subgroup_name: String,
    pub parent_code: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ErpItemMast {
    pub item_code: String,
    pub item_name: String,
    pub subgroup_code: String,
    pub base_uom: String,
    pub opening_stock: String, // as string
    pub purchase_rate: String, // as string
    pub sales_rate: String, // as string
}

// ============================================================================
// ENVELOPE
// ============================================================================

/// Success envelope: `{ "data": ... }`
#[derive(Debug, Clone, Serialize)]
pub struct DataEnvelope<T> {
    pub data: T,
}

/// Error envelope: `{ "error": { code, message, fields, requestId, meta } }`
#[derive(Debug, Clone, Serialize)]
pub struct ErrorEnvelope {
    pub error: ErrorBody,
}

#[derive(Debug, Clone, Serialize)]
pub struct ErrorBody {
    pub code: String,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fields: Option<std::collections::HashMap<String, String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[serde(rename = "requestId")]
    pub request_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub meta: Option<serde_json::Value>,
}

/// Application error with HTTP status
#[derive(Debug, Clone)]
pub struct ApiError {
    pub code: String,
    pub message: String,
    pub status: u16,
    pub fields: Option<std::collections::HashMap<String, String>>,
    pub meta: Option<serde_json::Value>,
}

impl ApiError {
    pub fn new(code: &str, message: &str, status: u16) -> Self {
        Self {
            code: code.to_string(),
            message: message.to_string(),
            status,
            fields: None,
            meta: None,
        }
    }

    pub fn with_fields(mut self, fields: std::collections::HashMap<String, String>) -> Self {
        self.fields = Some(fields);
        self
    }

    pub fn with_meta(mut self, meta: serde_json::Value) -> Self {
        self.meta = Some(meta);
        self
    }
}

impl std::fmt::Display for ApiError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.code, self.message)
    }
}

impl std::error::Error for ApiError {}

// ============================================================================
// HELPERS
// ============================================================================

/// Format a DateTime<Utc> as ISO-8601 with Z
pub fn fmt_time(dt: DateTime<Utc>) -> String {
    dt.format("%Y-%m-%dT%H:%M:%S%.3fZ").to_string()
}

/// Parse an ISO-8601 time string, returning None on failure
#[allow(dead_code)]
pub fn parse_time(s: &str) -> Option<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(s)
        .ok()
        .map(|dt| dt.with_timezone(&Utc))
        .or_else(|| DateTime::parse_from_str(s, "%Y-%m-%dT%H:%M:%S%.3fZ").ok().map(|dt| dt.with_timezone(&Utc)))
}

/// Generate a random temporary password
pub fn random_password(len: usize) -> String {
    use rand::Rng;
    const CHARSET: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnpqrstuvwxyz23456789";
    let mut rng = rand::rng();
    (0..len)
        .map(|_| {
            let idx = rng.random_range(0..CHARSET.len());
            CHARSET[idx] as char
        })
        .collect()
}

/// SHA-256 hash for password storage (demo; production uses argon2id)
#[allow(dead_code)]
pub fn hash_password(password: &str, salt: &str) -> String {
    use base64::Engine;
    use base64::engine::general_purpose::STANDARD;
    use sha2::{Digest, Sha256};
    let mut hasher = Sha256::new();
    hasher.update(salt.as_bytes());
    hasher.update(b":");
    hasher.update(password.as_bytes());
    let result = hasher.finalize();
    STANDARD.encode(&result)
}
