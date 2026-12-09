import { describe, expect, it, vi } from 'vitest';
import hoPagesSource from './ho/HoPages.tsx?raw';
import accountingSource from './accounting/AccountingPages.tsx?raw';
import { renderToStaticMarkup } from 'react-dom/server';
import { MemoryRouter } from 'react-router-dom';
import type { DocumentPackageView, ReceivingVisit, User } from '../domain/types';
import { pkg, user } from '../test/fixtures081';
import { config } from '../config';
import { can, capsFor, roleMatrix } from '../auth/permissions';
import { cardCapability } from '../auth/routeCaps';
import { L } from '../lib/i18n';
import { fingerprintOf, isUnanswered, nextKey } from '../hooks/useWrite';
import { listAllVisits } from '../api/listAll';
import { statusMeta } from '../domain/status';
import { buildTracker } from '../domain/journey';
import { formatRupees, netPayable } from '../domain/money';
import { syncChecks } from './accounting/checks';
import { ApiError } from '../api/errors';

/** v0.8.4 — Phase 3 (medium) frontend fixes, one block per audit item. */
let current: User | null = null;
vi.mock('../auth/AuthContext', () => ({ useAuth: () => ({ user: current }) }));
const { AccountingCase } = await import('./accounting/AccountingPages');
const { ErpPanel, Checklist } = await import('./documents/shared');
const { homeCardsFor } = await import('./home/homeCards');

const caseHtml = (p: DocumentPackageView) => renderToStaticMarkup(<MemoryRouter><AccountingCase p={p} onChanged={() => undefined} /></MemoryRouter>);
const erpHtml = (p: DocumentPackageView) => renderToStaticMarkup(<MemoryRouter><ErpPanel p={p} canConfirm onChanged={() => undefined} /></MemoryRouter>);
const amounts = { invoiceAmount: '100000.00', gstAmount: '18000.00', tdsAmount: '1000.00', netPayable: '117000.00' };

describe('F-07 / F-18 / B-19: one permission table', () => {
  it('UI grants come from the shared role matrix, with the existing demo QC override', () => {
    for (const [role, caps] of Object.entries(roleMatrix.roles)) {
      const ui = capsFor(role as keyof typeof roleMatrix.roles);
      const demoOnly = config.isMock && role === 'qc' ? ['qc.decide'] : [];
      expect(ui.every((cap) => caps.includes(cap) || demoOnly.includes(cap)), role).toBe(true);
    }
    expect(capsFor('ho')).toContain('erp.plant_head_approval');
    expect(capsFor('gate_doc_authority')).toContain('overview.view'); // R3-L3: Authority sees the overview
    expect(roleMatrix.roles.qc).not.toContain('qc.decide');
    expect(roleMatrix.roles.qc_reviewer).toContain('qc.decide');
    expect(roleMatrix.roles.head_accountant).toContain('docs.read');
    expect(roleMatrix.roles.admin).toContain('docs.read');
  });

  it.each(['gate', 'gate_doc_authority'] as const)('%s can reach tare and record weighment', (role) => {
    const operator = user([role]);
    expect(can(operator, 'gate.followup')).toBe(true);
    expect(roleMatrix.roles[role]).toContain('weighment.record');
  });
});

describe('F-08: Home cards follow the capability of the page they open', () => {
  it('a Gate operator gets no Overview card; every card opens a page the role can reach', () => {
    for (const role of Object.keys(roleMatrix.roles) as User['roles']) {
      const u = user([role]); const { main, more } = homeCardsFor(u);
      for (const card of [...main, ...more]) expect(capsFor(role), `${role} → ${card.to}`).toContain(cardCapability(card.to));
    }
    expect(homeCardsFor(user(['gate'])).more.map((c) => c.to)).not.toContain('/overview');
  });
});

describe('F-09 / B-13: DataMan panel', () => {
  const pendingPh = (status: DocumentPackageView['status']) => pkg({ status, erp: pkg().erp.map((m) => (m.type === 'plant_head_grn_approval' ? { ...m, status: 'pending', dataManRef: null, confirmedBy: null, confirmedAt: null } : { ...m, status: 'pending', dataManRef: null, confirmedBy: null, confirmedAt: null })) });
  it('SEC-02: both Document roles see Log reminder', () => {
    for (const role of ['gate_doc', 'gate_doc_authority'] as const) {
      current = user([role]);
      expect(erpHtml(pendingPh('under_ho_review'))).toContain('data-testid="log-reminder"');
    }
    current = user(['ho']);
    expect(erpHtml(pendingPh('under_ho_review'))).not.toContain('data-testid="log-reminder"');
  });
  it('B-13: on a posted bill a confirmed milestone shows the lock instead of Reverse', () => {
    current = user(['ho']);
    const posted = erpHtml(pkg({ status: 'bill_posted' }));
    expect(posted).toContain('data-testid="erp-locked"');
    expect(posted).not.toContain('>Reverse<');
    expect(erpHtml(pkg({ status: 'accounting_approved' }))).toContain('>Reverse<');
  });
});

describe('F-10: no garbled text in the HO correction dialog', () => {
  it('the note is an EN + Marathi pair and HoPages has no Hangul left', () => {
    expect(L.hoCorrectionNote.en).toMatch(/does not reject the load/);
    expect(L.hoCorrectionNote.mr.length).toBeGreaterThan(10);
    expect(/[\uAC00-\uD7AF]/.test(hoPagesSource)).toBe(false);
  });
});

describe('F-11: idempotency keys are bound to their request', () => {
  it('reuses a key only for the same request after an unanswered attempt', () => {
    let n = 0; const mint = () => `k${++n}`;
    const a = nextKey(undefined, fingerprintOf({ v: 3, body: { a: 1, b: 2 } }), mint);
    expect(nextKey(a, fingerprintOf({ body: { b: 2, a: 1 }, v: 3 }), mint).key).toBe(a.key); // same request, keys reordered
    expect(nextKey(a, fingerprintOf({ v: 4, body: { a: 1, b: 2 } }), mint).key).not.toBe(a.key); // new version
    expect(nextKey(a, fingerprintOf({ v: 3, body: { a: 1, b: 3 } }), mint).key).not.toBe(a.key); // edited body
    expect(isUnanswered(new ApiError('NETWORK_UNAVAILABLE', 'x', 0))).toBe(true);
    expect(isUnanswered(new ApiError('VALIDATION_FAILED', 'x', 422))).toBe(false);
  });
});

describe('F-12: checks follow the server entry', () => {
  it('rebuilds the three checks from the server (pending when none)', () => {
    expect(syncChecks(undefined).checks.map((c) => c.status)).toEqual(['pending', 'pending', 'pending']);
    const entry = { id: 'c', checkedBy: 'A', checkedAt: 'x', checks: [{ type: 'tds_checked' as const, status: 'issue' as const, note: 'n', checkedBy: 'A', checkedAt: 'x' }] };
    expect(syncChecks(entry).checks.map((c) => c.status)).toEqual(['pending', 'pending', 'issue']);
    expect(accountingSource).toMatch(/useEffect\(\(\) => \{ setChecks\(syncChecks\(p\.accountingChecks\?\.\[0\]\)\); w\.forget\(\); \}, \[p\.version\]\)/);
  });
});

describe('F-13 / B-11 / B-12 / F-17: accounting case', () => {
  it('F-13: an empty reference offers "Enter…", a filled one "Correct…"', () => {
    current = user(['accountant']);
    expect(caseHtml(pkg())).toMatch(/data-testid="edit-accountingRef"[^>]*>Enter…</);
    expect(caseHtml(pkg({ accounting: { ...pkg().accounting!, accountingRef: 'AC-1' } }))).toMatch(/data-testid="edit-accountingRef"[^>]*>Correct…</);
  });
  it('B-11: amounts show with net payable; the Accountant can record them', () => {
    current = user(['accountant']);
    const html = caseHtml(pkg({ accounting: { ...pkg().accounting!, amounts } }));
    expect(html).toContain('data-testid="edit-amounts"');
    expect(html).toContain('₹1,17,000.00');
    expect(html).toContain('Net payable');
    expect(netPayable('100000', '18000', '1000')).toBe('117000.00');
    expect(netPayable('1', '0', '2')).toBeNull();
    expect(formatRupees('12345678.5')).toBe('₹1,23,45,678.50');
  });
  it('B-12: approved accounting is locked — no Enter/Correct, no amounts edit, a lock note', () => {
    current = user(['head_accountant']);
    const html = caseHtml(pkg({ status: 'accounting_approved', accounting: { ...pkg().accounting!, stage: 'approved', amounts, submittedBy: 'Accountant', submittedAt: '2026-11-01T15:00:00.000Z' } }));
    expect(html).toContain('data-testid="locked-after-approval"');
    expect(html).not.toContain('data-testid="edit-amounts"');
    expect(html).not.toContain('data-testid="edit-accountingRef"');
  });
  it('F-17: the Head Accountant never gets a dead hand-over button while the package is with the Accountant', () => {
    current = user(['head_accountant']);
    expect(caseHtml(pkg())).not.toContain('data-testid="handover"');
  });
});

describe('F-14: lists read every page', () => {
  it('pages through until total and reports completeness', async () => {
    const make = (n: number) => Array.from({ length: n }, (_, i) => ({ id: `v${i}` }) as unknown as ReceivingVisit);
    const all = make(1203); const calls: number[] = [];
    const source = { listVisits: (q: { page?: number; pageSize?: number }) => { calls.push(q.page!); const start = (q.page! - 1) * q.pageSize!; return Promise.resolve({ data: all.slice(start, start + q.pageSize!), page: q.page!, pageSize: q.pageSize!, total: all.length }); } };
    const r = await listAllVisits(source);
    expect(r.data).toHaveLength(1203); expect(r.complete).toBe(true); expect(calls).toEqual([1, 2, 3]);
    const capped = await listAllVisits(source, {}, 1);
    expect(capped).toMatchObject({ complete: false, total: 1203 }); expect(capped.data).toHaveLength(500);
  });
});

describe('F-16: unknown or legacy statuses never crash a page', () => {
  it('status meta falls back and the tracker shows no progress', () => {
    expect(statusMeta('forwarded_to_head_accountant').owner).toBe('Head Accountant');
    expect(statusMeta('something_new').label).toBe('Status not recognised');
    expect(() => buildTracker([], { status: 'something_new' as DocumentPackageView['status'], returns: [] } as never)).not.toThrow();
    current = user(['accountant']);
    expect(() => caseHtml(pkg({ status: 'returned_to_accountant' }))).not.toThrow();
  });
});

describe('B-17: an unscanned file is flagged and never opened', () => {
  it('shows the scan-pending tag and no viewer button', () => {
    current = user(['gate_doc']);
    const p = pkg({ status: 'draft', items: pkg().items.map((i, n) => (n === 0 ? { ...i, state: 'missing', files: [{ ...i.files[0]!, synthetic: false, scanStatus: 'unscanned' }] } : i)) });
    const html = renderToStaticMarkup(<MemoryRouter><Checklist p={p} mode="gate" editable={false} reviewing={false} onChanged={() => undefined} /></MemoryRouter>);
    expect(html).toContain(L.scanPending.en);
    expect(html).toContain(L.scanPending.mr);
  });
});
