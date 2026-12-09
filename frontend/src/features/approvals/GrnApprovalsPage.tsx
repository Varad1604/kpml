import { useEffect, useState } from 'react';
import { api } from '../../api';
import type { ReceivingVisit } from '../../domain/types';
import { useAsync } from '../../hooks/useAsync';
import { ButtonLink } from '../../components/ui/Button';
import { Card, PageHeader } from '../../components/ui/Layout';
import { EmptyState, ErrorState, LoadingState } from '../../components/ui/States';
import { GrnReplacementPanel } from '../receiving/GrnReplacementPanel';

export function GrnApprovalsPage() {
  const { state, reload } = useAsync(() => api.listGrnReplacementApprovals(), []);
  const [rows, setRows] = useState<ReceivingVisit[]>([]);

  useEffect(() => {
    if (state.status === 'success') setRows(state.data);
  }, [state]);

  return (
    <div className="mx-auto max-w-4xl">
      <PageHeader title="GRN replacement approvals" back="/home"
        description="Review official GRNs waiting to replace handwritten GRNs." />
      {state.status === 'loading' && <LoadingState label="Loading GRN approvals…" />}
      {state.status === 'error' && <ErrorState error={state.error} onRetry={reload} />}
      {state.status === 'success' && (rows.length
        ? <div className="flex flex-col gap-5">
          {rows.map((visit) => (
            <Card key={visit.id} title={visit.officialGateEntryRef} subtitle={`${visit.vehicleNumber} · ${visit.supplierDisplayName}`}>
              <GrnReplacementPanel v={visit} onReload={reload}
                onDecided={(updated) => setRows((current) => current.filter((row) => row.id !== updated.id))} />
              <div className="mt-4"><ButtonLink to={`/receiving/${visit.id}`} variant="secondary" size="sm">Open visit</ButtonLink></div>
            </Card>
          ))}
        </div>
        : <EmptyState title="No GRN replacement decisions pending." />)}
    </div>
  );
}
