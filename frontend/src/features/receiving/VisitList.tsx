import { grnStatusMeta } from '../../domain/status';
import type { ReceivingVisit } from '../../domain/types';
import { useAuth } from '../../auth/AuthContext';
import { TruckCard, TruckCardList } from '../../components/truck/TruckCard';
import { actorsFor } from '../../components/truck/truckStage';

/** Receiving register: colour-coded truck cards (row layout on wide screens). */
export function VisitList({ visits }: { visits: ReceivingVisit[] }) {
  const { user } = useAuth();
  const actors = actorsFor(user);
  return (
    <TruckCardList>
      {visits.map((v) => <li key={v.id}><TruckCard v={v} actors={actors} extra={v.grnStatus === 'handwritten_recorded' ? grnStatusMeta[v.grnStatus].label : undefined} to={`/receiving/${v.id}`} /></li>)}
    </TruckCardList>
  );
}
