import { describe, expect, it } from 'vitest';
import { buildTracker, formatDuration, journeyFromPackage } from './journey';
import { pkg, visit } from '../test/fixtures081';

describe('truck tracker (v0.8.1)', () => {
  it('labels submitted readings as awaiting a QC decision', () => {
    const tracker = buildTracker([visit({ qcStatus: 'submitted', exitStatus: 'on_premises', grnStatus: 'not_recorded' })], null);
    expect(tracker.stages[1]).toMatchObject({ state: 'current', label: { en: 'Awaiting QC decision' } });
  });
  it('always has the nine stages in order', () => {
    const t = buildTracker([visit()], journeyFromPackage(pkg()));
    expect(t.stages.map((s) => s.key)).toEqual(['gate', 'qc', 'exit', 'grn', 'docs', 'ho', 'accountant', 'head', 'posted']);
    expect(t.stages.map((s) => s.n)).toEqual([1, 2, 3, 4, 5, 6, 7, 8, 9]);
  });

  it('marks done / current / future and the time from the previous stage', () => {
    const t = buildTracker([visit()], journeyFromPackage(pkg()), Date.parse('2026-11-01T16:30:00.000Z'));
    expect(t.stages.map((s) => s.state)).toEqual(['done', 'done', 'done', 'done', 'done', 'done', 'current', 'future', 'future']);
    expect(t.stages[1]!.by).toBe('QC Op');
    expect(t.stages[1]!.sincePrevMs).toBe(60 * 60000); // gate 04:30 → QC 05:30
    expect(t.stages[4]!.at).toBe('2026-11-01T11:00:00.000Z'); // docs: max(sent 10:00, plant head 11:00)
    expect(t.stages[5]!.at).toBe('2026-11-01T13:00:00.000Z'); // HO: max(verified 12:00, voucher 13:00)
    expect(t.complete).toBe(false);
    expect(t.totalMs).toBeNull();
    expect(formatDuration(t.runningMs!)).toBe('12h 0m'); // 04:30 → 16:30
  });

  it('documentation is not done until the Plant Head GRN approval is confirmed', () => {
    const p = pkg({ status: 'submitted_to_ho', accounting: null, history: [] });
    p.erp[0] = { ...p.erp[0]!, status: 'pending', confirmedAt: null, confirmedBy: null };
    const t = buildTracker([visit()], journeyFromPackage(p));
    expect(t.stages[4]!.state).toBe('current');
  });

  it('shows a Returned tag with the reason instead of listing events', () => {
    const p = pkg({
      corrections: [{ id: 'c1', reason: 'Invoice unreadable', categories: ['supplier_invoice'], requestedBy: 'HO Staff', requestedAt: '2026-11-01T10:30:00.000Z', resolvedAt: '2026-11-01T10:50:00.000Z', responseNote: 'fixed' }],
      history: [
        { id: 'h1', at: '2026-11-01T12:00:00.000Z', actor: 'HO Staff', action: 'Documents verified by Head Office', source: 'app' },
        { id: 'h2', at: '2026-11-01T15:00:00.000Z', actor: 'Head Acc', action: 'Returned to Accountant', detail: 'TDS rate wrong', source: 'app' },
      ],
    });
    const t = buildTracker([visit({ qcReturnReason: 'Moisture re-check' })], journeyFromPackage(p));
    expect(t.stages[1]!.returns.map((r) => r.reason)).toEqual(['Moisture re-check']);
    expect(t.stages[4]!.returns.map((r) => r.reason)).toEqual(['Invoice unreadable']);
    expect(t.stages[6]!.returns.map((r) => r.reason)).toEqual(['TDS rate wrong']);
    expect(t.stages[8]!.returns).toEqual([]);
  });

  it('v0.8.3 (F-04): "current" is the stage after the last done one, never an unfinished earlier stage', () => {
    // A truck without a GRN No. in a package that has moved on to Accounts: GRN stays not-done,
    // but "Now" is the Accountant stage (the old rule showed "Now: GRN" behind finished work).
    const t = buildTracker([visit({ grnStatus: 'not_recorded', officialGrnRef: null, grnRecordedAt: null, grnRecordedBy: null })], journeyFromPackage(pkg()));
    expect(t.stages[3]!.done).toBe(false);
    expect(t.stages[3]!.state).toBe('future');
    expect(t.stages.map((s) => s.state)).toEqual(['done', 'done', 'done', 'future', 'done', 'done', 'current', 'future', 'future']);
    expect(t.stages.filter((s) => s.state === 'current')).toHaveLength(1);
  });

  it('QC rejected (nothing after it done) keeps QC as the current stage with a Returned tag', () => {
    const t = buildTracker([visit({ qcStatus: 'rejected', qcReturnReason: 'Fungus', exitStatus: 'on_premises', physicalExitAt: null, grnStatus: 'not_recorded', officialGrnRef: null })], null);
    expect(t.stages[1]!.state).toBe('current');
    expect(t.stages[1]!.returns[0]!.reason).toBe('Fungus');
  });

  it('computes the total time gate entry → bill posted once posted', () => {
    const p = pkg({ status: 'bill_posted' });
    p.accounting = { ...p.accounting!, stage: 'posted', submittedAt: '2026-11-01T15:00:00.000Z', submittedBy: 'Accountant',
      approvedAt: '2026-11-01T16:00:00.000Z', approvedBy: 'Head Acc', postedAt: '2026-11-02T06:45:00.000Z', postedBy: 'Head Acc' };
    const t = buildTracker([visit()], journeyFromPackage(p));
    expect(t.stages.every((s) => s.state === 'done')).toBe(true);
    expect(t.complete).toBe(true);
    expect(t.runningMs).toBeNull();
    expect(formatDuration(t.totalMs!)).toBe('26h 15m'); // 01 Nov 04:30 → 02 Nov 06:45
    expect(t.stages[8]!.sincePrevMs).toBe((14 * 60 + 45) * 60000);
  });

  it('a package with two trucks waits for both', () => {
    // v0.8.3 (B-06): an undecided truck cannot have left, so the second truck is still on site.
    const t = buildTracker([visit(), visit({ id: 'v2', createdAt: '2026-11-01T05:00:00.000Z', qcStatus: 'submitted', qcDecidedAt: null, qcDecidedBy: null,
      exitStatus: 'on_premises', physicalExitAt: null, exitRecordedBy: null, grnStatus: 'not_recorded', officialGrnRef: null, grnRecordedAt: null, grnRecordedBy: null })], null);
    expect(t.stages[0]!.at).toBe('2026-11-01T04:30:00.000Z');
    expect(t.stages[1]!.state).toBe('current');
  });

  it('v0.8.2: a Head Accountant return to HO puts stage 6 back to current, Returned on stages 6 and 8', () => {
    const ret = { id: 'h3', at: 'Sun 2026-11-01 9:30 PM IST (UTC+05:30)', actor: 'Head Acc', action: 'Returned to Head Office', detail: 'Returned to Head Office: GSTIN mismatch (failed: gst_checked)', source: 'app' as const, code: 'return_to_ho' };
    const returned = pkg({ status: 'returned_to_ho', history: [...pkg().history, ret] });
    const t = buildTracker([visit()], journeyFromPackage(returned));
    expect(t.stages[5]!.state).toBe('current');
    expect(t.stages[5]!.returns.map((r) => r.reason)).toEqual([ret.detail]);
    expect(t.stages[7]!.returns.map((r) => r.reason)).toEqual([ret.detail]);
    expect(t.stages.slice(6).every((s) => !s.done)).toBe(true);
    // Once HO re-verifies and Accounts restarts, stage 6 keeps its history but stage 8 is clean again.
    const restarted = buildTracker([visit()], journeyFromPackage(pkg({ status: 'with_accounting', history: [...pkg().history, ret] })));
    expect(restarted.stages[5]!.state).toBe('done');
    expect(restarted.stages[5]!.returns).toHaveLength(1);
    expect(restarted.stages[7]!.returns).toEqual([]);
  });
});
