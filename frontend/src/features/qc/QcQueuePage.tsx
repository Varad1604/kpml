import { useQcRefresh } from '../qc/qcRefresh';
import { useEffect } from 'react';
import { useSearchParams } from 'react-router-dom';
import { useWorkPaging } from '../../hooks/useWorkPaging';
import { api } from '../../api';
import { useAsync } from '../../hooks/useAsync';
import type { QcStatus } from '../../domain/types';
import { ListCard, ListToolbar, PageHeader, TextButton } from '../../components/ui/Layout';
import { TruckCard, TruckCardList } from '../../components/truck/TruckCard';
import { actorsFor } from '../../components/truck/truckStage';
import { useAuth } from '../../auth/AuthContext';
import { can } from '../../auth/permissions';
import { EmptyState, ErrorState, LoadingState } from '../../components/ui/States';
import { Tabs } from '../../components/ui/Tabs';
import { SearchBox } from '../../components/ui/SearchBox';
import { relativeAge } from '../../lib/format';

const tabs: { key: QcStatus; label: string; empty: string }[] = [
  { key: 'pending', label: 'Pending', empty: 'No trucks waiting for QC right now.' },
  { key: 'in_progress', label: 'Draft', empty: 'No drafts.' },
  { key: 'returned', label: 'Returned', empty: 'Nothing returned for correction.' },
  { key: 'submitted', label: 'Awaiting decision', empty: 'Nothing waiting for a QC decision.' },
];

const action: Record<string, string> = { pending: 'Take sample', in_progress: 'Continue', returned: 'Correct readings', submitted: 'Decide' };

/** QC pending queue. Oldest first so trucks are inspected in arrival order. */
export function QcQueuePage() {
  const [params, setParams] = useSearchParams();
  const tab = (tabs.find((t) => t.key === params.get('tab'))?.key ?? 'pending');
  // v0.8.1: search lives in the URL so "← Back" from a truck returns to the same list state.
  const { page, sort, controls } = useWorkPaging('oldest');
  const q = params.get('q') ?? '';
  const setQ = (v: string) => setParams((p) => { p.delete('page'); if (v) p.set('q', v); else p.delete('q'); return p; }, { replace: true });
  const { user } = useAuth();
  const actors = actorsFor(user);
  const { state, reload } = useAsync(() => api.qcPage({ page, sort, status: tab, search: q }), [page, sort, tab, q]);
  useQcRefresh(reload);
  // New trucks arrive from DataMan on their own; keep the queue current without a tap.
  useEffect(() => {
    const t = window.setInterval(() => { if (document.visibilityState === 'visible') reload(); }, 30000);
    return () => window.clearInterval(t);
  }, [reload]);

  const counts = state.data?.counts ?? {};
  const rows = state.data?.data ?? [];

  return (
    <>
      <PageHeader title="QC Queue" description={sort === 'oldest'
        ? can(user, 'qc.measure') ? 'Oldest truck at the top. Take samples in this order.' : 'Oldest truck at the top. Review decisions in this order.'
        : undefined} />
      <ListCard>
        <ListToolbar>
          <Tabs label="QC status" active={tab} onSelect={(k) => setParams((p) => { p.delete('page'); if (k === 'pending') p.delete('tab'); else p.set('tab', k); return p; })}
            items={tabs.map((t) => ({ key: t.key, label: t.label, count: state.data ? counts[t.key] ?? 0 : null }))} />
          <div className="flex items-end gap-5 pb-1 lg:pb-0">
            <SearchBox id="qc-search" value={q} onChange={setQ} label="Find by vehicle, Gate Entry No. or supplier" />
            <TextButton onClick={reload} className="pb-2.5">{state.status === 'loading' ? 'Refreshing…' : 'Refresh'}</TextButton>
          </div>
        </ListToolbar>
        {controls(state.data?.total)}
        {state.status === 'loading' && !state.data && <LoadingState />}
        {state.status === 'error' && <ErrorState error={state.error} onRetry={reload} />}
        {state.data && state.status !== 'error' && (rows.length === 0
          ? <EmptyState title={q ? 'No matching trucks.' : tabs.find((t) => t.key === tab)!.empty} />
          : (
            <TruckCardList>
              {rows.map(({ visit: v, latestRevision, lastReturnReason }) => (
                <li key={v.id}>
                  <TruckCard v={v} actors={actors} to={`/qc/inspect/${v.id}`}
                    action={v.qcStatus === 'pending' && !can(user, 'qc.measure') ? 'View inspection' : action[v.qcStatus] ?? 'Open'}
                    extra={<>
                      {latestRevision ? <p className="text-[15px] text-muted">Revision <span className="font-mono">{latestRevision}</span> · arrived {v.arrivedAt ? relativeAge(v.arrivedAt) : 'time not recorded'}</p> : <p className="text-[15px] text-muted">Arrived {v.arrivedAt ? relativeAge(v.arrivedAt) : 'time not recorded'}</p>}
                      {lastReturnReason && <p className="mt-1 text-[15px] font-medium text-problem">Sent back: {lastReturnReason}</p>}
                    </>} />
                </li>
              ))}
            </TruckCardList>
          ))}
      </ListCard>
    </>
  );
}
