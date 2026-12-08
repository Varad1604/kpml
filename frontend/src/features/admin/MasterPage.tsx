import { useState } from 'react';
import { api, describeError, toApiError } from '../../api';
import type { MasterItem } from '../../api/ReceivingApi';
import { PageHeader } from '../../components/ui/Layout';
import { Button } from '../../components/ui/Button';
import { useAsync } from '../../hooks/useAsync';

export function MasterPage() {
  const { state, reload } = useAsync(() => api.listMasterItems?.() ?? Promise.resolve([]), []);
  const [query, setQuery] = useState('');
  const [error, setError] = useState('');
  const [busy, setBusy] = useState(false);
  async function approve(item: MasterItem) {
    if (!api.approveMasterItem || busy) return;
    setBusy(true);
    setError('');
    try { await api.approveMasterItem(item); reload(); }
    catch (e) { setError(describeError(toApiError(e)).body); }
    finally { setBusy(false); }
  }
  const pending = state.data?.filter(item => !item.approved && item.active && item.value.toLowerCase().includes(query.trim().toLowerCase()));
  return <section>
    <PageHeader title="Master review" description="Review suppliers and materials discovered in DataMan. Approving a material adds it to the raw-material picker." />
    <label>Search pending names <input value={query} onChange={e => setQuery(e.target.value)} /></label>
    {state.status === 'loading' && <p>Loading master items…</p>}
    {state.status === 'error' && <button onClick={reload}>Could not load master items. Retry</button>}
    {error && <p role="alert">{error}</p>}
    {state.status === 'success' && !pending?.length && <p>No pending names match.</p>}
    <ul>{pending?.map(item => <li className="flex items-center gap-4 border-b py-2" key={item.id}>
      <span>{item.kind} · {item.value}</span><Button disabled={busy} onClick={() => approve(item)}>Approve</Button>
    </li>)}</ul>
  </section>;
}
