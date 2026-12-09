import { beforeEach, describe, expect, it, vi } from 'vitest';
import { renderToStaticMarkup } from 'react-dom/server';
import type { User } from '../domain/types';
import { pkg, user, visit } from '../test/fixtures081';
import { ALL_ROLES, capabilityLabels, capsFor, roleLabel, roleLabels } from '../auth/permissions';
import { cardCapability } from '../auth/routeCaps';
import { buildTracker, journeyFromPackage, trackerTrucks } from '../domain/journey';
import { plantHeadStatus } from '../domain/erp';
import { REQUIRED_DOCUMENT_CATEGORIES } from '../domain/status';
import { toApiErrorFromResponse } from '../api/http/httpAdapter';
import { roleListPath } from '../components/ui/backTarget';
import { truckStage } from '../components/truck/truckStage';
import { mockAdapter as api, resetDemoData } from '../api/mock/mockAdapter';
import { MOCK_DEMO_PASSWORD } from '../auth/demoAccounts';
import { L } from '../lib/i18n';
import usersSource from './admin/UsersPage.tsx?raw';
import trackerSource from '../components/ui/TruckTracker.tsx?raw';
import accountingSource from './accounting/AccountingPages.tsx?raw';
import documentsSource from './documents/DocumentPages.tsx?raw';

/** v0.8.5 — Phase 4 (low) frontend fixes, one block per audit item. */
const current: User | null = null;
vi.mock('../auth/AuthContext', () => ({ useAuth: () => ({ user: current }) }));
const { TruckTracker } = await import('../components/ui/TruckTracker');
const { homeCardsFor } = await import('./home/homeCards');
const o = (k: string, v: number) => ({ idempotencyKey: k, expectedVersion: v });
const devanagari = /[\u0900-\u097F]/;
const garbled = /[a-zA-Z][\u0900-\u097F]|[\u0900-\u097F][a-zA-Z]|\u093C/;

describe('F-19: role and capability labels in English and Marathi', () => {
  it('every role has a distinct English label and a clean Marathi label', () => {
    const english = ALL_ROLES.map((r) => roleLabels[r].en);
    expect(new Set(english).size).toBe(ALL_ROLES.length);
    expect(roleLabels.qc_reviewer.en).toBe('QC Reviewer');
    for (const r of ALL_ROLES) { expect(roleLabels[r].mr).toMatch(devanagari); expect(roleLabels[r].mr).not.toMatch(garbled); expect(roleLabel[r]).toContain(' / '); }
  });
  it('every capability label is bilingual and none is garbled', () => {
    for (const [cap, label] of Object.entries(capabilityLabels)) {
      expect(label.en, cap).toMatch(/^[A-Z]/); expect(label.en).not.toMatch(devanagari);
      expect(label.mr, cap).toMatch(devanagari); expect(label.mr, cap).not.toMatch(garbled);
    }
  });
});

describe('F-20: "Running" keeps counting', () => {
  it('the tracker carries the start time and the component re-ticks every minute while not posted', () => {
    const v = visit({ createdAt: '2026-11-01T04:30:00.000Z', qcStatus: 'submitted' });
    const t = buildTracker([v], null, Date.parse('2026-11-01T05:30:00.000Z'));
    expect(t.startedAt).toBe(v.createdAt); expect(t.runningMs).toBe(3_600_000);
    expect(trackerSource).toMatch(/setInterval\(\(\) => setNow\(Date\.now\(\)\), everyMs\)/);
    expect(trackerSource).toContain('aria-live="polite"');
  });
});

describe('F-21 / F-23: QC returns keep time, count and a valid list', () => {
  const returned = visit({ createdAt: '2026-11-01T04:30:00.000Z', qcDecidedAt: '2026-11-01T05:20:00.000Z', physicalExitAt: '2026-11-01T06:00:00.000Z', grnRecordedAt: '2026-11-01T06:30:00.000Z', qcStatus: 'accepted', qcReturns: [
    { at: '2026-11-01T04:50:00.000Z', by: 'QC Op', outcome: 'returned', reason: 'Wet bales' },
    { at: '2026-11-01T05:10:00.000Z', by: 'QC Op', outcome: 'returned', reason: 'Still wet' },
  ] });
  it('two returns stay two, each with its time and author', () => {
    const qc = buildTracker([returned], null).stages[1]!;
    expect(qc.returns.map((r) => [r.reason, r.by, r.at])).toEqual([['Wet bales', 'QC Op', returned.qcReturns![0]!.at], ['Still wet', 'QC Op', returned.qcReturns![1]!.at]]);
  });
  it('the tag shows ×2 and the latest time; no <ul> inside a <span>', () => {
    const html = renderToStaticMarkup(<TruckTracker tracker={buildTracker([returned], null)} />);
    expect(html).toContain('Returned ×2 · ');
    expect(html).not.toMatch(/<span[^>]*>(?:(?!<\/span>).)*<ul/s);
  });
});

describe('F-22: truck page and package page count the same trucks', () => {
  it('a truck in a two-truck package uses both trucks, so both pages agree', () => {
    const a = visit({ id: 'v1' }); const b = visit({ id: 'v2', grnStatus: 'not_recorded', grnRecordedAt: null, grnRecordedBy: null, officialGrnRef: null });
    const p = pkg({ visitIds: ['v1', 'v2'], visits: [a, b] });
    const journey = { ...journeyFromPackage(p), trucks: [a, b] };
    const fromTruck = buildTracker(trackerTrucks({ ...a, journey }), journey);
    const fromPackage = buildTracker(p.visits, journeyFromPackage(p));
    expect(fromTruck.stages.map((s) => s.state)).toEqual(fromPackage.stages.map((s) => s.state));
    expect(trackerTrucks(a)).toEqual([a]); // older server: just this truck
  });
});

describe('F-24: Back fallbacks for every role', () => {
  it('gate and admin get their own list pages', () => {
    expect(roleListPath(user(['gate']))).toBe('/gate'); expect(roleListPath(user(['admin']))).toBe('/admin/users');
    for (const r of ALL_ROLES) expect(roleListPath(user([r]))).not.toBe('/home');
  });
});

describe('F-25: Plant Head status by milestone type, not array position', () => {
  it('reads the right milestone whatever the order', () => {
    const p = pkg(); const reversed = { ...p, erp: [...p.erp].reverse().map((m) => (m.type === 'plant_head_grn_approval' ? { ...m, status: 'pending' as const } : m)) };
    expect(plantHeadStatus(p)).toBe('confirmed'); expect(plantHeadStatus(reversed)).toBe('pending');
  });
});

describe('F-26: an unknown 409 is not a version conflict', () => {
  const res = (body: object) => new Response(JSON.stringify(body), { status: 409, headers: { 'content-type': 'application/json' } });
  it('unknown code → DOMAIN_RULE with the server message; VERSION_CONFLICT stays itself', async () => {
    const e = await toApiErrorFromResponse(res({ error: { code: 'SOMETHING_NEW', message: 'Server says no.' } }));
    expect(e.code).toBe('DOMAIN_RULE'); expect(e.message).toBe('Server says no.'); expect(e.meta.serverCode).toBe('SOMETHING_NEW');
    expect((await toApiErrorFromResponse(res({ error: { code: 'VERSION_CONFLICT', message: 'x' } }))).code).toBe('VERSION_CONFLICT');
    expect((await toApiErrorFromResponse(res({ error: { code: 'SELF_ROLE_CHANGE', message: 'x' } }))).meta.serverCode).toBe('SELF_ROLE_CHANGE');
  });
});

describe('F-27: one error copy while a dialog is open', () => {
  it('the page-level WriteError is hidden whenever a dialog is open', () => {
    expect(accountingSource).toMatch(/error=\{dlg \|\| correcting \|\| amountDlg \|\| issueFor \? null : w\.error\}/);
  });
});

describe('F-28: "Check and send" has its own list', () => {
  it('the card opens the ready tab and the tab holds only ready packages', () => {
    const cards = homeCardsFor(user(['gate_doc'])).main;
    const prep = cards.find((c) => c.id === 'dprep')!; const send = cards.find((c) => c.id === 'dsend')!;
    expect(send.to).toBe('/documents?tab=ready'); expect(prep.to).not.toBe(send.to);
    expect(documentsSource).toMatch(/key: 'ready', label: biText\(L\.tabReady\), states: \['ready_for_gate_check'\]/);
    expect(L.tabReady.mr).toMatch(devanagari);
  });
});

describe('F-30: helpers live outside component files', () => {
  it('truck stage rules are importable on their own', () => {
    expect(truckStage(visit()).stage).toBe('done');
  });
});

describe('F-31: RBAC — every Home card and route needs a capability the role holds', () => {
  it('no role sees a card it cannot open', () => {
    for (const r of ALL_ROLES) {
      const u = user([r]);
      for (const card of [...homeCardsFor(u).main, ...homeCardsFor(u).more]) expect(capsFor(r), `${r} → ${card.to}`).toContain(cardCapability(card.to));
    }
  });
});

describe('F-31: workflow and RBAC in the mock adapter (same rules as the server)', () => {
  beforeEach(() => { resetDemoData(); });
  it('roles without the capability are refused', async () => {
    await api.login('demo-accountant', MOCK_DEMO_PASSWORD);
    const verified = (await api.listPackages('accounting')).find((p) => p.status === 'verified')!;
    await expect(api.accountingAction(verified.id, { kind: 'approve_accounting' }, o('a1', verified.version))).rejects.toBeTruthy();
    await api.login('demo-gate', MOCK_DEMO_PASSWORD);
    await expect(api.listPackages('gate')).rejects.toMatchObject({ code: 'FORBIDDEN' });
    await api.login('demo-docs', MOCK_DEMO_PASSWORD);
    const draft = (await api.listPackages('gate')).find((p) => p.status === 'draft')!;
    await api.login('demo-ho', MOCK_DEMO_PASSWORD);
    await expect(api.sendReminder(draft.id, 'x', o('r1', draft.version))).rejects.toMatchObject({ code: 'FORBIDDEN' });
  });
  it('illegal transitions are refused in order', async () => {
    await api.login('demo-docs', MOCK_DEMO_PASSWORD);
    const draft = (await api.listPackages('gate')).find((p) => p.status === 'draft')!;
    await expect(api.packageAction(draft.id, { kind: 'submit_to_ho', confirmComplete: true }, o('s1', draft.version))).rejects.toBeTruthy();
    await api.login('demo-accountant', MOCK_DEMO_PASSWORD);
    const verified = (await api.listPackages('accounting')).find((p) => p.status === 'verified')!;
    await expect(api.accountingAction(verified.id, { kind: 'submit_to_head_accountant', confirmComplete: true }, o('s2', verified.version))).rejects.toBeTruthy();
    await api.login('demo-headacc', MOCK_DEMO_PASSWORD);
    await expect(api.accountingAction(verified.id, { kind: 'post_bill', billRef: 'DEMO-B-1' }, o('s3', verified.version))).rejects.toBeTruthy();
  });
  it('B-27: editing a ready package sends it back to draft', async () => {
    await api.login('demo-docs', MOCK_DEMO_PASSWORD);
    const all = await api.listPackages('gate');
    let p = all.find((x) => x.status === 'draft')!;
    for (const item of p.items.filter((i) => i.state === 'missing')) {
      const category = item.category;
      if (REQUIRED_DOCUMENT_CATEGORIES.includes(category)) {
        const file = new File(['%PDF-1.7'], category + '.pdf', { type: 'application/pdf' });
        p = await api.attachFile(p.id, { category, file }, o('attach-' + category, p.version));
      } else {
        p = await api.setNotApplicable(p.id, category, 'DEMO n/a', o('na-' + category, p.version));
      }
    }
    p = await api.packageAction(p.id, { kind: 'mark_ready' }, o('mr', p.version));
    expect(p.status).toBe('ready_for_gate_check');
    p = await api.updatePackage(p.id, { invoiceRef: 'DEMO-INV-B27' }, o('u1', p.version));
    expect(p.status).toBe('draft');
  });
});

describe('F-32 / B-38: user management (signed off)', () => {
  beforeEach(() => { resetDemoData(); });
  it('an admin cannot remove their own admin role; the checkbox is locked on screen', async () => {
    const me = await api.login('demo-admin', MOCK_DEMO_PASSWORD);
    await expect(api.updateUser(me.id, { roles: ['ho'] }, { idempotencyKey: 'f32' })).rejects.toMatchObject({ code: 'FORBIDDEN', meta: { serverCode: 'SELF_ROLE_CHANGE' } });
    expect(usersSource).toContain("disabled={ownAdmin && r === 'admin'}");
    expect(L.ownAdminRole.mr).toMatch(devanagari);
  });
  it('the ten-active-user cap applies to create', async () => {
    await api.login('demo-admin', MOCK_DEMO_PASSWORD);
    const active = (await api.listUsers()).filter((u) => u.active).length;
    for (let i = active; i < 10; i++) await api.createUser({ username: `demo-cap-${i}`, displayName: 'Cap', roles: ['qc'] }, { idempotencyKey: 'cap' + i });
    await expect(api.createUser({ username: 'demo-cap-over', displayName: 'Over', roles: ['qc'] }, { idempotencyKey: 'over' })).rejects.toMatchObject({ meta: { serverCode: 'ACTIVE_USER_LIMIT' } });
  });
  it('a duplicate username is a 409 on the username field, shown in English and Marathi', async () => {
    await api.login('demo-admin', MOCK_DEMO_PASSWORD);
    await expect(api.createUser({ username: 'demo-admin', displayName: 'Dup', roles: ['qc'] }, { idempotencyKey: 'dup' }))
      .rejects.toMatchObject({ httpStatus: 409, fields: { username: 'This username is already in use.' }, meta: { serverCode: 'DUPLICATE_USERNAME' } });
    expect(usersSource).toContain("serverCode === 'DUPLICATE_USERNAME'");
    expect(L.usernameTaken.mr).toMatch(devanagari);
  });
});
