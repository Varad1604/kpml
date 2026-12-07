import { describe, expect, it, vi } from 'vitest';
import { renderToStaticMarkup } from 'react-dom/server';
import { MemoryRouter } from 'react-router-dom';
import type { DocumentPackageView, User } from '../../domain/types';
import { pkg, user } from '../../test/fixtures081';

let current: User | null = null;
vi.mock('../../auth/AuthContext', () => ({ useAuth: () => ({ user: current }) }));
const { AccountingCase } = await import('./AccountingPages');
const { ErpPanel } = await import('../documents/shared');

const caseHtml = (p: DocumentPackageView) => renderToStaticMarkup(<MemoryRouter><AccountingCase p={p} onChanged={() => undefined} /></MemoryRouter>);
const erpHtml = (p: DocumentPackageView) => renderToStaticMarkup(<MemoryRouter><ErpPanel p={p} canConfirm onChanged={() => undefined} /></MemoryRouter>);
const withHead = (status: DocumentPackageView['status']) => pkg({ status, accounting: { ...pkg().accounting!, stage: status === 'accounting_approved' ? 'approved' : 'with_head_accountant', submittedBy: 'Accountant', submittedAt: '2026-11-01T15:00:00.000Z' } });
/** Confirm buttons in the DataMan table, in milestone order (plant head, voucher, final posting). */
const confirms = (html: string) => (html.match(/>Confirm</g) ?? []).length;

describe('v0.8.2 F-06 — Return to Head Office', () => {
  it('head accountant gets Return to Head Office in with_head_accountant and accounting_approved', () => {
    current = user(['head_accountant']);
    for (const status of ['with_head_accountant', 'accounting_approved'] as const) {
      const html = caseHtml(withHead(status));
      expect(html, status).toContain('data-testid="return-to-ho"');
      expect(html).toContain('Return to Head Office');
      expect(html).toContain('मुख्य कार्यालयाकडे परत पाठवा');
    }
  });
  it('the Accountant never sees it, and nobody sees it while the package is with the Accountant or posted', () => {
    current = user(['accountant']);
    expect(caseHtml(withHead('with_head_accountant'))).not.toContain('data-testid="return-to-ho"');
    current = user(['head_accountant']);
    expect(caseHtml(pkg())).not.toContain('data-testid="return-to-ho"');
    expect(caseHtml(pkg({ status: 'bill_posted' }))).not.toContain('data-testid="return-to-ho"');
  });
  it('a returned package shows the returned state; after HO re-verifies, the Accountant can start accounting again', () => {
    current = user(['accountant']);
    expect(caseHtml(pkg({ status: 'returned_to_ho' }))).toContain('data-testid="returned-to-ho"');
    const reverified = caseHtml(pkg({ status: 'verified' })); // the record already exists
    expect(reverified).toContain('data-testid="restart-accounting"');
    expect(reverified).not.toContain('Start accounting before entering the reference');
  });
});

describe('v0.8.2 F-01 — DataMan milestones in accounting states', () => {
  it('head accountant sees Confirm for Final Posting on an accounting_approved package', () => {
    current = user(['head_accountant']);
    const html = erpHtml(pkg({ status: 'accounting_approved' }));
    expect(html).toContain('<span class="sr-only">Action</span>');
    expect(confirms(html)).toBe(1); // only final posting is theirs; plant head + voucher already confirmed
    expect(html).not.toContain('Tracking starts once the package reaches Head Office');
  });
  it('Final Posting stays available in with_accounting, with_head_accountant, returned_to_ho and verified', () => {
    current = user(['head_accountant']);
    for (const status of ['verified', 'with_accounting', 'with_head_accountant', 'returned_to_ho'] as const) expect(confirms(erpHtml(pkg({ status }))), status).toBe(1);
  });
  it('Head Office can still confirm a late voucher once Accounts has started', () => {
    current = user(['ho']);
    const pending = pkg({ status: 'with_accounting', erp: pkg().erp.map((m) => (m.type === 'purchase_voucher' ? { ...m, status: 'pending', dataManRef: null, confirmedBy: null, confirmedAt: null } : m)) });
    const html = erpHtml(pending);
    expect(confirms(html)).toBe(1); // voucher; final posting is the Head Accountant's
  });
  it('the Accountant (no ERP capability) gets no Confirm buttons, and drafts stay untracked', () => {
    current = user(['accountant']);
    expect(confirms(erpHtml(pkg({ status: 'accounting_approved' })))).toBe(0);
    current = user(['ho']);
    expect(erpHtml(pkg({ status: 'draft' }))).toContain('Tracking starts once the package reaches Head Office');
  });
});
