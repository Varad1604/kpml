import { useQcRefresh } from '../qc/qcRefresh';
import { useEffect, useState } from 'react';
import { useSearchParams } from 'react-router-dom';
import { api } from '../../api';
import { useAsync } from '../../hooks/useAsync';
import { useAuth } from '../../auth/AuthContext';
import { can } from '../../auth/permissions';
import { ListCard, ListToolbar, PageHeader, TextButton, ViewLink } from '../../components/ui/Layout';
import { ButtonLink } from '../../components/ui/Button';
import { EmptyState, ErrorState, LoadingState } from '../../components/ui/States';
import { Tabs } from '../../components/ui/Tabs';
import { SearchBox } from '../../components/ui/SearchBox';
import { VisitList } from './VisitList';
import { gateViews, isGateViewKey, type GateViewKey } from './views';
import type { VisitSort } from '../../domain/types';

/** Receiving Register — search by Gate Entry No., vehicle or supplier. */
export function ReceivingRegisterPage() {
  const { user } = useAuth();
  const [params, setParams] = useSearchParams();
  const view: GateViewKey = isGateViewKey(params.get('view')) ? (params.get('view') as GateViewKey) : 'all';
  const search = params.get('q') ?? '';
  const [draft, setDraft] = useState(search);
  useEffect(() => setDraft(search), [search]);

  // Debounced search so typing a vehicle number filters without extra clicks.
  useEffect(() => {
    const t = setTimeout(() => {
      if (draft !== search) setParams((p) => { if (draft) p.set('q', draft); else p.delete('q'); return p; }, { replace: true });
    }, 300);
    return () => clearTimeout(t);
  }, [draft, search, setParams]);

  // U2: 50 trucks a page, with a date window, instead of rendering every truck at once.
  const PAGE_SIZE = 50;
  const [page, setPage] = useState(1);
  const [sinceDays, setSinceDays] = useState<number | undefined>(30);
  // Round 6.2 (U2): sort the register; 'newest' is the old default order.
  const [sort, setSort] = useState<VisitSort>('newest');
  useEffect(() => { setPage(1); }, [view, search, sinceDays, sort]);
  const { state, reload } = useAsync(
    () => api.listVisits({ ...gateViews[view].query, search, page, pageSize: PAGE_SIZE, ...(sinceDays ? { sinceDays } : {}), ...(sort !== 'newest' ? { sort } : {}) }),
    [view, search, page, sinceDays, sort],
  );
  useQcRefresh(reload);
  const pages = state.data ? Math.max(1, Math.ceil(state.data.total / PAGE_SIZE)) : 1;
  // Count per filter, read with the same queries (one row each, only the total is used).
  const keys = Object.keys(gateViews) as GateViewKey[];
  const counts = useAsync(async () => {
    const res = await Promise.all(keys.map((k) => api.listVisits({ ...gateViews[k].query, search, pageSize: 1, ...(sinceDays ? { sinceDays } : {}) })));
    return Object.fromEntries(keys.map((k, i) => [k, res[i]?.total ?? 0])) as Record<GateViewKey, number>;
  }, [search, sinceDays, state.data]);

  const setView = (k: GateViewKey) => setParams((p) => { if (k === 'all') p.delete('view'); else p.set('view', k); return p; });

  return (
    <>
      <PageHeader
        title="Receiving Register"
        actions={can(user, 'receiving.create') && <ButtonLink to="/receiving/new">New receiving</ButtonLink>}
      />

      <ListCard>
        <ListToolbar>
          <Tabs label="Filter by status" active={view} onSelect={setView}
            items={keys.map((k) => ({ key: k, label: gateViews[k].label, count: counts.state.data ? counts.state.data[k] : null }))} />
          <div className="flex flex-wrap items-end gap-x-5 gap-y-2 pb-1 lg:pb-0">
            <SearchBox id="register-search" value={draft} onChange={setDraft} label="Search by Gate Entry No., vehicle or supplier" />
            <label className="flex flex-col gap-1 pb-1 text-[15px] text-muted">
              Arrived in
              <select className="min-h-10 rounded-lg border border-rule bg-surface px-2 text-ink" value={sinceDays ?? 0}
                onChange={(e) => setSinceDays(Number(e.target.value) || undefined)}>
                <option value={1}>Today</option>
                <option value={7}>Last 7 days</option>
                <option value={30}>Last 30 days</option>
                <option value={90}>Last 90 days</option>
                <option value={0}>All time</option>
              </select>
            </label>
            <label className="flex flex-col gap-1 pb-1 text-[15px] text-muted">
              Sort by
              <select className="min-h-10 rounded-lg border border-rule bg-surface px-2 text-ink" value={sort}
                onChange={(e) => setSort(e.target.value as VisitSort)}>
                <option value="newest">Newest first</option>
                <option value="oldest">Oldest first</option>
                <option value="gateEntry">Gate Entry No.</option>
                <option value="vehicle">Vehicle No.</option>
                <option value="supplier">Supplier A–Z</option>
                <option value="supplierDesc">Supplier Z–A</option>
              </select>
            </label>
            {state.data && state.status !== 'error' && (
              <span className="flex items-baseline gap-4 whitespace-nowrap pb-2.5 text-[15px] text-muted" aria-live="polite">
                <span><span className="font-mono">{state.data.total}</span> trucks{state.status === 'loading' ? ', updating…' : ''}</span>
                <TextButton onClick={reload}>Refresh</TextButton>
              </span>
            )}
          </div>
        </ListToolbar>

        {state.status === 'loading' && !state.data && <LoadingState />}
        {state.status === 'error' && <ErrorState error={state.error} onRetry={reload} />}
        {state.data && state.status !== 'error' && (
          state.data.data.length === 0 ? (
            <EmptyState
              title={search ? 'No records match this search.' : view === 'all' ? 'No trucks recorded yet.' : 'No trucks in this list.'}
              action={search ? <TextButton onClick={() => setDraft('')}>Clear search</TextButton>
                : view === 'all' && can(user, 'receiving.create') ? <ViewLink to="/receiving/new">New receiving</ViewLink> : undefined}
            />
          ) : <>
            <VisitList visits={state.data.data} />
            {pages > 1 && (
              <nav aria-label="Pages" className="mt-4 flex items-center justify-center gap-4 text-[15px]">
                {page > 1 && <TextButton onClick={() => setPage(page - 1)}>← Newer</TextButton>}
                <span className="text-muted">Page <span className="font-mono">{page}</span> of <span className="font-mono">{pages}</span></span>
                {page < pages && <TextButton onClick={() => setPage(page + 1)}>Older →</TextButton>}
              </nav>
            )}
          </>
        )}
      </ListCard>
    </>
  );
}
