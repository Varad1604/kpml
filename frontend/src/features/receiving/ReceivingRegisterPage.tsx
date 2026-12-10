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

const sorts: VisitSort[] = ['newest', 'oldest', 'gateEntry', 'vehicle', 'supplier', 'supplierDesc'];
const readPage = (value: string | null) => {
  const page = Number(value);
  return value && /^[0-9]+$/.test(value) && Number.isSafeInteger(page) && page > 0 && page <= 100_000 ? page : 1;
};
const readDays = (value: string | null): number | undefined => {
  if (value === null) return 7;
  const days = Number(value);
  return [1, 7, 30, 90].includes(days) ? days : undefined;
};

/** Receiving Register — search by Gate Entry No., vehicle or supplier. */
export function ReceivingRegisterPage() {
  const { user } = useAuth();
  const [params, setParams] = useSearchParams();
  const view: GateViewKey = isGateViewKey(params.get('view')) ? (params.get('view') as GateViewKey) : 'all';
  const search = params.get('q') ?? '';
  const pageParam = params.get('page');
  const page = readPage(pageParam);
  const sinceDays = readDays(params.get('days'));
  const sortParam = params.get('sort');
  const sort = sorts.includes(sortParam as VisitSort) ? sortParam as VisitSort : 'newest';
  const [draft, setDraft] = useState(search);
  useEffect(() => setDraft(search), [search]);

  // Debounced search so typing a vehicle number filters without extra clicks.
  useEffect(() => {
    const t = setTimeout(() => {
      if (draft !== search) setParams((p) => {
        if (draft) p.set('q', draft); else p.delete('q');
        p.delete('page');
        return p;
      });
    }, 300);
    return () => clearTimeout(t);
  }, [draft, search, setParams]);

  // U2: 50 trucks a page, with a date window, instead of rendering every truck at once.
  const PAGE_SIZE = 50;
  const { state, reload } = useAsync(
    () => api.listVisits({ ...gateViews[view].query, search, page, pageSize: PAGE_SIZE, ...(sinceDays ? { sinceDays } : {}), sort }),
    [view, search, page, sinceDays, sort],
  );
  useQcRefresh(reload);
  const pages = state.data ? Math.max(1, Math.ceil(state.data.total / PAGE_SIZE)) : 1;
  useEffect(() => {
    const rawPageInvalid = pageParam !== null
      && (!/^[0-9]+$/.test(pageParam) || Number(pageParam) < 1 || Number(pageParam) > 100_000);
    const boundedPage = state.data ? Math.min(page, pages) : page;
    if (rawPageInvalid || boundedPage !== page) {
      setParams((p) => {
        if (boundedPage === 1) p.delete('page'); else p.set('page', String(boundedPage));
        return p;
      }, { replace: true });
    }
  }, [pageParam, page, pages, state.data, setParams]);
  useEffect(() => {
    if (params.get('days') !== null && sinceDays === undefined) {
      setParams((p) => { p.delete('days'); return p; }, { replace: true });
    }
    if (sortParam !== null && sortParam !== sort) {
      setParams((p) => { p.set('sort', sort); return p; }, { replace: true });
    }
  }, [params, sinceDays, setParams, sort, sortParam]);
  // Count per filter, read with the same queries (one row each, only the total is used).
  const keys = Object.keys(gateViews) as GateViewKey[];
  const counts = useAsync(async () => {
    const res = await Promise.all(keys.map((k) => api.listVisits({ ...gateViews[k].query, search, pageSize: 1, ...(sinceDays ? { sinceDays } : {}) })));
    return Object.fromEntries(keys.map((k, i) => [k, res[i]?.total ?? 0])) as Record<GateViewKey, number>;
  }, [search, sinceDays, state.data?.total]);

  const updateFilter = (key: string, value: string | undefined) => setParams((p) => {
    if (value) p.set(key, value); else p.delete(key);
    if (key !== 'page') p.delete('page');
    return p;
  });
  const setView = (k: GateViewKey) => updateFilter('view', k === 'all' ? undefined : k);
  const setPage = (n: number) => updateFilter('page', n <= 1 ? undefined : String(n));

  return (
    <>
      <PageHeader
        title="Receiving Register"
        actions={<>
          {can(user, 'grn.exception.resolve') && <ButtonLink to="/receiving/grn-qc-exceptions" variant="secondary">GRN before QC exceptions</ButtonLink>}
          {can(user, 'receiving.create') && <ButtonLink to="/receiving/new">New receiving</ButtonLink>}
        </>}
      />

      <ListCard>
        <ListToolbar>
          <Tabs label="Filter by status" active={view} onSelect={setView}
            items={keys.map((k) => ({
              key: k,
              label: gateViews[k].label,
              count: counts.state.status === 'success' ? counts.state.data[k] : counts.state.status === 'loading' ? null : undefined,
            }))} />
          <div className="flex flex-wrap items-end gap-x-5 gap-y-2 pb-1 lg:pb-0">
            <SearchBox id="register-search" value={draft} onChange={setDraft} label="Search by Gate Entry No., vehicle or supplier" />
            <label className="flex flex-col gap-1 pb-1 text-[15px] text-muted">
              Arrived in
              <select className="min-h-10 rounded-lg border border-rule bg-surface px-2 text-ink" value={sinceDays ?? 0}
                onChange={(e) => updateFilter('days', Number(e.target.value) ? e.target.value : undefined)}>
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
                onChange={(e) => updateFilter('sort', e.target.value)}>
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
                <span><span className="font-mono">{state.data.total}</span> {state.data.total === 1 ? 'truck' : 'trucks'}{state.status === 'loading' ? ', updating…' : ''}</span>
                <TextButton onClick={reload}>Refresh</TextButton>
              </span>
            )}
          </div>
        </ListToolbar>

        {counts.state.status === 'error' && <div className="px-4 pb-3"><ErrorState error={counts.state.error} onRetry={counts.reload} /></div>}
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
