import { useQcRefresh } from '../qc/qcRefresh';
import { useEffect, useMemo, useState } from 'react';
import { useAutoRefresh } from '../dataman/DataManBits';
import { useSearchParams } from 'react-router-dom';
import { api } from '../../api';
import { Bi } from '../../components/ui/Bi';
import { L } from '../../lib/i18n';
import { listAllVisits, listRecentVisits, WORK_WINDOW_DAYS } from '../../api/listAll';
import { useAsync } from '../../hooks/useAsync';
import { canRecordExit, hasRecordedGrn, needsGrn } from '../../domain/status';
import { GRN_BEFORE_QC_LABEL } from '../../domain/grnBeforeQc';
import type { ReceivingVisit, VisitCounts, VisitListQuery } from '../../domain/types';
import { ListCard, ListToolbar, PageHeader, TextButton } from '../../components/ui/Layout';
import { TruckCard, TruckCardList } from '../../components/truck/TruckCard';
import { actorsFor } from '../../components/truck/truckStage';
import { useAuth } from '../../auth/AuthContext';
import { EmptyState, ErrorState, LoadingState } from '../../components/ui/States';
import { Tabs } from '../../components/ui/Tabs';
import { SearchBox } from '../../components/ui/SearchBox';
import { deriveNet, formatDecimal } from '../../domain/decimal';
import { StatusChip } from '../../components/ui/StatusChip';

type Tab = 'active' | 'needs_tare' | 'ready_exit' | 'grn_pending' | 'completed';

/** Shared with the Home counts so a badge always matches its list. */
// eslint-disable-next-line react-refresh/only-export-components
export const followUpTests: Record<Tab, (v: ReceivingVisit) => boolean> = {
  active: (v) => v.exitStatus === 'on_premises',
  needs_tare: (v) => v.eligibility?.needsTare ?? (v.exitStatus === 'on_premises' && !v.tareWeight),
  ready_exit: canRecordExit,
  grn_pending: needsGrn,
  completed: (v) => v.exitStatus === 'exited' && (v.qcStatus === 'rejected' || hasRecordedGrn(v)),
};

/** Grouping uses the three independent fields; nothing is merged into one status. */
const tabs: { key: Tab; label: string; test: (v: ReceivingVisit) => boolean; empty: string }[] = [
  { key: 'active', label: 'All active trucks', test: followUpTests.active, empty: 'No active trucks.' },
  { key: 'needs_tare', label: 'Weigh empty truck', test: followUpTests.needs_tare, empty: 'No trucks waiting to be weighed right now.' },
  { key: 'ready_exit', label: 'Ready to leave', test: followUpTests.ready_exit, empty: 'No trucks waiting to leave right now.' },
  { key: 'grn_pending', label: 'Official GRN pending', test: followUpTests.grn_pending, empty: 'No GRN pending.' },
  { key: 'completed', label: 'Done', test: followUpTests.completed, empty: 'Nothing completed yet.' },
];

/** What the server filters for each tab; the test above decides the last mile (e.g. "has a tare"). */
const serverQuery: Record<Tab, Omit<VisitListQuery, 'page' | 'pageSize' | 'sinceDays' | 'search'>> = {
  active: { exitStatus: 'on_premises' },
  needs_tare: { gateWork: 'needs_tare' },
  ready_exit: { gateWork: 'ready_exit' },
  grn_pending: { grnStatus: 'official_pending' },
  completed: { exitStatus: 'exited' },
};

/** Cards drawn at once; "Show more" adds another page. Thousands of cards at once froze the screen. */
const CARDS_AT_ONCE = 50;

function nextStep(v: ReceivingVisit): string {
  if (v.plateOverrideNeedsReview) return 'Review vehicle number';
  if (v.exitStatus === 'on_premises' && !v.tareWeight) return 'Weigh empty truck';
  if (v.qcStatus === 'submitted') return 'Waiting for QC decision';
  if (v.exitStatus === 'on_premises' && ['pending', 'in_progress', 'submitted', 'returned'].includes(v.qcStatus)) return 'Waiting for QC';
  if (needsGrn(v)) return v.handwrittenGrnRef ? 'Link official GRN' : 'Enter GRN No.';
  if (v.exitStatus === 'on_premises') return 'Let truck out';
  return 'View';
}

const tabJob: Record<Tab, string | null> = { active: null, needs_tare: 'tare', ready_exit: 'exit', grn_pending: 'grn', completed: null };

/** Gate follow-up — work list. Shows the trucks of the last few days; a search looks through every truck. */
export function FollowUpListPage() {
  const [params, setParams] = useSearchParams();
  const tab = (tabs.find((t) => t.key === params.get('tab'))?.key ?? 'active');
  // v0.8.1: search lives in the URL so "← Back" from a truck returns to the same list state.
  const q = params.get('q') ?? '';
  const setQ = (v: string) => setParams((p) => { if (v) p.set('q', v); else p.delete('q'); return p; }, { replace: true });
  const actors = actorsFor(useAuth().user);
  const search = q.trim();
  // The sync engine holds years of DataMan gate entries that never got a gate-out entry. As
  // "work" they added up to thousands of trucks, so the lists keep to the last few days,
  // newest arrival first.
  const { state, reload } = useAsync(
    () => (search || tab === 'grn_pending' ? listAllVisits(api, { ...serverQuery[tab], search: search || undefined }, search ? 2 : undefined) : listRecentVisits(api, serverQuery[tab])),
    [tab, search],
  );
  const badges = useAsync(async (): Promise<Partial<Record<Tab, number>> | null> => {
    // Counts belong to the unfiltered lists, the same numbers the Home cards show.
    if (search) return null;
    if (api.getVisitCounts) {
      const c: VisitCounts = await api.getVisitCounts(WORK_WINDOW_DAYS);
      return { needs_tare: c.needsTare, ready_exit: c.readyExit, grn_pending: c.grnPending, completed: c.done };
    }
    const r = await listRecentVisits(api);
    return Object.fromEntries(tabs.map((t) => [t.key, r.data.filter(t.test).length]));
  }, [search]);
  useQcRefresh(reload);
  useAutoRefresh(reload);
  useAutoRefresh(badges.reload);
  const [shown, setShown] = useState(CARDS_AT_ONCE);
  useEffect(() => { setShown(CARDS_AT_ONCE); }, [tab, search]);

  const rows = useMemo(() => {
    const s = search.toLowerCase();
    const t = tabs.find((x) => x.key === tab)!;
    return (state.data?.data ?? []).filter(t.test)
      .filter((v) => !s || [v.vehicleNumber, v.officialGateEntryRef, v.supplierDisplayName].some((f) => f.toLowerCase().includes(s)));
  }, [state.data, tab, search]);

  return (
    <>
      <PageHeader title="Tare / Exit / GRN" description="Record tare, let the truck out after final QC and mill checks, then record the GRN for accepted loads." />
      <ListCard>
        <ListToolbar>
          <Tabs label="Follow-up step" active={tab} onSelect={(k) => setParams((p) => { p.set('tab', k); return p; })}
            items={tabs.map((t) => ({ key: t.key, label: t.label, count: badges.state.status === 'success' ? badges.state.data?.[t.key] ?? null : null }))} />
          <div className="flex items-end gap-5 pb-1 lg:pb-0">
            <SearchBox id="fu-search" value={q} onChange={setQ} label="Find by vehicle, Gate Entry No. or supplier" />
            <TextButton onClick={reload} className="pb-2.5">{state.status === 'loading' ? 'Refreshing…' : 'Refresh'}</TextButton>
          </div>
        </ListToolbar>
        {!search && state.data && <p className="px-4 pb-3 text-[15px] text-muted">Trucks that arrived in the last {WORK_WINDOW_DAYS} days, newest first. For an older truck, search by vehicle, Gate Entry No. or supplier.</p>}
        {state.status === 'loading' && !state.data && <LoadingState />}
        {state.status === 'error' && <ErrorState error={state.error} onRetry={reload} />}
        {state.data && !state.data.complete && <p className="px-4 py-2 text-[15px] text-muted" data-testid="partial-list"><Bi l={L.showingOf} /> {state.data.data.length} / {state.data.total}</p>}
        {state.data && state.status !== 'error' && (rows.length === 0
          ? <EmptyState title={search ? 'No matching trucks.' : tabs.find((t) => t.key === tab)!.empty} />
          : (
            <TruckCardList>
              {rows.slice(0, shown).map((v) => {
                const net = deriveNet(v.grossWeight, v.tareWeight);
                const step = tab === 'ready_exit' ? 'Let truck out' : nextStep(v);
                const grnBeforeQc = v.grnQcException;
                return (
                  <li key={v.id}>
                    <TruckCard v={v} actors={actors} to={`/gate/follow-up/${v.id}${tabJob[tab] ? `?do=${tabJob[tab]}` : ''}`} action={step.startsWith('Waiting') ? undefined : step}
                      extra={(v.tareWeight || hasRecordedGrn(v) || grnBeforeQc || v.handwrittenGrnRef) && (
                        <p className="mt-1 flex flex-wrap gap-x-4 text-[15px] text-ink-soft">
                          {v.tareWeight && <span>Empty <span className="font-mono">{formatDecimal(v.tareWeight.value)} kg</span></span>}
                          {net && <span>Net <span className="font-mono font-semibold">{formatDecimal(net)} kg</span></span>}
                          {hasRecordedGrn(v) && <span>GRN <span className="font-mono">{v.officialGrnRef}</span></span>}
                          {grnBeforeQc && <span><StatusChip tone="waiting" size="sm">{GRN_BEFORE_QC_LABEL}</StatusChip></span>}
                          {v.handwrittenGrnRef && !v.officialGrnRef && <span>Official GRN pending</span>}
                        </p>
                      )} />
                  </li>
                );
              })}
            </TruckCardList>
          ))}
        {rows.length > shown && (
          <p className="px-4 py-4">
            <TextButton onClick={() => setShown((n) => n + CARDS_AT_ONCE)}>
              Show {Math.min(CARDS_AT_ONCE, rows.length - shown)} more ({rows.length - shown} not shown yet)
            </TextButton>
          </p>
        )}
      </ListCard>
    </>
  );
}
