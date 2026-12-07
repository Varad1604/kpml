import { DataManPackageSources } from '../documents/DataManPackageSources';
import { useMemo, useState } from 'react';
import { Link, useParams, useSearchParams } from 'react-router-dom';
import { api } from '../../api';
import { useAsync } from '../../hooks/useAsync';
import { useWrite } from '../../hooks/useWrite';
import { useAuth } from '../../auth/AuthContext';
import { can } from '../../auth/permissions';
import { DOC_CATEGORIES, ERP_ORDER, HO_ACTIONABLE, docCategoryMeta, erpMilestoneMeta, statusMeta } from '../../domain/status';
import { L } from '../../lib/i18n';
import { Bi } from '../../components/ui/Bi';
import type { DocCategory, DocumentPackageView, PackageStatus } from '../../domain/types';
import { formatDateTime, relativeAge } from '../../lib/format';
import { GateArrivals } from '../documents/GateArrivals';
import { Card, ListCard, ListToolbar, PageHeader, TableWrap, TextButton } from '../../components/ui/Layout';
import { StatusLine } from '../../components/ui/StatusTag';
import { Tabs } from '../../components/ui/Tabs';
import { RequiredMark } from '../../components/ui/Field';
import { Alert, EmptyState, ErrorState, LoadingState, Note } from '../../components/ui/States';
import { Button } from '../../components/ui/Button';
import { Tag } from '../../components/ui/StatusTag';
import { TextAreaField } from '../../components/ui/Field';
import { FormDialog } from '../../components/ui/Dialog';
import { WriteError } from '../../components/ui/WriteError';
import { Timeline } from '../../components/ui/Timeline';
import { TruckTracker } from '../../components/ui/TruckTracker';
import { plantHeadStatus } from '../../domain/erp';
import { buildTracker, journeyFromPackage } from '../../domain/journey';
import { Checklist, CorrectionList, ErpPanel, LinkedVisits, PackageFacts, PackageStatusTag } from '../documents/shared';
import { BottomBar } from '../../components/ui/BottomBar';

const tabs: { key: string; label: string; states: PackageStatus[] }[] = [
  { key: 'new', label: 'New & resubmitted', states: ['submitted_to_ho', 'resubmitted'] },
  { key: 'review', label: 'Under review', states: ['under_ho_review'] },
  // v0.8.2 (B-02/F-06): the Head Accountant sent it back — HO re-verifies or asks the Gate for a correction.
  { key: 'returned', label: 'Returned by Accounts', states: ['returned_to_ho'] },
  { key: 'fix', label: 'Waiting on Gate', states: ['correction_requested'] },
  { key: 'done', label: 'Verified', states: ['verified'] },
  // After verification the package moves to Accounts; HO keeps its DataMan-milestone duties.
  { key: 'accounts', label: 'With Accounts', states: ['with_accounting', 'with_head_accountant', 'accounting_approved', 'bill_posted'] },
];

/** Head Office inbox. */
export function HoInboxPage() {
  const [params, setParams] = useSearchParams();
  const tab = tabs.find((t) => t.key === params.get('tab')) ?? tabs[0]!;
  const { state, reload } = useAsync(() => api.listPackages('ho'), []);
  const counts = useMemo(() => Object.fromEntries(tabs.map((t) => [t.key, (state.data ?? []).filter((p) => t.states.includes(p.status)).length])), [state.data]);
  const rows = (state.data ?? []).filter((p) => tab.states.includes(p.status)).sort((a, b) => (a.submittedAt ?? '').localeCompare(b.submittedAt ?? ''));
  return (
    <>
      <PageHeader title="Head Office Inbox" description="Packages sent by the Gate. Oldest at the top." />
      <ListCard>
        <h2 className="kicker mb-1">Waiting at Head Office</h2>
        <ListToolbar>
          <Tabs label="Package status" active={tab.key} onSelect={(k) => setParams({ tab: k })}
            items={tabs.map((t) => ({ key: t.key, label: t.label, count: state.data ? counts[t.key] : null }))} />
          <TextButton onClick={reload} className="self-start pb-2.5 lg:self-auto">Refresh</TextButton>
        </ListToolbar>
        {state.status === 'loading' && !state.data && <LoadingState />}
        {state.status === 'error' && <ErrorState error={state.error} onRetry={reload} />}
        {state.data && state.status !== 'error' && (rows.length === 0 ? <EmptyState title="No packages here." /> : (
          <TableWrap>
            <table className="tbl min-w-[900px]">
              <thead><tr>
                <th scope="col">Package No.</th><th scope="col">Supplier</th><th scope="col">Invoice No.</th><th scope="col">GRN No.</th>
                <th scope="col">Status</th><th scope="col">Plant Head</th><th scope="col">Sent by</th><th scope="col">Sent</th><th scope="col"><span className="sr-only">Action</span></th>
              </tr></thead>
              <tbody>
                {rows.map((p) => (
                  <tr key={p.id}>
                    <td className="nowrap"><Link to={`/head-office/${p.id}`} className="lnk font-mono">{p.packageRef}</Link></td>
                    <td>{p.supplierDisplayName}</td>
                    <td className="nowrap font-mono text-[15px]">{p.invoiceRef ?? '—'}</td>
                    <td className="font-mono text-[15px]">{p.visits.map((v) => v.officialGrnRef ?? '—').join(', ')}</td>
                    <td><PackageStatusTag p={p} /></td>
                    <td><Tag tone={plantHeadStatus(p) === 'confirmed' ? 'success' : 'warning'}>{plantHeadStatus(p) === 'confirmed' ? 'Approved' : 'Pending'}</Tag></td>
                    <td className="text-ink-soft">{p.submittedBy ?? '—'}</td>
                    <td className="nowrap text-[15px] text-muted">{p.submittedAt ? relativeAge(p.submittedAt) : '—'}</td>
                    <td className="w-0 text-right"><Link to={`/head-office/${p.id}`} className="act">{tab.key === 'new' ? 'Review' : 'Open'}</Link></td>
                  </tr>
                ))}
              </tbody>
            </table>
          </TableWrap>
        ))}
      </ListCard>
      <div className="mt-14"><GateArrivals mode="ho" /></div>
    </>
  );
}

/** Document review and milestone tracking for one package. */
export function HoReviewPage() {
  const { id = '' } = useParams();
  const { user } = useAuth();
  const { state, reload, setData } = useAsync(() => api.getPackage(id), [id]);
  const [notice, setNotice] = useState<string | null>(null);
  const w = useWrite();
  const [dlg, setDlg] = useState<'correct' | 'verify' | null>(null);
  const [reason, setReason] = useState('');
  const [cats, setCats] = useState<DocCategory[]>([]);
  const [errs, setErrs] = useState<Record<string, string>>({});
  const crumbs = [{ label: 'Head Office Inbox', to: '/head-office' }, { label: 'Package' }];

  if (state.status === 'loading' && !state.data) return <><PageHeader back="/head-office" title="Package" crumbs={crumbs} /><LoadingState /></>;
  if (state.status === 'error' && !state.data) return <><PageHeader back="/head-office" title="Package" crumbs={crumbs} /><ErrorState error={state.error} onRetry={reload} /></>;
  const p: DocumentPackageView = state.data!;
  const canVerify = can(user, 'ho.review');
  const reviewing = canVerify && HO_ACTIONABLE.includes(p.status);
  const returned = p.status === 'returned_to_ho';
  const lastReturn = returned ? p.history.filter((e) => (e.code ?? '') === 'return_to_ho' || e.action === 'Returned to Head Office').at(-1) : undefined;
  const changed = (m: string, upd?: DocumentPackageView) => { setNotice(m); if (upd) setData(upd); else reload(); };
  const opts = (k: string) => ({ idempotencyKey: k, expectedVersion: p.version });
  const attached = p.items.filter((i) => i.state === 'attached');
  const unchecked = attached.filter((i) => i.hoCheck !== 'ok');

  async function startReview() {
    const r = await w.run('start', (k) => api.packageAction(p.id, { kind: 'start_review' }, opts(k)));
    if (r.ok) changed('Review started. Check each document, then verify or ask for a correction.', r.data);
  }
  function openCorrect() {
    setReason(''); setCats(p.items.filter((i) => i.hoCheck === 'issue').map((i) => i.category)); setErrs({}); w.setError(null); setDlg('correct');
  }
  async function confirm() {
    if (dlg === 'correct') {
      const ex: Record<string, string> = {};
      if (!reason.trim()) ex.reason = 'Describe what the Gate must correct.';
      if (!cats.length) ex.categories = 'Choose at least one document.';
      setErrs(ex); if (Object.keys(ex).length) return;
      const r = await w.run('correct', (k) => api.packageAction(p.id, { kind: 'request_correction', reason, categories: cats }, opts(k)));
      if (r.ok) { setDlg(null); changed('Correction requested. The Gate will see it under Document Packages.', r.data); }
      else if (r.error?.code === 'VALIDATION_FAILED') setErrs(r.error.fields);
    } else if (dlg === 'verify') {
      const r = await w.run('verify', (k) => api.packageAction(p.id, { kind: 'verify' }, opts(k)));
      if (r.ok) { setDlg(null); changed('Documents verified. Update the DataMan milestones below as they happen.', r.data); }
    }
  }

  const hoInboxAction = canVerify && (['submitted_to_ho', 'resubmitted'].includes(p.status) || HO_ACTIONABLE.includes(p.status)) ? (
    <>
      {['submitted_to_ho', 'resubmitted'].includes(p.status) && <Button onClick={startReview} loading={w.busy === 'start'}>Start review</Button>}
      {HO_ACTIONABLE.includes(p.status) && (
        <>
          <Button variant="ghost" data-testid="ho-request-correction" onClick={openCorrect}>Request correction from Gate</Button>
          <Button data-testid="ho-verify" disabled={unchecked.length > 0} onClick={() => { w.setError(null); setDlg('verify'); }}>{returned ? <Bi l={L.reverify} /> : 'Verify documents'}</Button>
        </>
      )}
    </>
  ) : undefined;

  return (
    <>
      <PageHeader back="/head-office" mono title={p.packageRef} crumbs={[{ label: 'Head Office Inbox', to: '/head-office' }, { label: p.packageRef }]}
        status={<StatusLine items={[<PackageStatusTag key="s" p={p} />, <span key="o" className="text-muted">Next with {statusMeta(p.status).owner}</span>]} />}
        description={<>{p.supplierDisplayName} · Invoice <span className="font-mono text-ink">{p.invoiceRef ?? 'not entered'}</span></>}
        /* v0.8.3 (F-02): the header link to a non-existent /head-office/:id/correct route is removed — the
           correction dialog opens from the bottom bar once the review has started (F-03). */ />
      {notice && <Alert tone="success" className="mb-8">{notice}</Alert>}
      {returned && (
        <Alert tone="warning" className="mb-8">
          <span data-testid="ho-returned-note"><Bi l={L.returnedToHoNote} /></span>
          {lastReturn?.detail && <span className="mt-1 block text-ink-soft">{lastReturn.detail}{lastReturn.actor ? ` — ${lastReturn.actor}` : ''}</span>}
        </Alert>
      )}
      <WriteError error={dlg ? null : w.error} onReload={reload} className="mb-8" />

      <div className="mx-auto min-w-0 max-w-[1216px] flex flex-col pb-24">
        <div className="flex min-w-0 flex-col gap-12">
          <Card title="Documents" subtitle={<><span className="font-mono">{attached.length - unchecked.length}</span> of <span className="font-mono">{attached.length}</span> checked · <span className="font-mono">{unchecked.length}</span> still to check</>}>
            <Checklist p={p} mode="ho" editable={false} reviewing={reviewing} onChanged={changed} />
          </Card>
          <div className="grid gap-12 xl:grid-cols-[minmax(0,1fr)_minmax(0,1.7fr)] xl:gap-14">
            <Card title="Package"><PackageFacts p={p} /></Card>
            <Card title="Linked trucks"><LinkedVisits p={p} linkToVisit={can(user, 'receiving.view')} /></Card>
          </div>
          <CorrectionList p={p} />
        <DataManPackageSources sources={p.dataManSources} />
          <ErpPanel p={p} canConfirm={can(user, 'erp.confirm') || can(user, 'erp.purchase_voucher') || can(user, 'erp.plant_head_approval') || can(user, 'erp.final_posting')} onChanged={changed} />
          <TruckTracker tracker={buildTracker(p.visits, journeyFromPackage(p))} history={<Timeline events={p.history.slice().reverse()} />} />
        </div>

        {/* Sticky bottom action bar (Part B). Left = N still to check; right = primary actions. */}
        <BottomBar left={<>
          {canVerify && HO_ACTIONABLE.includes(p.status) && (
            <span className="text-[16px] text-muted">{unchecked.length} still to check before you can verify.</span>
          )}
          {/* v0.8.3 (F-03): the backend allows a correction request only under review (or after a
              Head Accountant return), so before Start review the bar says so instead of offering it. */}
          {canVerify && ['submitted_to_ho', 'resubmitted'].includes(p.status) && (
            <span className="text-[16px] text-muted" data-testid="ho-start-review-first"><Bi l={L.startReviewFirst} /></span>
          )}
        </>} right={hoInboxAction} />
      </div>

      <FormDialog open={!!dlg} busy={!!w.busy} onCancel={() => setDlg(null)} onConfirm={confirm} wide={dlg === 'correct'}
        title={dlg === 'correct' ? 'Request a correction?' : 'Verify this package?'} confirmLabel={dlg === 'correct' ? 'Send to Gate' : 'Verify documents'}>
        <WriteError error={w.error?.code === 'VALIDATION_FAILED' ? null : w.error} onReload={() => { setDlg(null); reload(); }} />
        {dlg === 'verify' && <p>All {attached.length} attached documents are checked. DataMan milestones are confirmed separately.</p>}
        {dlg === 'correct' && (
          <>
            <fieldset>
              <legend className="mb-1.5 text-[15px] font-medium text-ink">Documents to correct<RequiredMark /></legend>
              <div className="grid gap-x-3 sm:grid-cols-2">
                {DOC_CATEGORIES.map((c) => (
                  <label key={c} className="flex min-h-10 cursor-pointer items-center gap-2.5 text-[16px] sm:min-h-8">
                    <input type="checkbox" className="size-4 accent-ink" checked={cats.includes(c)} onChange={(e) => setCats((x) => (e.target.checked ? [...x, c] : x.filter((y) => y !== c)))} />
                    {docCategoryMeta[c].label}
                  </label>
                ))}
              </div>
              {errs.categories && <p role="alert" className="mt-1 text-[15px] text-problem">{errs.categories}</p>}
            </fieldset>
            <TextAreaField label="What is wrong or missing" required rows={3} maxLength={1000} value={reason} onChange={(e) => setReason(e.target.value)} error={errs.reason} />
            <Note><Bi l={L.hoCorrectionNote} /></Note>{/* F-10 (v0.8.4): was mis-encoded Korean text */}
          </>
        )}
      </FormDialog>
    </>
  );
}

/** ERP milestone tracker — one row per package, three manual milestones. */
export function ErpMilestonesPage() {
  const { state, reload } = useAsync(() => api.listPackages('ho'), []);
  // v0.8.1: filter kept in the URL so it survives "← Back".
  const [params, setParams] = useSearchParams();
  const FILTERS = ['all', 'approval', 'voucher', 'posting', 'posted'] as const;
  type ErpFilter = (typeof FILTERS)[number];
  const filter: ErpFilter = (FILTERS as readonly string[]).includes(params.get('filter') ?? '') ? (params.get('filter') as ErpFilter) : 'all';
  const setFilter = (k: ErpFilter) => setParams((p) => { if (k === 'all') p.delete('filter'); else p.set('filter', k); return p; }, { replace: true });
  const st = (p: DocumentPackageView, i: number) => p.erp.find((m) => m.type === ERP_ORDER[i])!.status;
  const rows = (state.data ?? []).filter((p) => {
    if (filter === 'approval') return st(p, 0) === 'pending';
    if (filter === 'voucher') return st(p, 0) === 'confirmed' && st(p, 1) === 'pending';
    if (filter === 'posting') return st(p, 1) === 'confirmed' && st(p, 2) === 'pending';
    if (filter === 'posted') return st(p, 2) === 'confirmed';
    return true;
  });
  const filters = [
    { k: 'all', l: 'All' }, { k: 'approval', l: 'Plant Head pending' }, { k: 'voucher', l: 'Voucher pending' }, { k: 'posting', l: 'Posting pending' }, { k: 'posted', l: 'Posted' },
  ] as const;
  return (
    <>
      <PageHeader title="ERP Milestones" description="Entered by Head Office staff after checking DataMan. Not linked to the ERP." />
      <ListCard>
        <ListToolbar>
          <Tabs label="Milestone filter" active={filter} onSelect={setFilter} items={filters.map((f) => ({ key: f.k, label: f.l }))} />
          <TextButton onClick={reload} className="self-start pb-2.5 lg:self-auto">Refresh</TextButton>
        </ListToolbar>
        {state.status === 'loading' && !state.data && <LoadingState />}
        {state.status === 'error' && <ErrorState error={state.error} onRetry={reload} />}
        {state.data && state.status !== 'error' && (rows.length === 0 ? <EmptyState title="No packages match this filter." /> : (
          <TableWrap>
            <table className="tbl tbl-wrap min-w-[860px]">
              <thead><tr>
                <th scope="col">Package No.</th><th scope="col">Status</th><th scope="col">Supplier</th><th scope="col">GRN No.</th>
                {ERP_ORDER.map((t) => <th scope="col" key={t}>{erpMilestoneMeta[t].short}</th>)}
              </tr></thead>
              <tbody>
                {rows.map((p) => (
                  <tr key={p.id}>
                    <td className="nowrap align-top"><Link to={`/head-office/${p.id}`} className="lnk font-mono">{p.packageRef}</Link></td>
                    <td className="align-top"><PackageStatusTag p={p} /></td>
                    <td className="align-top">{p.supplierDisplayName}</td>
                    <td className="align-top font-mono text-[15px]">{p.visits.map((v) => v.officialGrnRef ?? '—').join(', ')}</td>
                    {p.erp.map((m) => (
                      <td key={m.type} className="align-top">
                        <Tag tone={m.status === 'confirmed' ? 'success' : 'warning'}>{m.status === 'confirmed' ? 'Confirmed' : 'Pending'}</Tag>
                        {m.status === 'confirmed' && <div className="mt-1 text-[16px] text-muted">{m.dataManRef && <span className="font-mono font-medium text-ink">{m.dataManRef}</span>}{m.dataManRef && <br />}{m.confirmedBy} · <span className="font-mono text-[15px]">{m.confirmedAt ? formatDateTime(m.confirmedAt) : ''}</span></div>}
                      </td>
                    ))}
                  </tr>
                ))}
              </tbody>
            </table>
          </TableWrap>
        ))}
      </ListCard>
    </>
  );
}
