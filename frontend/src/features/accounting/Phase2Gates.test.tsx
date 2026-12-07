import { describe, expect, it, vi } from 'vitest';
import { renderToStaticMarkup } from 'react-dom/server';
import { MemoryRouter } from 'react-router-dom';
import type { AccountingCheckEntry, DocumentPackageView, User } from '../../domain/types';
import { pkg, user } from '../../test/fixtures081';

/** v0.8.3 (B-04/B-05/F-05): the accounting bar follows the server rules. */
let current: User | null = null;
vi.mock('../../auth/AuthContext', () => ({ useAuth: () => ({ user: current }) }));
const { AccountingCase } = await import('./AccountingPages');

const render = (p: DocumentPackageView) => renderToStaticMarkup(<MemoryRouter><AccountingCase p={p} onChanged={() => undefined} /></MemoryRouter>);
const button = (html: string, testId: string) => html.match(new RegExp(`<button[^>]*data-testid="${testId}"[^>]*>`))?.[0] ?? '';
const checks = (tds: 'ok' | 'issue' = 'ok'): AccountingCheckEntry[] => [{ id: 'c1', checkedBy: 'Accountant', checkedAt: '2026-11-01T14:00:00.000Z', checks: [
  { type: 'bill_passed', status: 'ok', note: null, checkedBy: 'Accountant', checkedAt: '2026-11-01T14:00:00.000Z' },
  { type: 'gst_checked', status: 'ok', note: null, checkedBy: 'Accountant', checkedAt: '2026-11-01T14:00:00.000Z' },
  { type: 'tds_checked', status: tds, note: tds === 'issue' ? 'TDS section?' : null, checkedBy: 'Accountant', checkedAt: '2026-11-01T14:00:00.000Z' },
] }];
const withHead = (over: Partial<DocumentPackageView> = {}) => pkg({ status: 'with_head_accountant', accountingChecks: checks(),
  accounting: { ...pkg().accounting!, stage: 'with_head_accountant', submittedAt: '2026-11-01T15:00:00.000Z', submittedBy: 'Accountant' }, ...over });

describe('accounting gates (v0.8.3)', () => {
  it('F-05/B-05: hand-over stays disabled until all three checks are recorded', () => {
    current = user(['accountant']);
    const html = render(pkg());
    expect(button(html, 'handover')).toMatch(/ disabled=""/);
    expect(html).toContain('data-testid="handover-needs-checks"');
    // v0.8.4 (B-11): checks recorded but no amounts yet — still disabled, with the amounts note.
    const noAmounts = render(pkg({ accountingChecks: checks('issue') }));
    expect(button(noAmounts, 'handover')).toMatch(/ disabled=""/);
    expect(noAmounts).toContain('data-testid="handover-needs-amounts"');
    const ready = render(pkg({ accountingChecks: checks('issue'), accounting: { ...pkg().accounting!, amounts: { invoiceAmount: '100000.00', gstAmount: '18000.00', tdsAmount: '1000.00', netPayable: '117000.00' } } })); // an issue counts as recorded
    expect(button(ready, 'handover')).not.toMatch(/ disabled=""/);
    expect(ready).not.toContain('data-testid="handover-needs-checks"');
  });

  it('B-05: approval needs all three checks passed on the server', () => {
    current = user(['head_accountant']);
    expect(button(render(withHead()), 'approve')).not.toMatch(/ disabled=""/);
    const open = render(withHead({ accountingChecks: checks('issue') }));
    expect(button(open, 'approve')).toMatch(/ disabled=""/);
    expect(open).toContain('data-testid="checks-must-pass"');
  });

  it('B-04: the Head Accountant who prepared the accounting cannot approve or post it', () => {
    current = user(['head_accountant']); // displayName "Test head_accountant"
    const mine = render(withHead({ accounting: { ...withHead().accounting!, startedBy: 'Test head_accountant' } }));
    expect(button(mine, 'approve')).toMatch(/ disabled=""/);
    expect(mine).toContain('data-testid="maker-checker-note"');
    const approved = render(withHead({ status: 'accounting_approved', accounting: { ...withHead().accounting!, stage: 'approved', submittedBy: 'Test head_accountant' } }));
    expect(button(approved, 'post-bill')).toMatch(/ disabled=""/);
  });
});
