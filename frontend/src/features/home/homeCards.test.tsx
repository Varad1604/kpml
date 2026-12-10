import { describe, expect, it, vi } from 'vitest';
import { renderToStaticMarkup } from 'react-dom/server';
import { MemoryRouter } from 'react-router-dom';
import type { DataManPackageRecord, DocumentPackageView, TimelineEvent, User } from '../../domain/types';
import { pkg, user } from '../../test/fixtures081';
import { capsFor, roleMatrix } from '../../auth/permissions';
import { cardCapability } from '../../auth/routeCaps';

/** The live app differs from the demo: there the QC operator has no qc.decide. */
vi.mock('../../config', async (importOriginal) => {
  const actual = await importOriginal<{ config: object }>();
  return { ...actual, config: { ...actual.config, isMock: false, isDemo: false } };
});

let current: User | null = null;
vi.mock('../../auth/AuthContext', () => ({ useAuth: () => ({ user: current }) }));

const { homeCardsFor } = await import('./homeCards');
const { ErpPanel } = await import('../documents/shared');
const { Timeline } = await import('../../components/ui/Timeline');
const { FollowUpListPage } = await import('../followup/FollowUpListPage');

describe('Home cards of the live app', () => {
  it('Gate Operator + Document Authority gets the Gate jobs first, then the document jobs', () => {
    const to = homeCardsFor(user(['gate_doc_authority'])).main.map((card) => card.to);
    expect(to).toEqual([
      '/receiving/new', '/gate/follow-up?tab=needs_tare', '/gate/follow-up?tab=ready_exit', '/gate/follow-up?tab=grn_pending',
      '/documents', '/documents?tab=ready', '/documents?tab=fix',
    ]);
  });

  it('the Document Operator keeps the document jobs only', () => {
    expect(homeCardsFor(user(['gate_doc'])).main.map((card) => card.to)).toEqual(['/documents', '/documents?tab=ready', '/documents?tab=fix']);
  });

  it('explains that tare may precede QC but exit waits for a final QC decision', () => {
    current = user(['gate']);
    const tare = homeCardsFor(current).main.find((card) => card.id === 'tare');
    expect(tare?.desc).toContain('while QC is pending');
    expect(tare?.desc).toContain('Exit and GRN require QC acceptance');

    const html = renderToStaticMarkup(<MemoryRouter><FollowUpListPage /></MemoryRouter>);
    expect(html).toContain('let the truck out after final QC and mill checks');
    expect(html).toContain('then record the GRN for accepted loads');
  });

  it('the QC decisions card needs qc.decide: not for the QC operator, yes for the reviewer', () => {
    expect(capsFor('qc')).not.toContain('qc.decide');
    expect(homeCardsFor(user(['qc'])).main.map((card) => card.id)).toEqual(['qcq']);
    expect(homeCardsFor(user(['qc_reviewer'])).main.map((card) => card.id)).toEqual(['qcd']);
  });

  it('every card opens a page its role can reach', () => {
    for (const [role, caps] of Object.entries(roleMatrix.roles)) {
      const u = user([role as User['roles'][number]]);
      for (const card of [...homeCardsFor(u).main, ...homeCardsFor(u).more]) expect(caps, `${role} → ${card.to}`).toContain(cardCapability(card.to));
    }
  });
});

describe('DataMan milestones: what DataMan holds is shown under a step not confirmed here', () => {
  const grn = { docId: 'DHOPCHLG 2026 4526', voucher: '30110006', approved: true, approvalStatus: '1/1 VINOD S', approvedBy: 'VINOD S', approvedDate: '2026-12-01 15:16' } as DataManPackageRecord;
  const bill = { docId: 'DHOPBGRL 2026 3119', invoice: '457/2026-27', voucher: '30110007', approved: true, approvalStatus: '1/1 KAVITA', approvedBy: 'KAVITA', approvedDate: '2026-12-03 15:08', postedInLedger: true, postedDate: '2026-11-30' } as DataManPackageRecord;
  const open = (sources: DocumentPackageView['dataManSources'], over: Partial<DocumentPackageView> = {}) => {
    current = user(['ho']);
    const p = pkg({
      status: 'submitted_to_ho',
      ...over,
      erp: pkg().erp.map((m) => ({ ...m, status: 'pending', dataManRef: null, confirmedBy: null, confirmedAt: null })),
      dataManSources: sources,
    });
    return renderToStaticMarkup(<MemoryRouter><ErpPanel p={p} canConfirm onChanged={() => undefined} /></MemoryRouter>);
  };

  it('names DataMan approver and date under a step that is still pending here', () => {
    const html = open([{ gateDocId: 'DHOGate 2026 6737', bills: [bill], challans: [grn] }]);
    expect(html).toContain('DataMan: approved by VINOD S on 2026-12-01 15:16');
    expect(html).toContain('DataMan: bill 457/2026-27, voucher 30110007, approved by KAVITA on 2026-12-03 15:08');
    expect(html).toContain('DataMan: posted on 2026-11-30');
    expect(html).toContain('Pending');
  });

  it('says so when DataMan does not show the approval, and nothing when there is no record', () => {
    const notApproved = open([{ gateDocId: 'DHOGate 2026 6737', bills: [], challans: [{ ...grn, approved: false, approvalStatus: '0/1', approvedBy: null, approvedDate: null }] }]);
    expect(notApproved).toContain('DataMan: not approved yet');
    expect(notApproved).not.toContain('DataMan: approved by');
    // No GRN number and no DataMan record: nothing to say.
    expect(open([{ gateDocId: 'DHOGate 2026 6737', bills: [], challans: [] }], { visits: [] })).not.toContain('DataMan:');
  });
});

describe('History in words', () => {
  const event = (id: string, action: string, detail?: string): TimelineEvent => ({ id, at: '2026-12-05T08:31:00.000Z', actor: 'Document Authority', action, detail, source: 'app' });

  it('reads stored action codes and key=value details as people do', () => {
    const html = renderToStaticMarkup(<Timeline events={[
      event('e1', 'back_to_draft', 'Wrong file attached.'),
      event('e2', 'item_not_applicable', 'category=qc_slip'),
      event('e3', 'qc_reviewed', 'outcome=accepted_with_deduction'),
      { ...event('e4', 'erp_milestone', 'type=purchase_voucher action=confirm'), source: 'manual_staff_confirmation' },
    ]} />);
    for (const text of ['Sent back to the Gate', 'Wrong file attached.', 'Document marked not applicable', 'QC / moisture / rejection slip', 'QC decision recorded', 'Accepted with deduction', 'DataMan milestone', ' · confirmed']) {
      expect(html, text).toContain(text);
    }
    for (const code of ['back_to_draft', 'item_not_applicable', 'category=', 'outcome=', 'type=purchase_voucher']) expect(html, code).not.toContain(code);
  });

  it('humanises an unknown action in the visible history', () => {
    const html = renderToStaticMarkup(<Timeline events={[event('e1', 'something_new', 'Free text reason')]} />);
    const text = html.replace(/<[^>]*>/g, '');
    expect(text).toContain('Something new');
    expect(text).not.toContain('something_new');
  });
});
