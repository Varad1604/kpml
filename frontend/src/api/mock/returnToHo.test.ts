/**
 * v0.8.2 (B-02/F-06/F-01) against the MOCK adapter: Head Accountant returns to Head Office →
 * returned_to_ho → HO re-verifies → accounting restarts on the same record → approve →
 * DataMan final posting by the Head Accountant → bill posted.
 */
import { describe, expect, it } from 'vitest';
import { api } from '../index';
import { MOCK_DEMO_PASSWORD } from '../../auth/demoAccounts';

const o = (k: string, v: number) => ({ idempotencyKey: k, expectedVersion: v });

describe('Head Accountant return to Head Office (mock)', () => {
  it('lands in returned_to_ho, HO re-verifies, accounting restarts and the bill can be posted', async () => {
    await api.login('demo-docs', MOCK_DEMO_PASSWORD);
    const start = (await api.listPackages('gate')).find((x) => x.packageRef === 'DEMO-PKG-0003');
    if (!start) throw new Error('DEMO-PKG-0003 fixture missing');
    await api.login('demo-accountant', MOCK_DEMO_PASSWORD);
    let p = await api.accountingAction(start.id, { kind: 'start_accounting' }, o('r-start', start.version));
    p = await api.accountingAction(p.id, { kind: 'correct_accounting', field: 'accountingRef', value: 'DEMO-AC-1' }, o('r-corr', p.version)); // v0.8.4 (F-13): first entry
    p = await api.accountingAction(p.id, { kind: 'record_amounts', invoiceAmount: '100000', gstAmount: '18000', tdsAmount: '1000' }, o('r-amt', p.version)); // v0.8.4 (B-11)
    p = await api.recordAccountingChecks(p.id, { checks: [{ type: 'bill_passed', status: 'ok' }, { type: 'gst_checked', status: 'ok' }, { type: 'tds_checked', status: 'ok' }] }, o('r-chk', p.version)); // v0.8.3 (B-05)
    p = await api.accountingAction(p.id, { kind: 'submit_to_head_accountant', confirmComplete: true }, o('r-sub', p.version));
    // The Accountant cannot return to HO.
    await expect(api.accountingAction(p.id, { kind: 'return_to_ho', reason: 'x', failedChecks: ['gst_checked'] }, o('r-acc', p.version))).rejects.toMatchObject({ code: 'FORBIDDEN' });

    await api.login('demo-headacc', MOCK_DEMO_PASSWORD);
    await expect(api.accountingAction(p.id, { kind: 'return_to_ho', reason: '', failedChecks: ['gst_checked'] }, o('r-empty', p.version))).rejects.toMatchObject({ code: 'VALIDATION_FAILED' });
    p = await api.accountingAction(p.id, { kind: 'return_to_ho', reason: 'GSTIN mismatch', failedChecks: ['gst_checked'] }, o('r-ret', p.version));
    expect(p.status).toBe('returned_to_ho');
    expect(p.history.at(-1)).toMatchObject({ action: 'Returned to Head Office', code: 'return_to_ho' });

    await api.login('demo-ho', MOCK_DEMO_PASSWORD);
    expect((await api.listPackages('ho')).some((x) => x.id === p.id && x.status === 'returned_to_ho')).toBe(true);
    p = await api.packageAction(p.id, { kind: 'verify' }, o('r-verify', p.version));
    expect(p.status).toBe('verified');

    await api.login('demo-accountant', MOCK_DEMO_PASSWORD);
    p = await api.accountingAction(p.id, { kind: 'start_accounting' }, o('r-restart', p.version));
    expect(p.status).toBe('with_accounting');
    expect(p.accounting).toMatchObject({ stage: 'with_accountant', accountingRef: 'DEMO-AC-1', submittedBy: null, approvedBy: null });
    expect(p.accounting?.corrections).toHaveLength(0); // v0.8.4 (F-13): the first entry is not a correction
    expect(p.accounting?.accountingRef).toBe("DEMO-AC-1"); expect(p.accounting?.amounts?.netPayable).toBe("117000.00"); // kept across the restart
    expect(p.accountingChecks).toEqual([]);
    p = await api.recordAccountingChecks(p.id, { checks: [{ type: 'bill_passed', status: 'ok' }, { type: 'gst_checked', status: 'ok' }, { type: 'tds_checked', status: 'ok' }] }, o('r-chk2', p.version));
    p = await api.accountingAction(p.id, { kind: 'submit_to_head_accountant', confirmComplete: true }, o('r-sub2', p.version));

    await api.login('demo-headacc', MOCK_DEMO_PASSWORD);
    p = await api.accountingAction(p.id, { kind: 'approve_accounting' }, o('r-appr', p.version));
    expect(p.status).toBe('accounting_approved');
    // v0.8.4 (B-12): approved accounting is locked, as on the server.
    await expect(api.accountingAction(p.id, { kind: 'correct_accounting', field: 'headAccountantNote', value: 'late', reason: 'late' }, o('r-late', p.version)))
      .rejects.toMatchObject({ meta: { serverCode: 'LOCKED_AFTER_APPROVAL' } });
    // F-01: DataMan milestones stay recordable in accounting states.
    for (const [i, type] of (['plant_head_grn_approval', 'purchase_voucher'] as const).entries()) {
      if (p.erp.find((m) => m.type === type)?.status === 'confirmed') continue;
      // Plant Head approval by Document Authority (the mock HO lacks erp.plant_head_approval — F-07, later phase); voucher by HO.
      await api.login(type === 'plant_head_grn_approval' ? 'demo-docs' : 'demo-ho', MOCK_DEMO_PASSWORD);
      p = await api.recordErpMilestone(p.id, { type, action: 'confirm', dataManRef: `DEMO-${i}`, verifiedInDataManByStaff: true }, o('r-erp-' + type, p.version));
    }
    await api.login('demo-headacc', MOCK_DEMO_PASSWORD);
    p = await api.recordErpMilestone(p.id, { type: 'final_posting', action: 'confirm', verifiedInDataManByStaff: true }, o('r-final', p.version));
    expect(p.erp.find((m) => m.type === 'final_posting')?.status).toBe('confirmed');
    p = await api.accountingAction(p.id, { kind: 'post_bill', billRef: 'DEMO-BILL-082' }, o('r-post', p.version));
    expect(p.status).toBe('bill_posted');
    // v0.8.4 (B-13): the DataMan trail cannot be reversed on a posted bill.
    await expect(api.recordErpMilestone(p.id, { type: 'final_posting', action: 'reverse', note: 'late', verifiedInDataManByStaff: true }, o('r-rev', p.version)))
      .rejects.toMatchObject({ meta: { serverCode: 'LOCKED_AFTER_POSTING' } });
  }, 60_000);
});
