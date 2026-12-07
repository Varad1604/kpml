import { useQcRefresh } from '../qc/qcRefresh';
import { useState } from 'react';
import { api } from '../../api';
import { useAutoRefresh } from '../dataman/DataManBits';
import { listRecentVisits, WORK_WINDOW_DAYS } from '../../api/listAll';
import type { ReceivingVisit } from '../../domain/types';
import { useAsync } from '../../hooks/useAsync';
import { useAuth } from '../../auth/AuthContext';
import { can } from '../../auth/permissions';
import { Card, TextButton } from '../../components/ui/Layout';
import { TruckCard, TruckCardList } from '../../components/truck/TruckCard';
import { actorsFor } from '../../components/truck/truckStage';
import { EmptyState, ErrorState, LoadingState } from '../../components/ui/States';

/** Cards drawn at once; "Show more" adds another page. Thousands of cards at once froze the screen. */
const CARDS_AT_ONCE = 50;

/** Only a truck that has left, was accepted by QC and has a GRN No. can join a package (B-07). */
const readyForPackage = (v: ReceivingVisit) => v.exitStatus === 'exited' && v.grnStatus === 'reference_recorded'
  && (v.qcStatus === 'accepted' || v.qcStatus === 'accepted_with_deduction');

/** Why a truck cannot join a package yet, in the order the journey goes. */
function waitingReason(v: ReceivingVisit): string {
  if (v.qcStatus === 'submitted') return 'Waiting for QC decision';
  if (['pending', 'in_progress', 'submitted', 'returned'].includes(v.qcStatus)) return 'Waiting for QC';
  if (v.qcStatus === 'rejected') return 'Rejected by QC';
  if (v.exitStatus !== 'exited') return 'Not out yet';
  return 'GRN No. missing';
}

/**
 * Trucks recorded at the Gate whose documents have not yet reached Head Office.
 * Shown on the Document Packages page (to start a package) and read-only on the Head Office Inbox,
 * so every role sees new Gate entries as soon as they are saved.
 */
export function GateArrivals({ mode }: { mode: 'gate' | 'ho' }) {
  const { user } = useAuth();
  // Trucks of the last few days, newest first. The register holds years of DataMan gate
  // entries, none of them ever "sent", and drawing all of them froze the page.
  const { state, reload } = useAsync(async () => {
    const [visits, pkgs] = await Promise.all([listRecentVisits(api), api.listPackages(mode)]);
    const sent = new Set(pkgs.filter((p) => !['draft', 'ready_for_gate_check'].includes(p.status)).flatMap((p) => p.visitIds));
    const inPkg = new Map(pkgs.flatMap((p) => p.visitIds.map((id) => [id, p] as const)));
    const rows = visits.data.filter((v) => !sent.has(v.id)).map((v) => ({ v, pkg: inPkg.get(v.id) }));
    // A truck can join a package only when it is not in one already.
    const canJoin = (row: (typeof rows)[number]) => readyForPackage(row.v) && !row.pkg;
    // Trucks that can join a package now come first; the rest follow in arrival order.
    return mode === 'gate' ? rows.sort((a, b) => Number(canJoin(b)) - Number(canJoin(a))) : rows;
  }, []);
  useQcRefresh(reload);
  useAutoRefresh(reload);
  const [shown, setShown] = useState(CARDS_AT_ONCE);
  const all = state.data ?? [];
  const rows = all.slice(0, shown);
  const canStart = can(user, 'docs.prepare');
  const canView = can(user, 'receiving.view');
  const actors = actorsFor(user);
  const startable = rows.filter(({ v, pkg }) => readyForPackage(v) && !pkg).length;
  return (
    <Card as="div" title={mode === 'gate' ? 'Trucks from the gate' : 'Still at the gate'}
      subtitle={mode === 'gate'
        ? `Not yet sent to Head Office. Start one package per supplier invoice once the truck is out with QC accepted and a GRN No. Trucks that arrived in the last ${WORK_WINDOW_DAYS} days.`
        : 'Papers not sent yet. The Gate makes these packages; shown here for information.'}
      actions={<TextButton onClick={reload}>Refresh</TextButton>}>
      {state.status === 'loading' && !state.data && <LoadingState />}
      {state.status === 'error' && <ErrorState error={state.error} onRetry={reload} />}
      {state.data && state.status !== 'error' && (rows.length === 0 ? <EmptyState title="Nothing waiting at the gate." /> : (
        <>
          {mode === 'gate' && startable > 0 && <p className="mb-3 text-[15px] text-ink-soft">{startable} of these trucks can join a package now.</p>}
          <TruckCardList>
            {rows.map(({ v, pkg }) => {
              const ready = readyForPackage(v);
              // A truck still waiting on QC, the exit or its GRN is shown for information only.
              const link = canStart && (ready || pkg) ? (pkg ? `/documents/${pkg.id}` : `/documents/new?visit=${v.id}`) : canView ? `/receiving/${v.id}` : undefined;
              return (
                <li key={v.id}>
                  <TruckCard v={v} actors={actors} to={link}
                    chip={pkg ? { tone: 'waiting', label: `In ${pkg.packageRef} · not sent` } : ready && canStart ? { tone: 'action', label: 'No package yet' } : { tone: 'waiting', label: waitingReason(v) }}
                    action={canStart ? (pkg ? 'Open package' : ready ? 'Start package' : undefined) : undefined}
                    extra={v.officialGrnRef ? <p className="text-[15px] text-ink-soft">GRN <span className="font-mono">{v.officialGrnRef}</span></p> : undefined} />
                </li>
              );
            })}
          </TruckCardList>
        </>
      ))}
      {all.length > rows.length && (
        <p className="mt-4">
          <TextButton onClick={() => setShown((n) => n + CARDS_AT_ONCE)}>Show {Math.min(CARDS_AT_ONCE, all.length - rows.length)} more ({all.length - rows.length} not shown yet)</TextButton>
        </p>
      )}
    </Card>
  );
}
