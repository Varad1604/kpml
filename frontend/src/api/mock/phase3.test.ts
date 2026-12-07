/** v0.8.4 Phase 3 rules in the MOCK adapter (parity with the backend, F-18). */
import { beforeEach, describe, expect, it } from 'vitest';
import { mockAdapter as api, resetDemoData } from './mockAdapter';
import { MOCK_DEMO_PASSWORD } from '../../auth/demoAccounts';

const o = (k: string, v: number) => ({ idempotencyKey: k, expectedVersion: v });

describe('v0.8.4 Phase 3 rules (mock)', () => {
  beforeEach(() => { resetDemoData(); });

  it('B-14 / B-15: weights and QC are locked after exit', async () => {
    await api.login('demo-gate', MOCK_DEMO_PASSWORD);
    const exited = await api.getVisit('demo-visit-005');
    expect(exited.exitStatus).toBe('exited');
    await expect(api.recordTare(exited.id, { value: '5600', correctionReason: 'late' }, o('t1', exited.version))).rejects.toMatchObject({ meta: { serverCode: 'LOCKED_AFTER_EXIT' } });
    await api.login('demo-qc', MOCK_DEMO_PASSWORD);
    const submitted = await api.getVisit('demo-visit-001');
    expect(submitted.exitStatus).toBe('exited');
    await expect(api.submitQc(submitted.id, { measurements: [{ code: 'moisture', value: '9.00', unit: 'percent' }, { code: 'impurity', value: '1.00', unit: 'percent' }], intent: 'submit', revisionReason: 'late' } as never, o('q1', submitted.version)))
      .rejects.toMatchObject({ meta: { serverCode: 'LOCKED_AFTER_EXIT' } });
  });

  it('F-15: an invoice No. can be added later and a blank clears it to null', async () => {
    await api.login('demo-docs', MOCK_DEMO_PASSWORD);
    let p = (await api.listPackages('gate')).find((x) => x.packageRef === 'DEMO-PKG-0002')!;
    p = await api.updatePackage(p.id, { invoiceRef: null }, o('i1', p.version));
    expect(p.invoiceRef).toBeNull();
    p = await api.updatePackage(p.id, { invoiceRef: 'DEMO-INV-0999' }, o('i2', p.version));
    expect(p.invoiceRef).toBe('DEMO-INV-0999');
  });
});
