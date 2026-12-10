import { useQcRefresh } from '../qc/qcRefresh';
import { historyLabel, historyDetail } from '../../lib/historyLabels';
import { DataManNotice } from '../dataman/DataManBits';
import { useLocation, useParams } from 'react-router-dom';
import { useAuth } from '../../auth/AuthContext';
import { useCallback, useState } from 'react';
import { can, canOverrideOpenPlate } from '../../auth/permissions';
import { Button, ButtonLink } from '../../components/ui/Button';
import { Alert } from '../../components/ui/States';
import { GRN_BEFORE_QC_LABEL, GRN_BEFORE_QC_TEXT } from '../../domain/grnBeforeQc';
import { hasRecordedGrn } from '../../domain/status';
import { api } from '../../api';
import { TextAreaField } from '../../components/ui/Field';
import { WriteError } from '../../components/ui/WriteError';
import { useWrite } from '../../hooks/useWrite';
import { useAsync } from '../../hooks/useAsync';
import { deriveNet, formatDecimal } from '../../domain/decimal';
import { dataQualityWarnings, displayValue } from '../../domain/dataQuality';
import { ApiError } from '../../api/errors';
import { formatDateTime } from '../../lib/format';
import { PageHeader, ReadOnlyItem, Section, kvGrid } from '../../components/ui/Layout';
import { ErrorState, LoadingState } from '../../components/ui/States';
import { ExitTag, GrnTag, QcTag, VisitStatusTags } from '../../components/ui/StatusTag';
import { Timeline } from '../../components/ui/Timeline';
import { TruckTracker } from '../../components/ui/TruckTracker';
import { buildTracker, trackerTrucks } from '../../domain/journey';
import { NoDeductionNotice, QcHistory } from '../qc/QcReadings';
import { GrnReplacementPanel } from './GrnReplacementPanel';

const kg = (q: { value: string; unit: string } | null) => (q ? formatDecimal(q.value) : null);
const DETAIL_TIMEOUT_MS = 15_000;

function loadVisitDetail(id: string) {
  let timeout: number | undefined;
  const detail = Promise.all([api.getVisit(id, { local: true }), api.getQcInspection(id).catch(() => null), api.getTimeline(id)])
    .then(([visit, inspection, timeline]) => ({ id, visit, inspection, timeline }));
  const timedOut = new Promise<never>((_, reject) => {
    timeout = window.setTimeout(() => reject(new ApiError(
      'NETWORK_UNAVAILABLE', 'Truck details took too long to load. Retry.', 0, {}, undefined, { timeout: true, read: true },
    )), DETAIL_TIMEOUT_MS);
  });
  return Promise.race([detail, timedOut]).finally(() => window.clearTimeout(timeout));
}

/** Receiving entry detail — one shared record viewed by every permitted role. */
export function VisitDetailPage() {
  const { id = '' } = useParams();
  const { user } = useAuth();
  const notice = (useLocation().state as { notice?: string } | null)?.notice;
  const [plateReason, setPlateReason] = useState('');
  const plateWrite = useWrite();
  const { state, reload: reloadLocal } = useAsync(() => loadVisitDetail(id), [id]);
  const { state: live, reload: reloadLive } = useAsync(() => api.getVisit(id), [id]);
  const reload = useCallback(() => { reloadLocal(); reloadLive(); }, [reloadLocal, reloadLive]);
  useQcRefresh(reload);
  const crumbs = [{ label: 'Receiving Register', to: '/receiving' }, { label: 'Entry' }];

  if (state.status === 'error') return <><PageHeader back="/home" title="Receiving entry" crumbs={crumbs} /><ErrorState error={state.error} onRetry={reload} /></>;
  if (state.data?.id !== id) return <><PageHeader back="/home" title="Receiving entry" crumbs={crumbs} /><LoadingState /></>;
  const { visit, inspection, timeline } = state.data;
  const v = live.status === 'success' && live.data.id === visit.id && live.data.version >= visit.version ? live.data : visit;
  const dataMan = live.status === 'error' ? { status: 'unavailable' as const, data: null } : v.dataMan;
  const net = deriveNet(v.grossWeight, v.tareWeight);
  const gateEntry = displayValue(v.officialGateEntryRef);
  const latest = v.latestQcRevision === undefined ? inspection?.revisions.at(-1) : v.latestQcRevision;
  const submitted = latest?.state === 'submitted' ? latest : null;
  const status = latest && ['pending', 'submitted', 'in_progress'].includes(v.qcStatus)
    ? (submitted ? 'submitted' : 'in_progress') : v.qcStatus;
  const readingDetail = latest ? 'Latest readings are a draft.' :
    ['pending', 'in_progress'].includes(status) ? 'No readings submitted' : 'Revision details unavailable.';

  const fu = can(user, 'gate.followup');
  const showBlockedGrn = !fu && user?.roles.includes('gate_doc')
    && ['pending', 'in_progress', 'submitted', 'returned'].includes(status);
  const qualityWarnings = dataQualityWarnings(v);
  return (
    <>
      <PageHeader back="/home" mono title={gateEntry} crumbs={[{ label: 'Receiving Register', to: '/receiving' }, { label: gateEntry }]}
        status={<VisitStatusTags qc={status} exit={v.exitStatus} grn={v.grnStatus} />}
        description={<><span className="font-mono text-ink">{displayValue(v.vehicleNumber)}</span> · {displayValue(v.supplierDisplayName)} · {displayValue(v.materialDisplayName)}</>}
        actions={<>
          {can(user, 'receiving.edit') && v.exitStatus === 'on_premises' && <ButtonLink to={`/receiving/${v.id}/correct`} variant="ghost">Correct details</ButtonLink>}
          {can(user, 'qc.measure') && ['pending', 'in_progress', 'returned', 'submitted'].includes(v.qcStatus) && <ButtonLink to={`/qc/inspect/${v.id}`} variant={fu ? 'ghost' : 'primary'}>{v.qcStatus === 'submitted' ? (can(user, 'qc.decide') ? 'Record QC decision' : 'View QC') : 'Open QC inspection'}</ButtonLink>}
          {fu && <ButtonLink to={`/gate/follow-up/${v.id}`}>Tare, exit, GRN</ButtonLink>}
        </>} />
      {notice && <Alert tone="success" className="mb-8">{notice}</Alert>}
      {showBlockedGrn && <Alert tone="info" title="GRN is waiting for QC" className="mb-8">
        <p>GRN can be recorded only after QC accepts the load.</p>
        <Button disabled variant="secondary" className="mt-2">Record GRN</Button>
      </Alert>}
      {qualityWarnings.length > 0 && <Alert tone="warning" title="DataMan data needs review" className="mb-8">
        <ul className="list-disc pl-5">{qualityWarnings.map((warning) => <li key={warning}>{warning}</li>)}</ul>
      </Alert>}
      {v.grnQcException && <Alert tone="warning" title={GRN_BEFORE_QC_LABEL} className="mb-8">{GRN_BEFORE_QC_TEXT}</Alert>}
      {v.gateDuplicateOf && <Alert tone="warning" title="Duplicate gate entry, needs review">Check the existing truck in the register before using this record.</Alert>}
      {v.plateOverrideNeedsReview && (
        <Alert tone="warning" title="Plate override awaiting review" className="mb-8">
          <p>Another authorized user must approve this request before exit.</p>
          {canOverrideOpenPlate(user) && user?.id !== v.plateOverrideRequestedBy && api.approvePlateOverride && <>
            <TextAreaField label="Plate approval reason" value={plateReason} maxLength={300} rows={2}
              onChange={(event) => setPlateReason(event.target.value)} />
            <WriteError error={plateWrite.error} onReload={reload} />
            <Button disabled={!!plateWrite.busy || plateReason.trim().length < 10} onClick={async () => {
              const result = await plateWrite.run('approve-plate', (key) => api.approvePlateOverride!(
                v.id, plateReason.trim(), { idempotencyKey: key, expectedVersion: v.version },
              ));
              if (result.ok) reload();
            }}>Approve plate override</Button>
          </>}
        </Alert>
      )}
      <DataManNotice v={{ dataMan }} onRetry={reloadLive} />
      <GrnReplacementPanel v={v} onDecided={() => reload()} onReload={reload} className="mb-8" />

      <div className="mx-auto min-w-0 max-w-[1216px]">
        <div className="flex min-w-0 flex-col gap-11">
          <TruckTracker tracker={buildTracker(trackerTrucks(v), v.journey)} history={<Timeline events={timeline} />} />
          <Section title="Where it stands">
            <ul className="border-t border-rule">
              {[
                { stage: 'QC', tag: <QcTag s={status} />, detail: submitted ? <>Latest submitted: revision <span className="font-mono">{submitted.revision}</span></> : readingDetail },
                { stage: 'Exit', tag: <ExitTag s={v.exitStatus} />, detail: v.physicalExitAt ? <>Out at <span className="font-mono">{formatDateTime(v.physicalExitAt)}</span></> : 'Truck inside' },
                { stage: 'GRN (DataMan)', tag: <GrnTag s={v.grnStatus} />, detail: hasRecordedGrn(v) ? <>GRN No. <span className="font-mono text-ink">{v.officialGrnRef}</span>, recorded</> : v.grnQcException ? <>DataMan GRN <span className="font-mono text-ink">{v.officialGrnRef}</span> · not recorded until QC accepts</> : v.handwrittenGrnRef ? `Official GRN ${v.pendingGrnReplacement ? `${v.pendingGrnReplacement.officialGrnRef} waiting for approval` : 'pending'} · handwritten GRN ${v.handwrittenGrnRef} · ${v.handwrittenGrnDate}` : 'Not entered yet' },
              ].map((r) => (
                <li key={r.stage} className="grid grid-cols-[128px_minmax(0,1fr)] gap-x-4 gap-y-0.5 border-b border-rule py-2.5 sm:grid-cols-[160px_190px_minmax(0,1fr)]">
                  <span className="text-[15px] text-muted">{r.stage}</span>
                  <span>{r.tag}</span>
                  <span className="col-start-2 text-[15px] text-ink-soft sm:col-start-auto">{r.detail}</span>
                </li>
              ))}
            </ul>
          </Section>

          <Section title="Gate entry">
            <dl className={kvGrid}>
              <ReadOnlyItem label="Gate Entry No." value={v.officialGateEntryRef} mono />
              <ReadOnlyItem label="Vehicle No." value={displayValue(v.vehicleNumber)} mono />
              <ReadOnlyItem label="Supplier" value={displayValue(v.supplierDisplayName)} />
              <ReadOnlyItem label="Material" value={displayValue(v.materialDisplayName)} />
              <ReadOnlyItem label="Challan No." value={displayValue(v.challanRef)} mono />
              <ReadOnlyItem label="PO No." value={displayValue(v.poRef)} mono />
              <ReadOnlyItem label="Arrival time" value={v.arrivedAt ? <span className="font-mono">{formatDateTime(v.arrivedAt)}</span> : 'Not recorded'} />
              <ReadOnlyItem label="Entered by" value={<>{historyLabel(v.createdBy)} · <span className="font-mono text-[15px]">{formatDateTime(v.createdAt)}</span></>} />
              {v.notes && <ReadOnlyItem label="Remarks" value={historyDetail(v.notes)} />}
            </dl>
          </Section>

          <Section title="Weighment">
            <dl className={kvGrid}>
              <ReadOnlyItem label="Gross Wt (kg)" value={kg(v.grossWeight) ?? 'Not recorded'} mono={!!v.grossWeight} />
              <ReadOnlyItem label="Tare Wt (kg)" value={kg(v.tareWeight) ?? 'Not recorded'} mono={!!v.tareWeight} />
              <ReadOnlyItem label="Net Wt (kg)" value={net ? formatDecimal(net) : '—'} mono={!!net} />
            </dl>
          </Section>

          <Section title="QC readings">
            {inspection && (inspection.revisions.length || inspection.reviews.length)
              ? <QcHistory inspection={inspection} />
              : <p className="border-t border-rule py-3 text-[16px] text-muted">{latest ? 'Detailed readings unavailable.' : readingDetail}</p>}
            <div className="mt-4"><NoDeductionNotice /></div>
          </Section>
        </div>
      </div>
    </>
  );
}
