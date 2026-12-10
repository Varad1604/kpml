/**
 * v0.8.3 Phase 2 rules in the MOCK adapter (demo mode matches the server):
 * B-06 exit needs a final QC decision, B-07 GRN / package eligibility, B-08 duplicate invoice and
 * bill reference, B-05 checks gate approval, B-04 maker-checker.
 */
import { beforeEach, describe, expect, it } from 'vitest';
import { mockAdapter as api, mockControls, resetDemoData } from './mockAdapter';
import { MOCK_DEMO_PASSWORD } from '../../auth/demoAccounts';
import type { AccountingChecksInput, QcSubmitInput } from '../../domain/types';

const o = (k: string, v: number) => ({ idempotencyKey: k, expectedVersion: v });
let n = 0;
const readings: QcSubmitInput = { measurements: [{ code: 'moisture', value: '9.50', unit: 'percent' }, { code: 'impurity', value: '1.00', unit: 'percent' }], intent: 'submit' };
const allOk: AccountingChecksInput = { checks: [{ type: 'bill_passed', status: 'ok' }, { type: 'gst_checked', status: 'ok' }, { type: 'tds_checked', status: 'ok' }] };

async function newVisit(supplier = 'Demo Supplier P2') {
  await api.login('demo-gate', MOCK_DEMO_PASSWORD);
  return api.createVisit({ officialGateEntryRef: `DEMO-P2-${++n}`, vehicleNumber: 'DEMO-MH-P2', supplierDisplayName: supplier, materialDisplayName: 'Domestic Waste Paper',
    grossWeight: { value: '15000.000', unit: 'kg' } }, { idempotencyKey: `p2-create-${n}` });
}
async function decide(id: string, outcome: 'accepted' | 'rejected' | 'returned', tag: string) {
  await api.login('demo-qc', MOCK_DEMO_PASSWORD);
  await api.submitQc(id, readings, o(`p2-qc-${tag}`, (await api.getVisit(id)).version));
  await api.decideQc(id, { outcome, reason: outcome === 'accepted' ? '' : 'Demo reason' }, o(`p2-dec-${tag}`, (await api.getVisit(id)).version));
}
async function gate<T>(fn: (version: number) => Promise<T>, id: string) {
  await api.login('demo-gate', MOCK_DEMO_PASSWORD);
  return fn((await api.getVisit(id)).version);
}
async function cleared(supplier?: string) {
  const v = await newVisit(supplier);
  await decide(v.id, 'accepted', v.id);
  await gate((ver) => api.recordTare(v.id, { value: '5000.000' }, o(`p2-tare-${v.id}`, ver)), v.id);
  await gate((ver) => api.recordGrn(v.id, { officialGrnRef: `GRN-${v.id}`, verifiedInDataManByStaff: true }, o(`p2-grn-${v.id}`, ver)), v.id);
  await gate((ver) => api.recordExit(v.id, { physicalExitAt: new Date().toISOString(), remarks: '', millChecksConfirmed: true }, o(`p2-exit-${v.id}`, ver)), v.id);
  return v.id;
}

describe('v0.8.3 Phase 2 rules (mock)', () => {
  beforeEach(() => { mockControls.set({ latencyMs: 0, failNextWrite: false }); resetDemoData(); });

  it('searches the package reference and returns matching counts', async () => {
    await api.login('demo-docs', MOCK_DEMO_PASSWORD);
    const result = await api.packagePage({ page: 1, sort: 'newest', status: '', search: 'pkg-0003' });
    expect(result.data.map(p => p.packageRef)).toEqual(['DEMO-PKG-0003']);
    expect(result.total).toBe(1);
  });

  it('B-06/B-07: exit needs a QC decision and rejected loads get no GRN', async () => {
    const v = await newVisit();
    await gate((ver) => api.recordTare(v.id, { value: '5000.000' }, o('t1', ver)), v.id);
    await api.login('demo-qc', MOCK_DEMO_PASSWORD);
    await api.submitQc(v.id, readings, o('q1', (await api.getVisit(v.id)).version));
    await expect(gate((ver) => api.recordExit(v.id, { physicalExitAt: new Date().toISOString(), remarks: '', millChecksConfirmed: true }, o('e1', ver)), v.id))
      .rejects.toMatchObject({ code: 'DOMAIN_RULE', meta: { serverCode: 'QC_NOT_CLEARED' } });
    await expect(gate((ver) => api.recordGrn(v.id, { officialGrnRef: 'G1', verifiedInDataManByStaff: true }, o('g1', ver)), v.id))
      .rejects.toMatchObject({ meta: { serverCode: 'VISIT_NOT_ELIGIBLE' } });
    await api.login('demo-qc', MOCK_DEMO_PASSWORD);
    await api.decideQc(v.id, { outcome: 'rejected', reason: 'Fungus' }, o('d1', (await api.getVisit(v.id)).version));
    const out = await gate((ver) => api.recordExit(v.id, { physicalExitAt: new Date().toISOString(), remarks: 'Back to supplier', millChecksConfirmed: true }, o('e2', ver)), v.id);
    expect(out.exitStatus).toBe('exited');
    await expect(gate((ver) => api.recordGrn(v.id, { officialGrnRef: 'G1', verifiedInDataManByStaff: true }, o('g2', ver)), v.id))
      .rejects.toMatchObject({ message: 'QC rejected this load. A GRN No. is not recorded for a rejected load.' });
  }, 20_000);

  it('releases an accepted truck and records the GRN after exit', async () => {
    const v = await newVisit();
    await decide(v.id, 'accepted', v.id);
    await gate((ver) => api.recordTare(v.id, { value: '5000.000' }, o('tare-before-grn', ver)), v.id);
    const recordExit = (ver: number) => api.recordExit(v.id,
      { physicalExitAt: new Date().toISOString(), millChecksConfirmed: true }, o('exit-before-grn', ver));
    const exited = await gate(recordExit, v.id);
    expect(exited.exitStatus).toBe('exited');
    expect(exited.grnStatus).toBe('not_recorded');
    expect((await api.listVisits({ grnStatus: 'official_pending' })).data.some((row) => row.id === v.id)).toBe(true);
    const linked = await gate((ver) => api.recordGrn(v.id,
      { officialGrnRef: 'QA-GRN', verifiedInDataManByStaff: true }, o('grn-after-exit', ver)), v.id);
    expect(linked.exitStatus).toBe('exited');
    expect((await api.listVisits({ grnStatus: 'official_pending' })).data.some((row) => row.id === v.id)).toBe(false);
  });

  it('B-07/B-08: only cleared trucks join a package; one supplier invoice per financial year', async () => {
    const raw = await newVisit();
    await api.login('demo-docs', MOCK_DEMO_PASSWORD);
    await expect(api.createPackage({ visitIds: [raw.id], invoiceRef: 'INV/9' }, { idempotencyKey: 'pk0' })).rejects.toMatchObject({ meta: { serverCode: 'VISIT_NOT_ELIGIBLE' } });
    const a = await cleared(); const b = await cleared(); const c = await cleared('Other Supplier');
    await api.login('demo-docs', MOCK_DEMO_PASSWORD);
    const first = await api.createPackage({ visitIds: [a], invoiceRef: 'INV/0009' }, { idempotencyKey: 'pk1' });
    await expect(api.createPackage({ visitIds: [b], invoiceRef: ' inv-0009 ' }, { idempotencyKey: 'pk2' }))
      .rejects.toMatchObject({ code: 'DUPLICATE_CANDIDATE', httpStatus: 409, meta: { serverCode: 'DUPLICATE_INVOICE', packageRef: first.packageRef } });
    expect((await api.createPackage({ visitIds: [c], invoiceRef: 'INV/0009' }, { idempotencyKey: 'pk3' })).status).toBe('draft');
    const second = await api.createPackage({ visitIds: [b], invoiceRef: 'INV/0010' }, { idempotencyKey: 'pk4' });
    await expect(api.updatePackage(second.id, { invoiceRef: 'inv 0009' }, o('pk5', second.version))).rejects.toMatchObject({ meta: { serverCode: 'DUPLICATE_INVOICE' } });
  }, 20_000); // mock delays add up; this walk takes ~4 s

  it('B-04/B-05: the preparer cannot approve; approval needs all checks passed', async () => {
    await api.login('demo-docs', MOCK_DEMO_PASSWORD);
    const start = (await api.listPackages('gate')).find((x) => x.packageRef === 'DEMO-PKG-0003')!;
    await api.login('demo-headacc', MOCK_DEMO_PASSWORD);
    let p = await api.accountingAction(start.id, { kind: 'start_accounting' }, o('m1', start.version));
    p = await api.recordAccountingChecks(p.id, { checks: [allOk.checks[0]!, allOk.checks[1]!, { type: 'tds_checked', status: 'issue', note: 'TDS section?' }] }, o('m2', p.version));
    p = await api.accountingAction(p.id, { kind: 'record_amounts', invoiceAmount: '100000', gstAmount: '18000', tdsAmount: '1000' }, o('m2a', p.version)); // v0.8.4 (B-11)
    p = await api.accountingAction(p.id, { kind: 'submit_to_head_accountant', confirmComplete: true }, o('m3', p.version));
    await expect(api.accountingAction(p.id, { kind: 'approve_accounting' }, o('m4', p.version))).rejects.toMatchObject({ code: 'FORBIDDEN', meta: { serverCode: 'MAKER_CHECKER_VIOLATION' } });
    // Another person still cannot approve while TDS has an open issue.
    p = await api.accountingAction(p.id, { kind: 'return_to_accountant', reason: 'Fix TDS' }, o('m5', p.version));
    await api.login('demo-accountant', MOCK_DEMO_PASSWORD);
    p = await api.recordAccountingChecks(p.id, allOk, o('m6', p.version));
    p = await api.accountingAction(p.id, { kind: 'submit_to_head_accountant', confirmComplete: true }, o('m7', p.version));
    await api.login('demo-headacc', MOCK_DEMO_PASSWORD);
    // The Head Accountant started this record, so maker-checker still applies to them.
    await expect(api.accountingAction(p.id, { kind: 'approve_accounting' }, o('m8', p.version))).rejects.toMatchObject({ meta: { serverCode: 'MAKER_CHECKER_VIOLATION' } });
  });
});
