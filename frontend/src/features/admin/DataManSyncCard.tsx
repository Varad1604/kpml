import { useEffect } from 'react';
import { config } from '../../config';
import { toApiErrorFromResponse } from '../../api/http/httpAdapter';
import { Button } from '../../components/ui/Button';
import { Card, TableWrap } from '../../components/ui/Layout';
import { ErrorState, LoadingState } from '../../components/ui/States';
import { useAsync } from '../../hooks/useAsync';

interface SyncRow {
  tableName: string;
  status: string;
  found: number;
  processed: number;
  skipped: number;
  completedAt: string | null;
}

export function DataManSyncCard() {
  const { state, reload } = useAsync(async (): Promise<SyncRow[]> => {
    const response = await fetch(`${config.apiBaseUrl}/erp/sync/summary`, { cache: 'no-store', credentials: 'include' });
    if (!response.ok) throw await toApiErrorFromResponse(response);
    return (await response.json()).data;
  }, []);
  useEffect(() => {
    const interval = window.setInterval(reload, 30_000);
    return () => window.clearInterval(interval);
  }, [reload]);
  return <Card title="DataMan sync" className="mb-14">
    <Button variant="secondary" size="sm" onClick={reload}>Refresh</Button>
    {state.status === 'loading' && !state.data && <LoadingState />}
    {state.status === 'error' && <ErrorState error={state.error} onRetry={reload} />}
    {state.data?.length === 0 && <p>No completed sync has been recorded.</p>}
    {!!state.data?.length && <TableWrap><table className="tbl">
      <thead><tr>{['Source', 'Status', 'Found', 'Processed', 'Skipped', 'Completed'].map((column) => <th key={column} scope="col">{column}</th>)}</tr></thead>
      <tbody>{state.data.map((row) => <tr key={row.tableName}>
        <th scope="row">{row.tableName}</th><td>{row.status}</td><td>{row.found}</td>
        <td>{row.processed}</td><td>{row.skipped}</td>
        <td>{row.completedAt ? new Date(row.completedAt).toLocaleString() : '—'}</td>
      </tr>)}</tbody>
    </table></TableWrap>}
  </Card>;
}
