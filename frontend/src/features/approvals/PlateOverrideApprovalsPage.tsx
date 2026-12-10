import { api } from '../../api';
import { useAsync } from '../../hooks/useAsync';
import { ButtonLink } from '../../components/ui/Button';
import { Card, PageHeader } from '../../components/ui/Layout';
import { EmptyState, ErrorState, LoadingState } from '../../components/ui/States';

export function PlateOverrideApprovalsPage() {
  const { state, reload } = useAsync(() => api.listPlateOverrideApprovals(), []);
  return <>
    <PageHeader title="Plate override approvals" back="/home" />
    {state.status === 'loading' ? <LoadingState /> : state.status === 'error'
      ? <ErrorState error={state.error} onRetry={reload} />
      : state.data.length === 0 ? <EmptyState title="No plate overrides awaiting approval" />
      : <div className="space-y-4">{state.data.map(visit => (
        <Card key={visit.id} title={visit.officialGateEntryRef} subtitle={visit.vehicleNumber}>
          <ButtonLink to={`/receiving/${visit.id}`} variant="secondary">Open visit</ButtonLink>
        </Card>
      ))}</div>}
  </>;
}
