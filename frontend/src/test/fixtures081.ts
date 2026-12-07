import type { DocumentPackageView, ReceivingVisit, User } from '../domain/types';

/** Small hand-built records for the v0.8.1 tests (no adapter, no storage). */
export const user = (roles: User['roles']): User => ({ id: 'u-' + roles.join('-'), username: roles[0]!, displayName: 'Test ' + roles[0]!, roles, synthetic: true, active: true });

export const visit = (over: Partial<ReceivingVisit> = {}): ReceivingVisit => ({
  id: 'v1', officialGateEntryRef: 'GE-0001', vehicleNumber: 'MH12AB1234', supplierDisplayName: 'Supplier A', materialDisplayName: 'Maize',
  challanRef: null, poRef: null, arrivedAt: '2026-11-01T04:30:00.000Z', grossWeight: { value: '15000.000', unit: 'kg' }, tareWeight: { value: '5000.000', unit: 'kg' },
  notes: null, qcStatus: 'accepted', exitStatus: 'exited', grnStatus: 'reference_recorded', officialGrnRef: '0008-HO',
  physicalExitAt: '2026-11-01T07:00:00.000Z', createdAt: '2026-11-01T04:30:00.000Z', createdBy: 'Gate Op', updatedAt: '2026-11-01T08:00:00.000Z', version: 4,
  qcDecidedAt: '2026-11-01T05:30:00.000Z', qcDecidedBy: 'QC Op', qcReturnReason: null, exitRecordedBy: 'Gate Op',
  grnRecordedAt: '2026-11-01T08:00:00.000Z', grnRecordedBy: 'Gate Op', ...over,
});

export const pkg = (over: Partial<DocumentPackageView> = {}): DocumentPackageView => ({
  id: 'p1', packageRef: 'PKG-0001', visitIds: ['v1'], invoiceRef: 'INV-77', supplierDisplayName: 'Supplier A', status: 'with_accounting',
  checklistVersion: 'demo-checklist-0 (not approved)',
  items: [
    { category: 'supplier_invoice', state: 'attached', files: [{ id: 'f1', name: 'invoice.pdf', sizeBytes: 1000, mimeType: 'application/pdf', uploadedAt: '2026-11-01T09:00:00.000Z', uploadedBy: 'Doc', synthetic: true }], notApplicableReason: null, hoCheck: 'ok', hoNote: null },
    { category: 'factory_grn', state: 'attached', files: [{ id: 'f2', name: 'grn.pdf', sizeBytes: 1000, mimeType: 'application/pdf', uploadedAt: '2026-11-01T09:00:00.000Z', uploadedBy: 'Doc', synthetic: true }], notApplicableReason: null, hoCheck: 'ok', hoNote: null },
    { category: 'weighbridge_slip', state: 'not_applicable', files: [], notApplicableReason: 'n/a', hoCheck: 'unchecked', hoNote: null },
    { category: 'qc_slip', state: 'not_applicable', files: [], notApplicableReason: 'n/a', hoCheck: 'unchecked', hoNote: null },
    { category: 'supporting_bill', state: 'not_applicable', files: [], notApplicableReason: 'n/a', hoCheck: 'unchecked', hoNote: null },
    { category: 'eway_bill', state: 'not_applicable', files: [], notApplicableReason: 'n/a', hoCheck: 'unchecked', hoNote: null },
  ],
  submittedBy: 'Doc Authority', submittedAt: '2026-11-01T10:00:00.000Z',
  corrections: [],
  erp: [
    { type: 'plant_head_grn_approval', status: 'confirmed', dataManRef: 'PH-1', erpOccurredAt: null, note: null, confirmedBy: 'HO Staff', confirmedAt: '2026-11-01T11:00:00.000Z', source: 'manual_staff_confirmation' },
    { type: 'purchase_voucher', status: 'confirmed', dataManRef: 'PV-1', erpOccurredAt: null, note: null, confirmedBy: 'HO Staff', confirmedAt: '2026-11-01T13:00:00.000Z', source: 'manual_staff_confirmation' },
    { type: 'final_posting', status: 'pending', dataManRef: null, erpOccurredAt: null, note: null, confirmedBy: null, confirmedAt: null, source: 'manual_staff_confirmation' },
  ],
  reminders: [],
  history: [
    { id: 'h1', at: '2026-11-01T12:00:00.000Z', actor: 'HO Staff', action: 'Documents verified by Head Office', source: 'app', code: 'verify' },
  ],
  accounting: {
    stage: 'with_accountant', accountingRef: null, accountantNote: null, headAccountantNote: null, startedBy: 'Accountant', startedAt: '2026-11-01T14:00:00.000Z',
    submittedBy: null, submittedAt: null, approvedBy: null, approvedAt: null, postedBy: null, postedAt: null, corrections: [],
  },
  accountingChecks: [],
  createdBy: 'Doc', createdAt: '2026-11-01T09:00:00.000Z', updatedAt: '2026-11-01T14:00:00.000Z', version: 9,
  visits: [visit()], ...over,
});
