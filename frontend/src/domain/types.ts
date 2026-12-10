/**
 * Domain types mirroring 06_SHARED_API_CONTRACT_DRAFT (v0.5, provisional).
 *
 * Rules carried from the requirements baseline:
 *  - Official DataMan references (Gate Entry, GRN, PO, challan) are opaque STRINGS.
 *    Never parse them as numbers; preserve leading zeros and suffixes (e.g. "0008-HO").
 *  - Measured quantities are decimal STRINGS ("15000.000"), never JS floats, for storage/transport.
 *  - QC, physical exit and GRN are INDEPENDENT status domains. There is deliberately no
 *    single combined `status` field (02_BUSINESS_WORKFLOWS §4).
 */

export type Iso8601 = string;
export type DecimalString = string;

export type RoleCode = 'gate' | 'gate_doc' | 'gate_doc_authority' | 'qc' | 'qc_reviewer' | 'qc_manager' | 'plant_head' | 'ho' | 'accountant' | 'head_accountant' | 'admin';

export interface User {
  overviewAllowed?: boolean;
  id: string;
  username: string;
  displayName: string;
  roles: RoleCode[];
  /** True for synthetic accounts that exist only in prototype mode. */
  synthetic: boolean;
  /** Deactivated accounts cannot sign in; history keeps their name. */
  active: boolean;
  /**
   * Set by the server after an admin creates the account or resets its password (brief §5.6).
   * While true the UI only offers the Change password screen. Optional: absent = false.
   */
  mustChangePassword?: boolean;
}

export type WeightUnit = 'kg';

export interface Quantity {
  value: DecimalString;
  unit: WeightUnit;
}

/** QC states (02 §4). D-03 (2026-11-03): the QC Operator makes the final decision. */
export type QcStatus =
  | 'pending'          // Gate submitted, QC has not started
  | 'in_progress'      // QC saved a draft
  | 'submitted'        // QC submitted readings
  | 'returned'         // QC Operator reopened the readings for a re-check (new revision)
  | 'accepted'         // QC Operator's final decision
  | 'accepted_with_deduction'
  | 'rejected';

export type ExitStatus = 'on_premises' | 'exited';
export type GrnStatus = 'not_recorded' | 'handwritten_recorded' | 'reference_recorded';

/** Zero-typing prefill: every value the Gate, Document and QC screens need, read from DataMan. */
export interface DataManReading { code: 'moisture' | 'impurity' | 'deduction'; value: string; unit: 'percent'; source: string }
export interface DataManRecord {
  docId: string; voucher?: string | null; grn?: string | null; challan?: string | null; grnDate?: string | null; partyInvoice?: string | null; lorryReceipt?: string | null; lotNo?: string | null; verifiedBy?: string | null; verifiedDate?: string | null;
  approvalStatus?: string | null; approvedBy?: string | null; approvedDate?: string | null; fileManagerId?: string | null; eWayBill?: string | null;
}
export interface DataManPrefillData {
  entry: { docId: string; gateNo: string; vehicle: string; partyCode: string; supplier: string; remark: string | null; arrivedAt: string | null; exitedAt: string | null };
  material: string | null;
  purchaseOrder: string | null;
  weighment: { docId: string; slipNo: string | null; itemCode: string | null; gross: string | null; tare: string | null; net: string | null; grossAt: string | null; tareAt: string | null } | null;
  weighmentCount: number;
  challan: DataManRecord | null;
  challanCount: number;
  grn: string | null;
  /** PChallanDetail.Impurity on the GRN (stores clerk), a QC reference only. */
  grnImpurity?: string | null;
  /** Unit of grnImpurity (PChallanDetail.Unit, MT for paper): a weight, not a %. */
  grnImpurityUnit?: string | null;
  deductions?: DataManDeduction[] | null;
  lab: { docId: string; weighmentDocId: string | null; itemCode: string | null; method: string | null; remarks: string | null; approvalStatus: string | null; testDate: string | null } | null;
  labCount: number;
  readings: DataManReading[];
  /** Linked values DataMan did not answer in time (e.g. 'material', 'purchaseOrder'); absent when complete. */
  partial?: string[];
}
export interface DataManPrefill { status: 'available' | 'not_found' | 'unavailable'; data: DataManPrefillData | null }
export interface DataManGateEntry { docId: string; gateNo: string; vehicle: string; partyCode: string; supplier?: string | null; material?: string | null; arrivedAt: string | null; exited: boolean; visitId: string | null; gateConfirmed: boolean }

export interface GrnQcException {
  visitId: string;
  gateEntry: string;
  vehicle: string;
  grnRef: string;
  detectedAt: string;
}

export interface ReceivingVisit {
  gateDuplicateOf?: string;
  plateOverride?: boolean;
  plateOverrideNeedsReview?: boolean;
  plateOverrideRequestedBy?: string;
  eligibility?: { qcAccepted: boolean; needsTare: boolean; readyExit: boolean; needsGrn: boolean };
  grnQcException?: 'current' | 'older';
  latestQcRevision?: Pick<QcRevision, 'revision' | 'state'> | null;
  dataMan?: DataManPrefill;
  dataManInvoice?: { docId: string; number: string };
  dataManLab?: {
    status: 'available' | 'unavailable';
    records: {
      docId: string;
      weighmentDocId: string | null;
      itemCode: string | null;
      method: string | null;
      remarks: string | null;
      approvalStatus: string | null;
      testDate: string | null;
    }[];
  };
  id: string;
  officialGateEntryRef: string;
  vehicleNumber: string;
  supplierDisplayName: string;
  materialDisplayName: string;
  challanRef: string | null;
  poRef: string | null;
  arrivedAt: Iso8601 | null;
  grossWeight: Quantity | null;
  tareWeight: Quantity | null;
  notes: string | null;
  qcStatus: QcStatus;
  exitStatus: ExitStatus;
  grnStatus: GrnStatus;
  officialGrnRef: string | null;
  handwrittenGrnRef?: string | null;
  handwrittenGrnDate?: string | null;
  /** Round 10 R9-1: an official GRN waiting for a Document Authority to approve it over the handwritten GRN. */
  pendingGrnReplacement?: PendingGrnReplacement | null;
  physicalExitAt: Iso8601 | null;
  createdAt: Iso8601;
  createdBy: string;
  updatedAt: Iso8601;
  /** Optimistic-concurrency token; echoed on writes. */
  version: number;
  /* v0.8.1 tracker fields (additive, optional; see API_CHANGES_v0.8.md). Absent on older servers. */
  /** When / by whom the final QC decision (accepted, accepted with deduction, rejected) was recorded. */
  qcDecidedAt?: Iso8601 | null;
  qcDecidedBy?: string | null;
  /** Reason of the latest QC "returned" or "rejected" decision, if any. */
  qcReturnReason?: string | null;
  /** v0.8.5 (F-21): every QC "returned" / "rejected" decision on the truck, oldest first, with time and author. */
  qcReturns?: QcReturnFact[] | null;
  /** Who recorded the physical exit (time is physicalExitAt). */
  exitRecordedBy?: string | null;
  /** When / by whom the current GRN reference was linked. */
  grnRecordedAt?: Iso8601 | null;
  grnRecordedBy?: string | null;
  /** Progress of the document package this truck belongs to (GET /receiving-visits/{id} only). */
  journey?: PackageJourney | null;
}

/** v0.8.5 (F-21): one QC return or rejection, as the tracker shows it. */
export interface QcReturnFact { at: Iso8601; by: string | null; outcome: 'returned' | 'rejected'; reason: string }

/** v0.8.1: compact gate-to-bill progress of a package, read-only, for the truck tracker. */
export interface PackageJourney {
  packageId: string;
  packageRef: string;
  status: PackageStatus;
  docsSubmittedAt: Iso8601 | null;
  docsSubmittedBy: string | null;
  plantHeadApprovedAt: Iso8601 | null;
  plantHeadApprovedBy: string | null;
  hoVerifiedAt: Iso8601 | null;
  hoVerifiedBy: string | null;
  voucherAt: Iso8601 | null;
  voucherBy: string | null;
  accountantCheckedAt: Iso8601 | null;
  accountantCheckedBy: string | null;
  headApprovedAt: Iso8601 | null;
  headApprovedBy: string | null;
  postedAt: Iso8601 | null;
  postedBy: string | null;
  returns: JourneyReturn[];
  /**
   * v0.8.5 (F-22): every truck linked to the package (single visit read only), so the truck page
   * derives stages 1–4 from the same trucks as the package page. Absent on older servers.
   */
  trucks?: ReceivingVisit[];
}

export interface JourneyReturn {
  stage: 'docs' | 'ho' | 'accountant';
  at: Iso8601 | null;
  by: string | null;
  reason: string;
}

export interface CreateReceivingVisitInput {
  officialGateEntryRef: string;
  vehicleNumber: string;
  supplierDisplayName: string;
  materialDisplayName: string;
  challanRef?: string;
  poRef?: string;
  arrivedAt?: Iso8601;
  grossWeight: Quantity;
  notes?: string;
  /** U11: reason for correcting a wrong DataMan plate (10-300 characters). */
  vehicleOverrideReason?: string;
  /** Reason for correcting a DataMan supplier in the receiving record (10-300 characters). */
  supplierOverrideReason?: string;
  /** S7-1: supervisor reason (10-300 characters) to allow a second open visit for the same plate. */
  duplicateOverrideReason?: string;
  /** Round 10 R10-1: supervisor reason (10-300 characters) to accept a plate that is not in Indian format. */
  plateFormatOverrideReason?: string;
}

export interface VisitListQuery {
  gateEntryNo?: string;
  gateWork?: 'needs_tare' | 'ready_exit' | 'waiting_qc' | 'awaiting_decision';
  search?: string;
  qcStatus?: QcStatus[];
  exitStatus?: ExitStatus;
  grnStatus?: GrnStatus | 'official_pending';
  page?: number;
  pageSize?: number;
  /** Only trucks that arrived in the last N days, newest arrival first (the work lists). */
  sinceDays?: number;
  /** Round 6.2 (U2): Receiving Register sort. Absent = newest first, as before. */
  sort?: VisitSort;
}

export type VisitSort = 'newest' | 'oldest' | 'gateEntry' | 'vehicle' | 'supplier' | 'supplierDesc';

/** The Gate work lists as numbers (GET /receiving-visits/counts), over trucks of the last `days` days. */
export interface VisitCounts { today: number; needsTare: number; readyExit: number; grnPending: number; onPremises: number; done: number; days: number }

export interface Page<T> {
  data: T[];
  page: number;
  pageSize: number;
  total: number;
}

/* ---------------- QC ---------------- */

/** Fixture measurement codes — candidates only, not a signed QC schedule (08 §2, D-02). */
export type MeasurementCode = 'moisture' | 'impurity';

export interface Measurement {
  code: MeasurementCode;
  value: DecimalString;
  unit: 'percent';
}

export interface QcRevision {
  revision: number;
  state: 'draft' | 'submitted';
  measurements: Measurement[];
  remarks: string | null;
  revisionReason: string | null;
  recordedBy: string;
  recordedAt: Iso8601;
}

export interface QcReviewNote {
  outcome: 'returned' | 'accepted' | 'accepted_with_deduction' | 'rejected';
  reason: string;
  /** True only on decisions recorded before D-03 was decided (2026-11-03). */
  demonstrationOnly: boolean;
  recordedBy: string;
  recordedAt: Iso8601;
  forRevision: number;
}

export interface QcInspection {
  inspectionId: string;
  visitId: string;
  qcStatus: QcStatus;
  revisions: QcRevision[];
  reviews: QcReviewNote[];
  deductionCalculation: { status: 'not_configured'; value: null };
}

export interface QcSubmitInput {
  measurements: Measurement[];
  remarks?: string;
  revisionReason?: string;
  /** 'draft' keeps the case In Progress; 'submit' sends it to Gate and makes it ready for the QC decision. */
  intent: 'draft' | 'submit';
}

export interface QcQueueItem {
  visit: ReceivingVisit;
  latestRevision: number | null;
  lastReturnReason: string | null;
}

/* ---------------- Timeline / audit ---------------- */

export interface TimelineEvent {
  id: string;
  at: Iso8601;
  actor: string;
  action: string;
  detail?: string;
  source: 'app' | 'manual_staff_confirmation';
  /** v0.8.1: stored action code (e.g. 'verify', 'return_to_ho'); package history only, optional. */
  code?: string;
}

/* ---------------- Reference data ---------------- */

export interface ReferenceData {
  suppliers: string[];
  materials: string[];
}

/* ---------------- Gate follow-up (SCR-08) ---------------- */

export interface RecordTareInput {
  value: DecimalString;
  /** Required when a tare is already recorded (correction with history, 02 §5). */
  correctionReason?: string;
}

export interface RecordExitInput {
  physicalExitAt: Iso8601;
  remarks?: string;
  /** Staff states the mill's own checks were done. Eligibility rules are TBC (D-04). */
  millChecksConfirmed: boolean;
}

export type RecordGrnInput =
  | { handwrittenGrnRef: string; handwrittenGrnDate: string }
  | { officialGrnRef: string; verifiedInDataManByStaff: boolean; correctionReason?: string;
      /** Round 10 R9-1: required (10-300 characters) when a handwritten GRN exists; the GRN then waits for approval. */
      replacementReason?: string };

/** Round 10 R9-1: an official GRN submitted over a handwritten GRN, waiting for approval. */
export interface PendingGrnReplacement {
  officialGrnRef: string;
  reason: string;
  requestedById: string;
  requestedBy: string;
  requestedAt: Iso8601 | null;
}

export interface GrnReplacementDecisionInput {
  decision: 'approve' | 'reject';
  note: string;
}

export interface CorrectVisitInput {
  vehicleNumber: string;
  supplierDisplayName: string;
  materialDisplayName: string;
  challanRef?: string;
  poRef?: string;
  notes?: string;
  grossWeight: Quantity;
  reason: string;
  /** Round 10 R10-1: supervisor reason (10-300 characters) to accept a plate that is not in Indian format. */
  plateFormatOverrideReason?: string;
}

/* ---------------- QC decision (D-03: recorded by the QC Operator) ---------------- */

export type QcDecisionOutcome = QcReviewNote['outcome'];
export interface QcDecisionInput {
  outcome: QcDecisionOutcome;
  reason: string;
}

/* ---------------- Accounting checks (upgrade 2026-11-03) ---------------- */

export type AccountingCheckStatus = 'pending' | 'ok' | 'issue';

/** Per-check state for the accountant review. Each check has its own status, note and author. */
export interface AccountingCheck {
  type: 'bill_passed' | 'gst_checked' | 'tds_checked';
  status: AccountingCheckStatus;
  note: string | null;
  checkedBy: string | null;
  checkedAt: Iso8601 | null;
}

export interface AccountingChecks {
  checks: AccountingCheck[];
}

/** v0.8.1 write body for POST /accounting/cases/{id}/checks: optional note omitted, never null. */
export interface AccountingChecksInput {
  checks: { type: AccountingCheck['type']; status: AccountingCheckStatus; note?: string }[];
}

/** One entry in the accountant-review checks list on a package view. */
export interface AccountingCheckEntry {
  id: string;
  checks: AccountingCheck[];
  checkedBy: string;
  checkedAt: Iso8601;
}

/* ---------------- Overview (SCR-09) ---------------- */

export interface OverviewData {
  generatedAt: Iso8601;
  receiving: { total: number; today: number; onPremises: number };
  qc: { awaitingInspection: number; inProgress: number; returned: number; awaitingReview: number; decided: number };
  gate: { needsTare: number; readyToExit: number; exitedToday: number; grnPending: number };
  documents: { draft: number; withHo: number; correctionRequested: number; verified: number; withAccounting: number; billPosted: number };
  erp: { approvalPending: number; voucherPending: number; postingPending: number; posted: number };
  oldestAwaitingQc: ReceivingVisit[];
  longestOnPremises: ReceivingVisit[];
  grnPendingList: ReceivingVisit[];
}

/* ---------------- Administration (SCR-10) ---------------- */

export interface CreateUserInput { username: string; displayName: string; roles: RoleCode[] }
export interface UpdateUserInput { displayName?: string; roles?: RoleCode[]; active?: boolean }
/** `POST /admin/users` response: the temporary password appears in this response only (brief §5.6). */
export type CreatedUser = User & { temporaryPassword?: string };
/** `POST /admin/users/{id}/reset-password` response. Shown once, never stored by the UI. */
export interface TemporaryPasswordResult { temporaryPassword: string }
/** `POST /auth/change-password` body (brief §5.6). Min 10 characters; breach list checked server-side. */
export interface ChangePasswordInput { currentPassword: string; newPassword: string }
export const MIN_PASSWORD_LENGTH = 10;

/* ---------------- Module 2: documents, Head Office, ERP milestones ---------------- */

/** Candidate categories from the 14-page sample (09 §2). NOT an approved mandatory list (D-05). */
export type DocCategory = 'supplier_invoice' | 'factory_grn' | 'weighbridge_slip' | 'qc_slip' | 'supporting_bill' | 'eway_bill';

export interface DocumentFile {
  id: string;
  name: string;
  sizeBytes: number;
  mimeType: string;
  uploadedAt: Iso8601;
  uploadedBy: string;
  /** v0.8.4 (B-17): 'unscanned' = stored while the scanner was down; listed but never served and never counts as attached. */
  scanStatus?: 'clean' | 'unscanned';
  /** Synthetic fixture rows have no file content. */
  synthetic: boolean;
}

export type HoItemCheck = 'unchecked' | 'ok' | 'issue';

export interface DocumentItem {
  category: DocCategory;
  state: 'missing' | 'attached' | 'not_applicable';
  files: DocumentFile[];
  notApplicableReason: string | null;
  /** Round 5: an Authority's decision on a not-applicable mark (absent on older servers). */
  naApproval?: 'pending_approval' | 'approved' | null;
  naDecisionNote?: string | null;
  hoCheck: HoItemCheck;
  hoNote: string | null;
}

/** Proposed package states (09 §3), not final KPMPL terminology. After HO verification the
 * package moves to Accounts (upgrade 2026-11-03): HO → Accountant → Head Accountant → Bill Posted. */
export type PackageStatus =
  | 'draft' | 'ready_for_gate_check' | 'submitted_to_ho' | 'under_ho_review'
  | 'correction_requested' | 'resubmitted' | 'verified'
  | 'with_accounting' | 'with_head_accountant' | 'accounting_approved' | 'bill_posted'
  /** v0.8.2 (B-02): the Head Accountant sent it back; Head Office re-verifies or asks the Gate for a correction. */
  | 'returned_to_ho'
  /** v0.8.4 (F-16): legacy accounting values the backend still lists (never set by current code). Shown safely, never crash a page. */
  | 'forwarded_to_head_accountant' | 'returned_to_accountant';

export interface CorrectionRequest {
  id: string;
  reason: string;
  categories: DocCategory[];
  requestedBy: string;
  requestedAt: Iso8601;
  resolvedAt: Iso8601 | null;
  responseNote: string | null;
}

export type ErpMilestoneType = 'plant_head_grn_approval' | 'purchase_voucher' | 'final_posting';

export interface ErpMilestone {
  type: ErpMilestoneType;
  status: 'pending' | 'confirmed';
  dataManRef: string | null;
  /** When it happened in DataMan, as reported by staff (not verified). */
  erpOccurredAt: Iso8601 | null;
  note: string | null;
  confirmedBy: string | null;
  confirmedAt: Iso8601 | null;
  /** Brief §6 names the column default `manual_staff_confirmation`; v0.5 fixtures used `staff_confirmed`. Both accepted. */
  source: 'manual_staff_confirmation' | 'staff_confirmed';
}

export interface Reminder {
  id: string;
  recipient: string;
  note: string;
  sentBy: string;
  sentAt: Iso8601;
}

export interface DocumentPackage {
  id: string;
  packageRef: string;
  visitIds: string[];
  invoiceRef: string | null;
  supplierDisplayName: string;
  status: PackageStatus;
  checklistVersion: string;
  items: DocumentItem[];
  submittedBy: string | null;
  submittedAt: Iso8601 | null;
  corrections: CorrectionRequest[];
  erp: ErpMilestone[];
  reminders: Reminder[];
  history: TimelineEvent[];
  /** Present once accounting has started on a verified package; null before that. */
  accounting: AccountingInfo | null;
  /** Accountant-review checks recorded while the package is with the Accountant. */
  accountingChecks: AccountingCheckEntry[];
  createdBy: string;
  createdAt: Iso8601;
  updatedAt: Iso8601;
  version: number;
}

/** Package with the linked visits resolved, for display. */
export interface DocumentPackageView extends DocumentPackage {
  visits: ReceivingVisit[];
  dataManSources?: {
    gateDocId: string;
    bills: DataManPackageRecord[] | null;
    challans: DataManPackageRecord[] | null;
  }[];
  /** When DataMan gave these records. The page keeps its last good read for two minutes. */
  dataManReadAt?: Iso8601;
  /** DataMan did not answer in time; the records shown are from an earlier read. */
  dataManStale?: boolean;
}

export interface DataManPackageRecord {
  docId: string;
  voucher?: string | null;
  documentVoucher?: string | null;
  invoice?: string | null;
  invoiceDate?: string | null;
  challan?: string | null;
  /** PChallan.MfgBillNo: the supplier invoice No. written on the GRN, before the purchase bill. */
  partyInvoice?: string | null;
  /** PChallan.GRNo: the transporter's lorry receipt (not the GRN No.). */
  lorryReceipt?: string | null;
  lotNo?: string | null;
  verifiedBy?: string | null;
  verifiedDate?: string | null;
  grn?: string | null;
  grnDate?: string | null;
  netAmount?: string | null;
  taxableValue?: string | null;
  cgst?: string | null;
  sgst?: string | null;
  ugst?: string | null;
  igst?: string | null;
  currency?: string | null;
  approvalStatus?: string | null;
  approvedBy?: string | null;
  approvedDate?: string | null;
  transferStatus?: string | null;
  transferDate?: string | null;
  fileManagerId?: string | null;
  eWayBill?: string | null;
  /** fix10: DataMan approval complete ("n/n NAME" with ApprovedDate), decided server-side. */
  approved?: boolean;
  remark?: string | null;
  // Purchase bill extras
  roundOff?: string | null;
  grossAmount?: string | null;
  billQty?: string | null;
  rate?: string | null;
  gstPer?: string | null;
  /** PurBill.WgtPayOn: 'D' = paid on the party's document weight. */
  weightPaidOn?: string | null;
  preparedBy?: string | null;
  onHold?: boolean | null;
  /** Ledger lines exist under the bill's DocId (final posting done in DataMan). */
  postedInLedger?: boolean;
  postedDate?: string | null;
  tds?: string | null;
  tdsPer?: string | null;
  tdsOnAmount?: string | null;
  tdsSection?: string | null;
  // GRN (purchase challan) extras, quantities in `unit` (MT for paper)
  partyQty?: string | null;
  receivedQty?: string | null;
  impurityQty?: string | null;
  acceptedQty?: string | null;
  unit?: string | null;
  amount?: string | null;
  exchangeRate?: string | null;
  fcRate?: string | null;
  fcAmount?: string | null;
  deductions?: DataManDeduction[] | null;
}

/** One PurBillDeduction line on a GRN (DeductionMast name: MOISTURE, OTHER REJECTION). */
export interface DataManDeduction {
  itemCode?: string | null;
  code?: string | null;
  name?: string | null;
  foundPer?: string | null;
  allowedPer?: string | null;
  deductedPer?: string | null;
  onQty?: string | null;
  deductedQty?: string | null;
  rate?: string | null;
  amount?: string | null;
  remark?: string | null;
}

/* ---------------- Accounting workflow (upgrade 2026-11-03) ---------------- */

/** Where the package is inside the accounting chain (mirrors the server's AccountingRecord). */
export type AccountingStage = 'with_accountant' | 'with_head_accountant' | 'approved' | 'posted';

/** Fields an authorized accountant may correct, each with a mandatory reason. `accountingRef`
 * is an opaque string stored exactly as typed; whether it is the internal bill reference or a
 * DataMan voucher reference is PENDING KPMPL. No amounts, tax or ledger fields exist yet. */
export type AccountingField = 'accountingRef' | 'accountantNote' | 'headAccountantNote';
/** v0.8.4 (B-11): correction rows also record money-field changes. */
export type AccountingCorrectionField = AccountingField | 'invoiceAmount' | 'gstAmount' | 'tdsAmount';

export interface AccountingCorrectionRecord {
  id: string;
  field: AccountingCorrectionField;
  oldValue: string | null;
  newValue: string | null;
  reason: string;
  correctedBy: string;
  correctedAt: Iso8601;
}

export interface AccountingInfo {
  stage: AccountingStage;
  accountingRef: string | null;
  accountantNote: string | null;
  headAccountantNote: string | null;
  startedBy: string;
  startedAt: Iso8601;
  submittedBy: string | null;
  submittedAt: Iso8601 | null;
  approvedBy: string | null;
  approvedAt: Iso8601 | null;
  postedBy: string | null;
  postedAt: Iso8601 | null;
  /** v0.8.4 (B-11): rupees as decimal strings, null until recorded. Net payable = invoice (before GST) + GST − TDS (server-computed). */
  amounts?: AccountingAmounts;
  corrections: AccountingCorrectionRecord[];
}

export interface AccountingAmounts {
  invoiceAmount: string | null;
  gstAmount: string | null;
  tdsAmount: string | null;
  netPayable: string | null;
}

export type AccountingAction =
  | { kind: 'start_accounting' }
  | { kind: 'submit_to_head_accountant'; confirmComplete: boolean; accountantNote?: string }
  | { kind: 'return_to_ho'; reason: string; failedChecks: string[] }
  | { kind: 'return_to_accountant'; reason: string }
  | { kind: 'approve_accounting'; headAccountantNote?: string }
  /** billRef is the bill reference as typed (opaque). Duplicate posting is refused server-side. */
  | { kind: 'post_bill'; billRef: string; note?: string }
  /** v0.8.4 (F-13): reason only when changing an existing value (a first entry is not a correction). */
  | { kind: 'correct_accounting'; field: AccountingField; value: string; reason?: string }
  /** v0.8.4 (B-11): reason only when changing amounts already recorded. */
  | { kind: 'record_amounts'; invoiceAmount: string; gstAmount: string; tdsAmount: string; reason?: string };

export interface CreatePackageInput { visitIds: string[]; invoiceRef?: string }
/** v0.8.4 (F-15): null clears the invoice No. */
export interface UpdatePackageInput { visitIds?: string[]; invoiceRef?: string | null }
/** Upload input. The http adapter sends multipart/form-data with fields `category` and `file` (brief §5.7). */
export interface AttachFileInput { category: DocCategory; file: File }
export interface ErpMilestoneInput {
  type: ErpMilestoneType;
  action: 'confirm' | 'reverse';
  dataManRef?: string;
  erpOccurredAt?: Iso8601;
  note?: string;
  verifiedInDataManByStaff: boolean;
}
