import { useSearchParams } from 'react-router-dom';
import { useEffect } from 'react';

const options = { newest: 'Newest', oldest: 'Oldest', gateEntry: 'Gate entry', vehicle: 'Vehicle', supplier: 'Supplier' };

export function readPage(value: string | null) {
  const page = Number(value);
  return value && /^[0-9]+$/.test(value) && Number.isSafeInteger(page) && page > 0 && page <= 100_000 ? page : 1;
}

export function usePageClamp(total: number | undefined, pageSize = 50) {
  const [params, setParams] = useSearchParams();
  const raw = params.get('page');
  const page = readPage(raw);
  const pages = total === undefined ? undefined : Math.max(1, Math.ceil(total / pageSize));
  useEffect(() => {
    const bounded = pages === undefined ? page : Math.min(page, pages);
    const invalid = raw !== null && raw !== String(page);
    if (!invalid && bounded === page) return;
    setParams(previous => {
      const next = new URLSearchParams(previous);
      if (bounded === 1) next.delete('page'); else next.set('page', String(bounded));
      return next;
    }, { replace: true });
  }, [raw, page, pages, setParams]);
  return pages;
}

export function useWorkPaging(defaultSort: 'newest' | 'oldest') {
  const [params, setParams] = useSearchParams();
  const page = readPage(params.get('page'));
  const selected = params.get('sort');
  const sort = selected && Object.hasOwn(options, selected) ? selected : defaultSort;
  const changePage = (n: number) => setParams(p => { p.set('page', String(n)); return p; });
  function controls(total?: number) {
    return <nav aria-label="List pages" className="flex items-center gap-4 py-3">
      <label>Sort by <select value={sort} onChange={e => setParams(p => {
        p.set('sort', e.target.value); p.delete('page'); return p;
      })}>{Object.entries(options).map(([value, label]) => <option key={value} value={value}>{label}</option>)}</select></label>
      <button type="button" disabled={page <= 1} onClick={() => changePage(page - 1)}>Previous</button>
      <span>{total === undefined ? 'Loading…' : `Page ${page} of ${Math.max(1, Math.ceil(total / 50))} · ${total.toLocaleString()} total`}</span>
      <button type="button" disabled={total === undefined || page * 50 >= total} onClick={() => changePage(page + 1)}>Next</button>
    </nav>;
  }
  return {page, sort, controls};
}
