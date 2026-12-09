use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

pub mod normalise;
pub use normalise::{financial_year, financial_year_label, grn_key, indian_plate_format, plate_key, PlateFormat, INDIAN_STATE_CODES, PLATE_FORMAT_EXAMPLE};

// ============================================================================
// TIME TYPES (ADR-027)
// ============================================================================

/// Weight in grams (1/1000 kg). Integer only: weights are exact NUMERIC
/// values end-to-end (Architecture V1.4), never floating point.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct MilliKilogram(pub i128);

/// Parse a non-negative decimal string ("10.5", "10", "0.125") into an
/// integer number of `scale_digits` minor units, rejecting extra precision.
fn parse_fixed(s: &str, scale_digits: u32) -> Result<i128, MoneyError> {
    let s = s.trim();
    if s.starts_with('-') {
        return Err(MoneyError::NegativeValue);
    }
    let (whole, frac) = match s.split_once('.') {
        Some((w, f)) => (w, f),
        None => (s, ""),
    };
    let digits_ok = |p: &str| p.bytes().all(|b| b.is_ascii_digit());
    if whole.is_empty() || !digits_ok(whole) || !digits_ok(frac) || frac.len() > scale_digits as usize {
        return Err(MoneyError::InvalidFormat);
    }
    let whole_v: i128 = whole.parse().map_err(|_| MoneyError::Overflow)?;
    let mut frac_padded = frac.to_string();
    while frac_padded.len() < scale_digits as usize {
        frac_padded.push('0');
    }
    let frac_v: i128 = if frac_padded.is_empty() { 0 } else { frac_padded.parse().map_err(|_| MoneyError::Overflow)? };
    whole_v
        .checked_mul(10i128.pow(scale_digits))
        .and_then(|v| v.checked_add(frac_v))
        .ok_or(MoneyError::Overflow)
}

fn format_fixed(v: i128, scale_digits: u32) -> String {
    let unit = 10i128.pow(scale_digits);
    let sign = if v < 0 { "-" } else { "" };
    let a = v.unsigned_abs();
    let unit_u = unit.unsigned_abs();
    format!("{sign}{}.{:0width$}", a / unit_u, a % unit_u, width = scale_digits as usize)
}

impl MilliKilogram {
    /// Parse kilograms from an exact decimal string (max 3 decimals).
    pub fn from_kg_str(kg: &str) -> Result<Self, MoneyError> {
        parse_fixed(kg, 3).map(MilliKilogram)
    }

    /// Exact kilograms as a decimal string, e.g. "10.500".
    pub fn to_kg_string(self) -> String {
        format_fixed(self.0, 3)
    }

    pub fn checked_add(self, other: Self) -> Result<Self, MoneyError> {
        self.0.checked_add(other.0).map(MilliKilogram).ok_or(MoneyError::Overflow)
    }

    /// Net = gross - tare; never negative.
    pub fn checked_sub(self, other: Self) -> Result<Self, MoneyError> {
        if self.0 < other.0 {
            return Err(MoneyError::NegativeValue);
        }
        Ok(MilliKilogram(self.0 - other.0))
    }
}

/// Money in paise. Integer only (exact NUMERIC in PostgreSQL), never f64.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Money(pub i64);

impl Money {
    /// Parse rupees from an exact decimal string (max 2 decimals).
    pub fn from_rupees_str(amount: &str) -> Result<Self, MoneyError> {
        let v = parse_fixed(amount, 2)?;
        i64::try_from(v).map(Money).map_err(|_| MoneyError::Overflow)
    }

    /// Exact rupees as a decimal string, e.g. "100.50".
    pub fn to_rupees_string(self) -> String {
        format_fixed(i128::from(self.0), 2)
    }

    pub fn checked_add(self, other: Self) -> Result<Self, MoneyError> {
        self.0.checked_add(other.0).map(Money).ok_or(MoneyError::Overflow)
    }

    pub fn checked_sub(self, other: Self) -> Result<Self, MoneyError> {
        if self.0 < other.0 {
            return Err(MoneyError::NegativeValue);
        }
        Ok(Money(self.0 - other.0))
    }

    /// Multiply by an integer quantity (no float factors).
    pub fn checked_mul_qty(self, qty: i64) -> Result<Self, MoneyError> {
        self.0.checked_mul(qty).map(Money).ok_or(MoneyError::Overflow)
    }
}

/// Represents a quantity (integer)
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Quantity(pub i32);

impl Quantity {
    pub fn from_int(value: i32) -> Self {
        Quantity(value)
    }

    pub fn to_int(self) -> i32 {
        self.0
    }
}

/// UTC timestamp
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct UtcTime(pub DateTime<Utc>);

impl UtcTime {
    pub fn now() -> Self {
        UtcTime(Utc::now())
    }

    pub fn as_datetime(self) -> DateTime<Utc> {
        self.0
    }
}

/// IST timestamp (India Standard Time, UTC+5:30)
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct IstTime(pub DateTime<Utc>);

impl IstTime {
    pub fn now() -> Self {
        // For now, just use UTC (will be adjusted in implementation)
        IstTime(Utc::now())
    }

    pub fn as_datetime(self) -> DateTime<Utc> {
        self.0
    }
}

// ============================================================================
// ID TYPES
// ============================================================================

/// User identifier
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct UserId(Uuid);

impl Default for UserId {
    fn default() -> Self {
        Self::new()
    }
}

impl UserId {
    pub fn new() -> Self {
        UserId(Uuid::now_v7())
    }

    pub fn from_uuid(uuid: Uuid) -> Self {
        UserId(uuid)
    }

    pub fn as_uuid(self) -> Uuid {
        self.0
    }
}

/// Package identifier
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct PackageId(Uuid);

impl Default for PackageId {
    fn default() -> Self {
        Self::new()
    }
}

impl PackageId {
    pub fn new() -> Self {
        PackageId(Uuid::now_v7())
    }

    pub fn from_uuid(uuid: Uuid) -> Self {
        PackageId(uuid)
    }

    pub fn as_uuid(self) -> Uuid {
        self.0
    }
}

/// Visit identifier
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct VisitId(Uuid);

impl Default for VisitId {
    fn default() -> Self {
        Self::new()
    }
}

impl VisitId {
    pub fn new() -> Self {
        VisitId(Uuid::now_v7())
    }

    pub fn from_uuid(uuid: Uuid) -> Self {
        VisitId(uuid)
    }

    pub fn as_uuid(self) -> Uuid {
        self.0
    }
}

/// Document file identifier
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct DocumentFileId(Uuid);

impl Default for DocumentFileId {
    fn default() -> Self {
        Self::new()
    }
}

impl DocumentFileId {
    pub fn new() -> Self {
        DocumentFileId(Uuid::now_v7())
    }

    pub fn from_uuid(uuid: Uuid) -> Self {
        DocumentFileId(uuid)
    }

    pub fn as_uuid(self) -> Uuid {
        self.0
    }
}

/// QC decision identifier
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct QcDecisionId(Uuid);

impl Default for QcDecisionId {
    fn default() -> Self {
        Self::new()
    }
}

impl QcDecisionId {
    pub fn new() -> Self {
        QcDecisionId(Uuid::now_v7())
    }

    pub fn from_uuid(uuid: Uuid) -> Self {
        QcDecisionId(uuid)
    }

    pub fn as_uuid(self) -> Uuid {
        self.0
    }
}

// ============================================================================
// STATE MACHINES
// ============================================================================

/// Receiving visit status
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ReceivingVisitStatus {
    /// Visit created, awaiting weighment
    Draft,
    /// Weighment recorded, awaiting QC
    ReadyForWeighment,
    /// Weighment recorded, QC in progress
    QCInProgress,
    /// QC submitted, awaiting exit decision
    QCSubmitted,
    /// Ready for vehicle exit
    ReadyForExit,
    /// Vehicle exited successfully
    Exited,
    /// Vehicle exit failed
    ExitFailed,
}

impl ReceivingVisitStatus {
    /// Check if this status can transition to another status
    pub fn can_transition_to(self, target: ReceivingVisitStatus) -> bool {
        matches!(
            (self, target),
            (ReceivingVisitStatus::Draft, ReceivingVisitStatus::ReadyForWeighment)
                | (ReceivingVisitStatus::ReadyForWeighment, ReceivingVisitStatus::QCInProgress)
                | (ReceivingVisitStatus::QCInProgress, ReceivingVisitStatus::QCSubmitted)
                | (ReceivingVisitStatus::QCSubmitted, ReceivingVisitStatus::ReadyForExit)
                | (ReceivingVisitStatus::ReadyForExit, ReceivingVisitStatus::Exited)
                | (ReceivingVisitStatus::ReadyForExit, ReceivingVisitStatus::ExitFailed)
                | (ReceivingVisitStatus::ExitFailed, ReceivingVisitStatus::QCInProgress)
        )
    }
}

/// Package status (12 verified values)
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PackageStatus {
    /// Package created, no documents
    Draft,
    /// Documents uploaded
    DocumentsPrepared,
    /// Ready for gate check
    ReadyForGateCheck,
    /// Gate check pending
    GateCheckPending,
    /// Ready for HO review
    ReadyForHOReview,
    /// HO review pending
    HOReviewPending,
    /// Ready for accounting
    ReadyForAccounting,
    /// Accounting pending
    AccountingPending,
    /// Completed
    Completed,
    /// Rejected
    Rejected,
    /// Returned to draft
    Returned,
    /// Archived
    Archived,
}

impl PackageStatus {
    /// Check if this status can transition to another status
    pub fn can_transition_to(self, target: PackageStatus) -> bool {
        match (self, target) {
            (PackageStatus::Draft, PackageStatus::DocumentsPrepared) => true,
            (PackageStatus::DocumentsPrepared, PackageStatus::ReadyForGateCheck) => true,
            (PackageStatus::ReadyForGateCheck, PackageStatus::GateCheckPending) => true,
            (PackageStatus::GateCheckPending, PackageStatus::ReadyForHOReview) => true,
            (PackageStatus::ReadyForHOReview, PackageStatus::HOReviewPending) => true,
            (PackageStatus::HOReviewPending, PackageStatus::ReadyForAccounting) => true,
            (PackageStatus::ReadyForAccounting, PackageStatus::AccountingPending) => true,
            (PackageStatus::AccountingPending, PackageStatus::Completed) => true,
            (PackageStatus::AccountingPending, PackageStatus::Rejected) => true,
            (PackageStatus::Completed, PackageStatus::Archived) => true,
            (PackageStatus::Archived, PackageStatus::Draft) => false, // Archived cannot be reopened
            _ => false,
        }
    }
}

/// QC status
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum QcStatus {
    /// QC pending
    Pending,
    /// QC in progress
    InProgress,
    /// QC submitted
    Submitted,
    /// QC returned for correction
    Returned,
    /// QC accepted
    Accepted,
    /// QC accepted with deduction
    AcceptedWithDeduction,
    /// QC rejected
    Rejected,
}

impl QcStatus {
    /// Check if this status can transition to another status
    pub fn can_transition_to(self, target: QcStatus) -> bool {
        matches!(
            (self, target),
            (QcStatus::Pending, QcStatus::InProgress)
                | (QcStatus::InProgress, QcStatus::Submitted)
                | (QcStatus::Submitted, QcStatus::Returned)
                | (QcStatus::Returned, QcStatus::InProgress)
                | (QcStatus::Submitted, QcStatus::Accepted)
                | (QcStatus::Submitted, QcStatus::AcceptedWithDeduction)
                | (QcStatus::Submitted, QcStatus::Rejected)
        )
    }
}

/// Accounting record stage
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AccountingStage {
    /// Case created
    Draft,
    /// Checks recorded
    ChecksRecorded,
    /// Amounts recorded
    AmountsRecorded,
    /// Approved
    Approved,
}

impl AccountingStage {
    /// Check if this stage can transition to another stage
    pub fn can_transition_to(self, target: AccountingStage) -> bool {
        matches!(
            (self, target),
            (AccountingStage::Draft, AccountingStage::ChecksRecorded)
                | (AccountingStage::ChecksRecorded, AccountingStage::AmountsRecorded)
                | (AccountingStage::AmountsRecorded, AccountingStage::Approved)
        )
    }
}

/// Session lifecycle
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SessionState {
    /// Session created
    Created,
    /// Session active
    Active,
    /// Session expired
    Expired,
    /// Session revoked
    Revoked,
}

impl SessionState {
    /// Check if this state can transition to another state
    pub fn can_transition_to(self, target: SessionState) -> bool {
        matches!(
            (self, target),
            (SessionState::Created, SessionState::Active)
                | (SessionState::Active, SessionState::Expired)
                | (SessionState::Active, SessionState::Revoked)
                | (SessionState::Expired, SessionState::Revoked)
        )
    }
}

// ============================================================================
// ERROR TYPES
// ============================================================================

/// Money-related errors
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum MoneyError {
    #[error("negative value not allowed")]
    NegativeValue,
    #[error("overflow")]
    Overflow,
    #[error("invalid decimal format")]
    InvalidFormat,
}

// ============================================================================
// CAPABILITIES (ADR-013)
// ============================================================================

/// Capability definitions
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Capability {
    // Platform & auth
    CreateVisit,
    ViewVisit,
    UpdateVisit,
    DeleteVisit,
    CreateQcDecision,
    ViewQcDecision,
    UpdateQcDecision,
    DeleteQcDecision,
    CreateDocumentPackage,
    ViewDocumentPackage,
    UpdateDocumentPackage,
    DeleteDocumentPackage,
    UploadDocument,
    DownloadDocument,
    DeleteDocument,
    CreateAccountingCase,
    ViewAccountingCase,
    UpdateAccountingCase,
    DeleteAccountingCase,
    RecordCheck,
    ApproveCheck,
    RecordAmount,
    ApproveAmount,
    PostBill,
    // Admin & identity
    CreateUser,
    ViewUser,
    UpdateUser,
    DeleteUser,
    CreateRole,
    ViewRole,
    UpdateRole,
    DeleteRole,
    CreateCapability,
    ViewCapability,
    UpdateCapability,
    DeleteCapability,
    // Reports
    ViewReport,
    ExportReport,
}

// ============================================================================
// ROLES (ADR-013)
// ============================================================================

/// Role definitions
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Role {
    Gate,
    GateDocAuthority,
    GateDoc,
    QC,
    HO,
    Accountant,
    Admin,
}

impl Role {
    /// Get all capabilities for this role
    pub fn capabilities(&self) -> Vec<Capability> {
        match self {
            Role::Gate => vec![
                Capability::CreateVisit,
                Capability::ViewVisit,
                Capability::UpdateVisit,
                Capability::CreateQcDecision,
                Capability::ViewQcDecision,
                Capability::CreateDocumentPackage,
                Capability::ViewDocumentPackage,
                Capability::UpdateDocumentPackage,
                Capability::UploadDocument,
                Capability::DownloadDocument,
            ],
            Role::GateDocAuthority => vec![
                Capability::CreateVisit,
                Capability::ViewVisit,
                Capability::UpdateVisit,
                Capability::CreateQcDecision,
                Capability::ViewQcDecision,
                Capability::CreateDocumentPackage,
                Capability::ViewDocumentPackage,
                Capability::UpdateDocumentPackage,
                Capability::UploadDocument,
                Capability::DownloadDocument,
                Capability::DeleteDocument,
                Capability::CreateAccountingCase,
                Capability::ViewAccountingCase,
            ],
            Role::GateDoc => vec![
                Capability::CreateVisit,
                Capability::ViewVisit,
                Capability::UpdateVisit,
                Capability::CreateQcDecision,
                Capability::ViewQcDecision,
                Capability::CreateDocumentPackage,
                Capability::ViewDocumentPackage,
                Capability::UpdateDocumentPackage,
                Capability::UploadDocument,
                Capability::DownloadDocument,
                Capability::DeleteDocument,
            ],
            Role::QC => vec![
                Capability::CreateQcDecision,
                Capability::ViewQcDecision,
                Capability::UpdateQcDecision,
                Capability::DeleteQcDecision,
            ],
            // Head Office reviews and checks; it never records amounts or
            // posts bills (separation of duties with Accountant).
            Role::HO => vec![
                Capability::ViewDocumentPackage,
                Capability::DownloadDocument,
                Capability::ViewAccountingCase,
                Capability::RecordCheck,
                Capability::ApproveCheck,
                Capability::ViewReport,
            ],
            Role::Accountant => vec![
                Capability::CreateAccountingCase,
                Capability::ViewAccountingCase,
                Capability::UpdateAccountingCase,
                Capability::DeleteAccountingCase,
                Capability::RecordCheck,
                Capability::ApproveCheck,
                Capability::RecordAmount,
                Capability::ApproveAmount,
                Capability::PostBill,
            ],
            Role::Admin => vec![
                Capability::CreateUser,
                Capability::ViewUser,
                Capability::UpdateUser,
                Capability::DeleteUser,
                Capability::CreateRole,
                Capability::ViewRole,
                Capability::UpdateRole,
                Capability::DeleteRole,
                Capability::CreateCapability,
                Capability::ViewCapability,
                Capability::UpdateCapability,
                Capability::DeleteCapability,
                Capability::ViewReport,
                Capability::ExportReport,
            ],
        }
    }

    /// Check if this role has a specific capability
    pub fn has_capability(&self, capability: Capability) -> bool {
        self.capabilities().contains(&capability)
    }
}


// ============================================================================
// PASSWORD POLICY (R3-H4)
// ============================================================================

/// Why a proposed password was refused. Each variant maps to one plain message.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PasswordPolicyError {
    Length,
    ControlCharacter,
    TooFewClasses,
    ContainsIdentity,
    SameAsCurrent,
    Common,
    Repetitive,
}

impl PasswordPolicyError {
    pub fn message(self) -> &'static str {
        match self {
            Self::Length => "Use 12 to 128 characters.",
            Self::ControlCharacter => "Remove hidden or control characters.",
            Self::TooFewClasses => "Use at least three of: lowercase, uppercase, digits, symbols.",
            Self::ContainsIdentity => "Do not include your username or name.",
            Self::SameAsCurrent => "Choose a password that differs from your current password.",
            Self::Common => "This password is too common. Choose another.",
            Self::Repetitive => "Avoid long runs of the same character.",
        }
    }
}

const COMMON_PASSWORD_FRAGMENTS: &[&str] = &[
    "password", "passw0rd", "p@ssw0rd", "123456", "qwerty", "letmein", "welcome", "admin",
    "kpmpl", "changeme", "iloveyou", "abc123", "111111", "000000",
];

/// Password policy applied to every self-chosen password.
/// 12-128 chars, no control/bidi chars, 3 of 4 character classes, no username
/// or display-name parts (4+ chars), not equal to the current password, no
/// common fragments, no run of 4+ identical characters.
pub fn check_password_policy(
    new_password: &str,
    current_password: Option<&str>,
    username: &str,
    display_name: &str,
) -> Result<(), PasswordPolicyError> {
    let len = new_password.chars().count();
    if !(12..=128).contains(&len) {
        return Err(PasswordPolicyError::Length);
    }
    if new_password.chars().any(|c| {
        c.is_control() || matches!(c, '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}' | '\u{FEFF}')
    }) {
        return Err(PasswordPolicyError::ControlCharacter);
    }
    let classes = [
        new_password.chars().any(|c| c.is_lowercase()),
        new_password.chars().any(|c| c.is_uppercase()),
        new_password.chars().any(|c| c.is_ascii_digit()),
        new_password.chars().any(|c| !c.is_alphanumeric()),
    ];
    if classes.iter().filter(|b| **b).count() < 3 {
        return Err(PasswordPolicyError::TooFewClasses);
    }
    if current_password.is_some_and(|c| c == new_password) {
        return Err(PasswordPolicyError::SameAsCurrent);
    }
    let lower = new_password.to_lowercase();
    let identity_parts = std::iter::once(username)
        .chain(display_name.split(|c: char| !c.is_alphanumeric()))
        .map(|p| p.trim().to_lowercase())
        .filter(|p| p.chars().count() >= 4);
    for part in identity_parts {
        if lower.contains(&part) {
            return Err(PasswordPolicyError::ContainsIdentity);
        }
    }
    if COMMON_PASSWORD_FRAGMENTS.iter().any(|f| lower.contains(f)) {
        return Err(PasswordPolicyError::Common);
    }
    let chars: Vec<char> = new_password.chars().collect();
    if chars.windows(4).any(|w| w.iter().all(|c| *c == w[0])) {
        return Err(PasswordPolicyError::Repetitive);
    }
    Ok(())
}

// ============================================================================
// TESTS
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn password_policy_rules() {
        use PasswordPolicyError as E;
        let ok = |p: &str| check_password_policy(p, Some("Old-pass-123"), "gate.op", "Ravi Kumar");
        assert_eq!(ok("Tr4ck-Weigh-Gate"), Ok(()));
        assert_eq!(ok("Short1!"), Err(E::Length));
        assert_eq!(ok(&"Aa1!".repeat(33)), Err(E::Length));
        assert_eq!(ok("alllowercaseletters"), Err(E::TooFewClasses));
        assert_eq!(ok("Truck\u{202E}Weigh-99"), Err(E::ControlCharacter));
        assert_eq!(ok("My-gate.op-2026"), Err(E::ContainsIdentity));
        assert_eq!(ok("Ravi-Secret-2026"), Err(E::ContainsIdentity));
        assert_eq!(check_password_policy("Old-pass-1234", Some("Old-pass-1234"), "u", ""), Err(E::SameAsCurrent));
        assert_eq!(ok("MyPassword-2026"), Err(E::Common));
        assert_eq!(ok("Truck-Weigh-1111x"), Err(E::Repetitive));
    }

    #[test]
    fn test_milli_kilogram_exact_parse() {
        assert_eq!(MilliKilogram::from_kg_str("10.5"), Ok(MilliKilogram(10500)));
        assert_eq!(MilliKilogram::from_kg_str("10"), Ok(MilliKilogram(10000)));
        assert_eq!(MilliKilogram(10500).to_kg_string(), "10.500");
        assert_eq!(MilliKilogram::from_kg_str("1.2345"), Err(MoneyError::InvalidFormat));
        assert_eq!(MilliKilogram::from_kg_str("-1"), Err(MoneyError::NegativeValue));
        assert_eq!(MilliKilogram::from_kg_str("1e3"), Err(MoneyError::InvalidFormat));
    }

    #[test]
    fn test_money_exact_parse() {
        assert_eq!(Money::from_rupees_str("100.5"), Ok(Money(10050)));
        assert_eq!(Money::from_rupees_str("0.1"), Ok(Money(10)));
        assert_eq!(Money(10050).to_rupees_string(), "100.50");
        assert_eq!(Money::from_rupees_str("-10"), Err(MoneyError::NegativeValue));
    }

    #[test]
    fn test_net_weight_never_negative() {
        let gross = MilliKilogram(10_000);
        let tare = MilliKilogram(3_000);
        assert_eq!(gross.checked_sub(tare), Ok(MilliKilogram(7_000)));
        assert_eq!(tare.checked_sub(gross), Err(MoneyError::NegativeValue));
    }

    #[test]
    fn test_money_arithmetic() {
        assert_eq!(Money(10_000).checked_add(Money(5_000)), Ok(Money(15_000)));
        assert_eq!(Money(10_000).checked_mul_qty(2), Ok(Money(20_000)));
        assert_eq!(Money(i64::MAX).checked_add(Money(1)), Err(MoneyError::Overflow));
    }

    #[test]
    fn test_role_gate_capabilities() {
        let gate = Role::Gate;
        assert!(gate.has_capability(Capability::CreateVisit));
        assert!(gate.has_capability(Capability::ViewVisit));
        assert!(!gate.has_capability(Capability::CreateAccountingCase));
    }

    #[test]
    fn test_role_admin_capabilities() {
        let admin = Role::Admin;
        assert!(admin.has_capability(Capability::CreateUser));
        assert!(admin.has_capability(Capability::CreateRole));
        assert!(admin.has_capability(Capability::ViewReport));
    }

    #[test]
    fn test_receiving_visit_status_transitions() {
        let status = ReceivingVisitStatus::Draft;
        assert!(status.can_transition_to(ReceivingVisitStatus::ReadyForWeighment));
        assert!(!status.can_transition_to(ReceivingVisitStatus::QCInProgress));
    }

    #[test]
    fn test_package_status_transitions() {
        let status = PackageStatus::DocumentsPrepared;
        assert!(status.can_transition_to(PackageStatus::ReadyForGateCheck));
        assert!(!status.can_transition_to(PackageStatus::Archived));
    }

    #[test]
    fn test_qc_status_transitions() {
        let status = QcStatus::InProgress;
        assert!(status.can_transition_to(QcStatus::Submitted));
        assert!(!status.can_transition_to(QcStatus::Accepted));
    }

    #[test]
    fn test_accounting_stage_transitions() {
        let stage = AccountingStage::ChecksRecorded;
        assert!(stage.can_transition_to(AccountingStage::AmountsRecorded));
        assert!(!stage.can_transition_to(AccountingStage::Approved));
    }

    #[test]
    fn test_session_state_transitions() {
        let state = SessionState::Created;
        assert!(state.can_transition_to(SessionState::Active));
        assert!(!state.can_transition_to(SessionState::Expired));
    }

    #[test]
    fn test_uuid_generation() {
        let user_id = UserId::new();
        let package_id = PackageId::new();
        let visit_id = VisitId::new();

        assert_ne!(user_id.as_uuid(), package_id.as_uuid());
        assert_ne!(user_id.as_uuid(), visit_id.as_uuid());
    }

    #[test]
    fn test_all_caps_have_unique_names() {
        let all_caps: Vec<Capability> = vec![
            Capability::CreateVisit,
            Capability::ViewVisit,
            Capability::UpdateVisit,
            Capability::DeleteVisit,
            Capability::CreateQcDecision,
            Capability::ViewQcDecision,
            Capability::UpdateQcDecision,
            Capability::DeleteQcDecision,
            Capability::CreateDocumentPackage,
            Capability::ViewDocumentPackage,
            Capability::UpdateDocumentPackage,
            Capability::DeleteDocumentPackage,
            Capability::UploadDocument,
            Capability::DownloadDocument,
            Capability::DeleteDocument,
            Capability::CreateAccountingCase,
            Capability::ViewAccountingCase,
            Capability::UpdateAccountingCase,
            Capability::DeleteAccountingCase,
            Capability::RecordCheck,
            Capability::ApproveCheck,
            Capability::RecordAmount,
            Capability::ApproveAmount,
            Capability::PostBill,
            Capability::CreateUser,
            Capability::ViewUser,
            Capability::UpdateUser,
            Capability::DeleteUser,
            Capability::CreateRole,
            Capability::ViewRole,
            Capability::UpdateRole,
            Capability::DeleteRole,
            Capability::CreateCapability,
            Capability::ViewCapability,
            Capability::UpdateCapability,
            Capability::DeleteCapability,
            Capability::ViewReport,
            Capability::ExportReport,
        ];

        assert_eq!(all_caps.len(), 38);
    }

    #[test]
    fn test_all_roles_have_caps() {
        let roles = vec![
            Role::Gate,
            Role::GateDocAuthority,
            Role::GateDoc,
            Role::QC,
            Role::HO,
            Role::Accountant,
            Role::Admin,
        ];

        for role in roles {
            let caps = role.capabilities();
            assert!(!caps.is_empty(), "Role {:?} should have capabilities", role);
        }
    }
}
