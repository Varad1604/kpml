import { useState } from 'react';
import { Link, useSearchParams } from 'react-router-dom';
import { api } from '../../api';
import { useAsync } from '../../hooks/useAsync';
import { useAuth } from '../../auth/AuthContext';
import { can } from '../../auth/permissions';
import { useWrite } from '../../hooks/useWrite';
import type { GrnQcException } from '../../domain/types';
import { Button } from '../../components/ui/Button';
import { TextAreaField } from '../../components/ui/Field';
import { Card, PageHeader } from '../../components/ui/Layout';
import { EmptyState, ErrorState, LoadingState } from '../../components/ui/States';
import { WriteError } from '../../components/ui/WriteError';

export function GrnQcExceptionsPage() {
  const { user } = useAuth();
  const canResolve = can(user, 'grn.exception.resolve');
  const [params, setParams] = useSearchParams();
  const older = params.get('older') === 'true';
  const { state, reload } = useAsync(() => api.listGrnQcExceptions?.(older) ?? Promise.resolve([]), [older]);
  return <>
    <PageHeader title="Exception: GRN before QC" back="/receiving"
      description={state.status === 'success' ? `${state.data.length} ${older ? 'older' : 'current'} truck exceptions` : undefined}
      actions={<Button variant="secondary" onClick={() => setParams(older ? {} : { older: 'true' })}>{older ? 'Show current exceptions' : 'Review older exceptions'}</Button>} />
    {state.status === 'loading' ? <LoadingState /> : state.status === 'error'
      ? <ErrorState error={state.error} onRetry={reload} />
      : state.data.length === 0 ? <EmptyState title="No GRN before QC exceptions" />
      : <div className="space-y-4">{state.data.map((item) => (
        <GrnQcExceptionCard key={`${item.visitId}:${item.grnRef}`} item={item} reload={reload} canResolve={canResolve} />
      ))}</div>}
  </>;
}

function GrnQcExceptionCard({ item, reload, canResolve }: { item: GrnQcException; reload: () => void; canResolve: boolean }) {
  const [reason, setReason] = useState('');
  const write = useWrite();
  const text = reason.trim();
  const disabled = !!write.busy || text.length < 10 || text.length > 300;
  async function resolve(decision: 'hold' | 'void') {
    if (!canResolve || !api.resolveGrnQcException || disabled) return;
    const result = await write.run(decision, (key) => api.resolveGrnQcException!(
      { visitId: item.visitId, grnRef: item.grnRef, decision, reason: text }, { idempotencyKey: key },
    ));
    if (result.ok) reload();
  }
  return <Card title={`${item.gateEntry} · GRN ${item.grnRef}`}>
    <Link className="act" to={`/receiving/${item.visitId}`}>Open truck {item.vehicle}</Link>
    {canResolve && <><TextAreaField label="Reason for resolution" value={reason} maxLength={300} rows={2}
      onChange={(event) => setReason(event.target.value)} hint="Enter 10 to 300 characters." />
    <WriteError error={write.error} onReload={reload} />
    <div className="mt-4 flex flex-wrap gap-3">
      <Button onClick={() => void resolve('hold')} disabled={disabled}>Hold GRN and send to QC</Button>
      <Button variant="secondary" onClick={() => void resolve('void')} disabled={disabled}>Void GRN</Button>
    </div></>}
  </Card>;
}
