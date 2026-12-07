import { useSearchParams } from 'react-router-dom';

const options = { newest: 'Newest', oldest: 'Oldest', gateEntry: 'Gate entry', vehicle: 'Vehicle', supplier: 'Supplier' };

export function useWorkPaging(defaultSort: 'newest' | 'oldest') {
  const [params, setParams] = useSearchParams();
  const raw = Number(params.get('page'));
  const page = Number.isInteger(raw) && raw >= 1 ? raw : 1;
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
