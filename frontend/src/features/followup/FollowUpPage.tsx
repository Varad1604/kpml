import { historyDetail } from '../../lib/historyLabels';
import { useEffect, useState, type ReactNode } from 'react';
import { useParams, useSearchParams } from 'react-router-dom';
import { CircleCheck, DoorOpen, Lock, Receipt, Scale } from 'lucide-react';
import { api } from '../../api';
import { useAuth } from '../../auth/AuthContext';
import { roleMatrix } from '../../auth/permissions';
import { useAsync } from '../../hooks/useAsync';
import { useWrite } from '../../hooks/useWrite';
import { deriveNet, formatDecimal, parseDecimalInput } from '../../domain/decimal';
import { canRecordExit, hasRecordedGrn, needsGrn, QC_ACCEPTED } from '../../domain/status';
import { GRN_BEFORE_QC_LABEL, isGrnBeforeQc } from '../../domain/grnBeforeQc';
import type { ReceivingVisit } from '../../domain/types';
import { formatDateTime, fromIstInput, toIstInput } from '../../lib/format';
import { Button, ButtonLink } from '../../components/ui/Button';
import { DecimalUnitField, TextAreaField, TextField } from '../../components/ui/Field';
import { Card, PageHeader } from '../../components/ui/Layout';
import { Alert, ErrorState, LoadingState, Note } from '../../components/ui/States';
import { VisitStatusTags } from '../../components/ui/StatusTag';
import { StatusChip, type UiTone } from '../../components/ui/StatusChip';
import { Timeline } from '../../components/ui/Timeline';
import { WriteError } from '../../components/ui/WriteError';
import { CheckboxField } from '../../components/ui/Dialog';
import { UnsavedChangesGuard } from '../../components/ui/UnsavedChangesGuard';
import { StepIndicator, StepPanel, SuccessPanel, SummaryList, WizardFooter } from '../../components/ui/Wizard';
import { SafeForm } from '../../components/ui/SafeForm';
import { NumberPlate } from '../../components/truck/TruckCard';
import { cn } from '../../components/ui/cn';
import { LatestQcSummary, NoDeductionNotice } from '../qc/QcReadings';
import { Bi } from '../../components/ui/Bi';
import { L } from '../../lib/i18n';
import { DM_BADGE, DataManNotice, FromDataMan, QuickReasons, istInputFromIso, prefillOf } from '../dataman/DataManBits';
import { GrnReplacementPanel } from '../receiving/GrnReplacementPanel';

type Job = 'tare' | 'exit' | 'grn';
const isJob = (x: string | null): x is Job => x === 'tare' || x === 'exit' || x === 'grn';
const kg = (v: string) => `${formatDecimal(v)} kg`;

/** v0.8.3 (B-06): exit needs a final QC decision — accepted, accepted with deduction, or rejected (the rejected load leaves under the mill procedure). */
function qcDone(v: ReceivingVisit) {
  return v.eligibility?.qcAccepted ?? QC_ACCEPTED.some((status) => status === v.qcStatus);
}

/** Gate follow-up: the three separate gate jobs (empty weight, exit, GRN No.), each a guided stepper. */
export function FollowUpPage() {
  const { id = '' } = useParams();
  const { user } = useAuth();
  const canReadInspection = !!user?.active && user.roles.some((role) => roleMatrix.roles[role]?.includes('qc.review_queue'));
  const [params, setParams] = useSearchParams();
  const job = isJob(params.get('do')) ? (params.get('do') as Job) : null;
  const { state, reload, setData } = useAsync(async () => {
    const [visit, inspection, timeline] = await Promise.all([
      api.getVisit(id),
      canReadInspection ? api.getQcInspection(id) : null,
      api.getTimeline(id),
    ]);
    return { visit, inspection, timeline };
  }, [id, canReadInspection]);
  const crumbs = [{ label: 'Home', to: '/home' }, { label: 'Tare / Exit / GRN', to: '/gate/follow-up' }, { label: 'Truck' }];
  if (state.status === 'loading' && !state.data) return <><PageHeader back="/gate/follow-up" title="Gate follow-up" crumbs={crumbs} /><LoadingState /></>;
  if (state.status === 'error' && !state.data) return <><PageHeader back="/gate/follow-up" title="Gate follow-up" crumbs={crumbs} /><ErrorState error={state.error} onRetry={reload} /></>;
  const { visit: v, inspection, timeline } = state.data!;
  const go = (j: Job | null) => setParams((p) => { if (j) p.set('do', j); else p.delete('do'); return p; });
  const saved = (visit: ReceivingVisit) => { setData({ ...state.data!, visit }); reload(); };
  const props = { v, onSaved: saved, onReload: reload, go };

  return (
    <div className="mx-auto max-w-4xl">
      <PageHeader back="/gate/follow-up" mono title={v.officialGateEntryRef} crumbs={[{ label: 'Home', to: '/home' }, { label: 'Tare / Exit / GRN', to: '/gate/follow-up' }, { label: v.officialGateEntryRef }]}
        description={<span className="flex flex-wrap items-center gap-3"><NumberPlate value={v.vehicleNumber} /><span>{v.supplierDisplayName} · {v.materialDisplayName}</span></span>}
        status={<VisitStatusTags qc={v.qcStatus} exit={v.exitStatus} grn={v.grnStatus} />}
        actions={<ButtonLink to={`/receiving/${v.id}`} variant="ghost">Full entry</ButtonLink>} />

      <DataManNotice v={v} onRetry={reload} />

      {job === 'tare' && <TareWizard key="tare" {...props} />}
      {job === 'exit' && <ExitWizard key="exit" {...props} />}
      {job === 'grn' && <GrnWizard key="grn" {...props} />}
      {!job && (
        <div className="flex flex-col gap-10">
          <JobTiles v={v} go={go} />
          {canReadInspection && <Card title="QC result">
            <LatestQcSummary inspection={inspection} />
            <div className="mt-4"><NoDeductionNotice /></div>
          </Card>}
          <Card title="History"><Timeline events={timeline} /></Card>
        </div>
      )}
    </div>
  );
}

type JobProps = { v: ReceivingVisit; onSaved: (v: ReceivingVisit) => void; onReload: () => void; go: (j: Job | null) => void };

function JobTiles({ v, go }: { v: ReceivingVisit; go: (j: Job) => void }) {
  const net = deriveNet(v.grossWeight, v.tareWeight);
  const exitReady = canRecordExit(v);
  const grnRecorded = hasRecordedGrn(v);
  const grnPending = needsGrn(v);
  const grnBeforeQc = isGrnBeforeQc(v);
  const tiles: { job: Job; icon: typeof Scale; title: string; tone: UiTone; status: string; detail: ReactNode; button?: string; disabled?: boolean }[] = [
    { job: 'tare', icon: Scale, title: 'Weigh empty truck',
      tone: v.tareWeight ? 'done' : v.exitStatus === 'exited' ? 'neutral' : 'action', status: v.tareWeight ? 'Done' : 'To do',
      detail: v.tareWeight ? <>Empty <span className="font-mono">{kg(v.tareWeight.value)}</span>{net && <> · Net <span className="font-mono font-semibold">{kg(net)}</span></>}</> : <>Loaded <span className="font-mono">{v.grossWeight ? kg(v.grossWeight.value) : '—'}</span></>,
      button: v.exitStatus === 'exited' ? undefined : v.tareWeight ? 'Correct empty weight' : 'Weigh empty truck' },
    { job: 'exit', icon: DoorOpen, title: 'Let truck out',
      tone: v.exitStatus === 'exited' ? 'done' : exitReady ? 'action' : 'waiting', status: v.exitStatus === 'exited' ? 'Done' : exitReady ? 'To do' : 'Not yet',
      detail: v.exitStatus === 'exited' ? <>Out at <span className="font-mono">{formatDateTime(v.physicalExitAt)}</span></> : exitReady ? 'The truck is ready for the mill exit checks.' : !v.tareWeight ? 'Weigh the empty truck first.' : v.plateOverrideNeedsReview ? 'Plate override needs approval from another authorized user.' : v.qcStatus === 'returned' ? 'QC asked for a re-check.' : 'Exit requires an accepted QC decision.',
      button: v.exitStatus === 'exited' ? undefined : 'Let truck out', disabled: !exitReady },
    { job: 'grn', icon: Receipt, title: 'Enter GRN No.',
      tone: grnRecorded ? 'done' : grnPending ? 'action' : 'waiting', status: grnRecorded ? 'Done' : grnPending ? 'To do' : 'Not yet',
      detail: grnRecorded ? <>GRN No. <span className="font-mono">{v.officialGrnRef}</span></> : grnBeforeQc ? <>DataMan GRN <span className="font-mono">{v.officialGrnRef}</span> · <span className="font-semibold">{GRN_BEFORE_QC_LABEL}</span></> : v.pendingGrnReplacement ? <>Official GRN <span className="font-mono">{v.pendingGrnReplacement.officialGrnRef}</span> waiting for approval</> : v.handwrittenGrnRef ? <>Official GRN pending · handwritten GRN <span className="font-mono">{v.handwrittenGrnRef}</span></> : grnPending ? (prefillOf(v)?.grn ? <>DataMan GRN <span className="font-mono">{prefillOf(v)?.grn}</span> ready to confirm.</> : 'Waiting for DataMan to make the GRN.') : v.qcStatus === 'rejected' ? <Bi l={L.grnRejectedLoad} /> : <Bi l={L.grnNeedsQc} />,
      button: grnBeforeQc ? 'Waiting for QC' : grnRecorded ? 'Correct GRN No.' : v.handwrittenGrnRef ? 'Link official GRN' : 'Enter GRN No.', disabled: !grnRecorded && !grnPending },
  ];
  return (
    <ol className="grid gap-4 md:grid-cols-3">
      {tiles.map((t, i) => {
        const Icon = t.icon;
        return (
          <li key={t.job} className={cn('flex flex-col gap-3 rounded-2xl border border-rule border-t-[6px] bg-surface p-5 shadow-sm',
            t.tone === 'done' ? 'border-t-done' : t.tone === 'action' ? 'border-t-action' : t.tone === 'waiting' ? 'border-t-wait' : 'border-t-field')}>
            <div className="flex items-center justify-between gap-2">
              <span className="flex items-center gap-2 text-[15px] font-semibold text-muted"><Icon aria-hidden size={22} strokeWidth={1.75} />{i + 1}</span>
              <StatusChip tone={t.tone} size="sm">{t.status}</StatusChip>
            </div>
            <h2 className="text-[19px] font-semibold text-ink">{t.title}</h2>
            <p className="flex-1 text-[16px] text-ink-soft">{typeof t.detail === 'string' ? historyDetail(t.detail) : t.detail}</p>
            {t.button ? <Button variant={t.tone === 'action' ? 'primary' : 'secondary'} disabled={t.disabled} onClick={() => go(t.job)}>{t.button}</Button>
              : <p className="flex items-center gap-2 text-[15px] text-muted"><Lock aria-hidden size={16} />Locked after exit</p>}
          </li>
        );
      })}
    </ol>
  );
}

function TareWizard({ v, onSaved, onReload, go }: JobProps) {
  const [isCorrection] = useState(() => !!v.tareWeight);
  const [step, setStep] = useState(0);
  // Zero typing: the empty weight is read from the DataMan weighbridge slip.
  const dm = prefillOf(v);
  const dmTare = dm?.weighment?.tare ?? null;
  const live = v.dataMan !== undefined && v.dataMan.status !== 'unavailable';
  const [raw, setRaw] = useState(dmTare ?? '');
  const [manual, setManual] = useState(false);
  useDataManWait(live && !dmTare && !manual, onReload);
  useEffect(() => { if (dmTare) setRaw(dmTare); }, [dmTare]);
  const [reason, setReason] = useState(isCorrection && dmTare ? `Updated from DataMan weighbridge slip ${dm?.weighment?.slipNo ?? dm?.weighment?.docId ?? ''}`.trim() : '');
  const [errs, setErrs] = useState<{ value?: string; correctionReason?: string }>({});
  const [done, setDone] = useState<string | null>(null);
  const w = useWrite();
  const parsed = parseDecimalInput(raw, { maxDecimals: 3, label: 'empty truck weight', max: 100_000 });
  const net = parsed.ok ? deriveNet(v.grossWeight, { value: parsed.value, unit: 'kg' }) : null;

  if (v.exitStatus === 'exited' && !done) return <Alert tone="warning" title="Locked">The truck has left, so the weights are locked.</Alert>;
  if (done) {
    const exitReady = canRecordExit(v);
    return (
      <SuccessPanel title={isCorrection ? 'Empty weight corrected' : 'Empty weight saved'}
        next={exitReady ? 'Let the truck out when the mill checks are done.' : 'Wait for an accepted QC decision.'}
        actions={<>
          {exitReady && <Button size="lg" onClick={() => go('exit')}>Let truck out</Button>}
          <ButtonLink to="/home" variant="secondary" size="lg">Back to Home</ButtonLink>
          <Button variant="ghost" onClick={() => go(null)}>Back to this truck</Button>
        </>}>{done}</SuccessPanel>
    );
  }

  function next() {
    const ex: typeof errs = {};
    if (live && !dmTare && !manual) ex.value = 'DataMan has no empty weight for this truck yet. Weigh it on the weighbridge; it appears here within a minute.';
    else if (!parsed.ok) ex.value = parsed.message;
    else if (!net) ex.value = `Empty weight must be less than the loaded weight (${v.grossWeight ? kg(v.grossWeight.value) : '—'}).`;
    if (isCorrection && !reason.trim()) ex.correctionReason = 'Enter the reason for changing the empty weight.';
    setErrs(ex);
    if (!Object.keys(ex).length) setStep(1);
  }
  async function save() {
    if (!parsed.ok) { setStep(0); return; }
    const value = parsed.value;
    const res = await w.run('tare', (k) => api.recordTare(v.id, { value, correctionReason: isCorrection ? reason : undefined }, { idempotencyKey: k, expectedVersion: v.version }));
    if (res.ok) { setDone(`Empty weight ${kg(value)}${net ? ` · net weight ${kg(net)}` : ''}.`); onSaved(res.data); }
    else if (res.error?.code === 'VALIDATION_FAILED') { setErrs(res.error.fields); setStep(0); }
  }

  return (
    <>
      <StepIndicator steps={['Empty weight', 'Check and confirm']} current={step} />
      <SafeForm onSubmit={() => (step === 0 ? next() : void save())} noValidate>
        <WriteError error={w.error?.code === 'VALIDATION_FAILED' ? null : w.error} onReload={onReload} className="mb-5" />
        {step === 0 ? (
          <StepPanel title={isCorrection ? 'Correct the empty weight' : 'Weigh the empty truck'} hint="Read the weighbridge with the unloaded truck on it.">
            <p className="text-[17px]">Loaded weight: <span className="font-mono font-semibold">{v.grossWeight ? kg(v.grossWeight.value) : '—'}</span>{isCorrection && v.tareWeight && <> · current empty weight <span className="font-mono">{kg(v.tareWeight.value)}</span></>}</p>
            {live && !dmTare && !manual && <WaitingNote what="weighbridge slip with the empty weight" onCheck={onReload} onOverride={() => setManual(true)} />}
            {manual && !dmTare && <Note>Manual override: DataMan had no empty weight. Your name is saved with this value in the history.</Note>}
            {dmTare && <FromDataMan>Empty weight from DataMan weighbridge slip {dm?.weighment?.slipNo ?? dm?.weighment?.docId}. Nothing to type.</FromDataMan>}
            <DecimalUnitField label="Empty truck weight (kg)" required unit="kg" placeholder="0.000" value={raw} autoFocus={!dmTare} className="h-14 text-[22px]" {...(dmTare || (live && !manual) ? { readOnly: true, badge: DM_BADGE, ...(dmTare ? {} : { placeholder: 'Waiting for DataMan…' }) } : {})}
              onChange={(e) => { setRaw(e.target.value); setErrs((x) => ({ ...x, value: undefined })); }} error={errs.value} hint="Up to 3 decimals." />
            {isCorrection && <QuickReasons options={['Weighbridge slip corrected in DataMan.', 'Truck weighed again.', 'Wrong slip picked earlier.']} onPick={(t) => { setReason(t); setErrs((x) => ({ ...x, correctionReason: undefined })); }} />}
            {isCorrection && <TextAreaField label="Reason for correction" required rows={2} maxLength={500} value={reason}
              onChange={(e) => { setReason(e.target.value); setErrs((x) => ({ ...x, correctionReason: undefined })); }} error={errs.correctionReason} hint="The old weight stays in the history." {...(dmTare ? { readOnly: true, badge: DM_BADGE } : {})} />}
          </StepPanel>
        ) : (
          <StepPanel title="Check and confirm">
            <SummaryList rows={[
              { label: 'Truck', value: <NumberPlate value={v.vehicleNumber} /> },
              { label: 'Loaded weight', value: v.grossWeight && <span className="font-mono">{kg(v.grossWeight.value)}</span> },
              { label: 'Empty weight', value: parsed.ok && <span className="font-mono">{kg(parsed.value)}</span> },
              { label: 'Net weight (paper)', value: net && <span className="font-mono text-[20px] font-semibold">{kg(net)}</span> },
              ...(isCorrection ? [{ label: 'Reason for correction', value: reason }] : []),
            ]} />
          </StepPanel>
        )}
        <WizardFooter onBack={step === 0 ? () => go(null) : () => setStep(0)} backLabel={step === 0 ? 'Cancel' : 'Back'} nextSubmits busy={w.busy === 'tare'}
          nextLabel={step === 0 ? 'Next' : isCorrection ? 'Save corrected weight' : 'Save empty weight'} />
      </SafeForm>
      <UnsavedChangesGuard when={!!raw && !w.busy && !done} message="The empty weight has not been saved." />
    </>
  );
}

function ExitWizard({ v, onSaved, onReload, go }: JobProps) {
  const [step, setStep] = useState(0);
  // Zero typing: the exit time is DataMan's gate-out time; if DataMan has none yet, it is now.
  const dmExit = istInputFromIso(prefillOf(v)?.entry.exitedAt);
  const [at, setAt] = useState(dmExit || toIstInput());
  // DataMan's gate-out time (GateOutDate + GateOutTime) wins as soon as it is read.
  useEffect(() => { if (dmExit) setAt(dmExit); }, [dmExit]);
  const [remarks, setRemarks] = useState('');
  const [checks, setChecks] = useState(false);
  const [errs, setErrs] = useState<Record<string, string>>({});
  const [done, setDone] = useState(false);
  const w = useWrite();
  const prereq: { ok: boolean; label: ReactNode }[] = [
    { ok: !!v.tareWeight, label: 'Empty truck weighed' },
    { ok: qcDone(v), label: 'QC accepted the load' },
    ...(v.plateOverrideNeedsReview ? [{ ok: false, label: 'Plate override needs approval' }] : []),
  ];
  const ready = prereq.every((p) => p.ok);
  // A returned truck is blocked (B-06); a rejected load remains blocked.
  const caution = v.qcStatus === 'rejected' ? 'QC rejected this load. Exit is blocked.' : null;

  if (done) return (
    <SuccessPanel title="Truck has left the mill"
      next={v.qcStatus === 'rejected' ? 'Gate follow-up for this rejected load is complete.' : hasRecordedGrn(v) ? 'Gate follow-up is complete. The papers can now go into a document package.' : 'Official GRN pending. Link it when it is created in DataMan.'}
      actions={needsGrn(v)
        ? <Button variant="secondary" size="lg" onClick={() => go('grn')}>Enter GRN No.</Button>
        : <ButtonLink to="/home" variant="secondary" size="lg">Back to Home</ButtonLink>}>Exit recorded at <span className="font-mono">{at.replace('T', ' ')}</span> IST.</SuccessPanel>
  );
  if (v.exitStatus === 'exited') return <Alert tone="success" title="Already out">Out at {formatDateTime(v.physicalExitAt)}.</Alert>;

  function next() {
    const ex: Record<string, string> = {};
    if (step === 0 && !checks) ex.millChecksConfirmed = 'Tick this once the mill exit checks are done.';
    if (step === 1 && !fromIstInput(at)) ex.physicalExitAt = 'Enter the exit date and time.';
    setErrs(ex);
    if (!Object.keys(ex).length) setStep((s) => s + 1);
  }
  async function save() {
    const iso = fromIstInput(at);
    if (!ready || !iso || !checks) { setStep(0); return; }
    const res = await w.run('exit', (k) => api.recordExit(v.id, { physicalExitAt: iso, remarks, millChecksConfirmed: checks }, { idempotencyKey: k, expectedVersion: v.version }));
    if (res.ok) { setDone(true); onSaved(res.data); }
    else if (res.error?.code === 'VALIDATION_FAILED') { setErrs(res.error.fields); setStep(res.error.fields.millChecksConfirmed ? 0 : 1); }
  }

  return (
    <>
      <StepIndicator steps={['Checks', 'Exit time', 'Check and confirm']} current={step} />
      <SafeForm onSubmit={() => (step < 2 ? next() : void save())} noValidate>
        <WriteError error={w.error?.code === 'VALIDATION_FAILED' ? null : w.error} onReload={onReload} className="mb-5" />
        {step === 0 && (
          <StepPanel title="Is the truck ready to leave?">
            <ul className="divide-y divide-rule rounded-xl border border-rule">
              {prereq.map((p, i) => (
                <li key={i} className="flex min-h-14 items-center justify-between gap-3 px-4">
                  <span className="text-[17px]">{p.label}</span>
                  <StatusChip tone={p.ok ? 'done' : 'waiting'} size="sm">{p.ok ? 'Done' : 'Not yet'}</StatusChip>
                </li>
              ))}
            </ul>
            {caution && <Alert tone="warning">{caution} Follow the mill procedure for rejected loads.</Alert>}
            {ready
              ? <CheckboxField checked={checks} onChange={(c) => { setChecks(c); setErrs({}); }} error={errs.millChecksConfirmed}>Mill exit checks for this truck are done.</CheckboxField>
              : <Alert tone="info">Finish the items above first.</Alert>}
          </StepPanel>
        )}
        {step === 1 && (
          <StepPanel title="When did it leave?" hint={dmExit ? 'Gate-out time from DataMan.' : 'It is filled in with the time now. Nothing to type.'}>
            {dmExit && <FromDataMan>Gate-out time read from DataMan. Nothing to type.</FromDataMan>}
            <TextField label="Exit time (IST)" required type="datetime-local" value={at} max={toIstInput()} onChange={(e) => setAt(e.target.value)} error={errs.physicalExitAt} {...(dmExit ? { readOnly: true, badge: DM_BADGE } : v.dataMan?.status === 'available' ? { readOnly: true } : {})}
              hint={dmExit ? 'DataMan gate-out time.' : 'Time now. DataMan has no gate-out time yet.'} />
            <QuickReasons label="Tap a remark (optional)" options={['Unloaded fully.', 'Left after QC decision.', 'Returned with load as per QC.']} onPick={setRemarks} />
            <TextAreaField label="Remarks (optional)" rows={2} maxLength={500} value={remarks} onChange={(e) => setRemarks(e.target.value)} error={errs.remarks} />
          </StepPanel>
        )}
        {step === 2 && (
          <StepPanel title="Check and confirm">
            <SummaryList rows={[
              { label: 'Truck', value: <NumberPlate value={v.vehicleNumber} /> },
              { label: 'Gate Entry No.', value: <span className="font-mono">{v.officialGateEntryRef}</span> },
              { label: 'Exit time', value: <span className="font-mono">{at.replace('T', ' ')} IST</span> },
              { label: 'Mill exit checks', value: checks ? 'Done' : 'Not ticked' },
              { label: 'Remarks', value: remarks },
            ]} />
          </StepPanel>
        )}
        <WizardFooter onBack={step === 0 ? () => go(null) : () => setStep((s) => s - 1)} backLabel={step === 0 ? 'Cancel' : 'Back'} nextSubmits busy={w.busy === 'exit'}
          nextDisabled={step === 0 && !ready} nextLabel={step < 2 ? 'Next' : 'Record exit'} />
      </SafeForm>
    </>
  );
}

function GrnWizard({ v, onSaved, onReload, go }: JobProps) {
  const [isCorrection] = useState(() => hasRecordedGrn(v));
  const [step, setStep] = useState(0);
  // Zero typing: the GRN No. is read from the DataMan purchase challan, so it is already verified there.
  const dm = prefillOf(v);
  const dmGrn = dm?.grn ?? null;
  const live = v.dataMan !== undefined && v.dataMan.status !== 'unavailable';
  const [ref, setRef] = useState(dmGrn ?? '');
  const [verified, setVerified] = useState(!!dmGrn);
  const [manual, setManual] = useState(false);
  const [showHandwritten, setShowHandwritten] = useState(false);
  useDataManWait(live && !dmGrn && !manual, onReload);
  useEffect(() => { if (dmGrn) { setRef(dmGrn); setVerified(true); } }, [dmGrn]);
  const [reason, setReason] = useState(isCorrection && dmGrn ? `Updated from DataMan purchase challan ${dm?.challan?.docId ?? ''}`.trim() : '');
  const [errs, setErrs] = useState<Record<string, string>>({});
  const [done, setDone] = useState<string | null>(null);
  const w = useWrite();
  // Round 10 R9-1: an official GRN over a handwritten GRN needs a reason and a Document Authority's approval.
  const replacing = !isCorrection && !!v.handwrittenGrnRef;
  const [replacementReason, setReplacementReason] = useState('');
  const [sentForApproval, setSentForApproval] = useState<ReceivingVisit | null>(null);
  // Round 10 R9-1: handwritten GRNs are offered only when the plant policy allows them.
  const [allowHandwritten, setAllowHandwritten] = useState(false);
  useEffect(() => {
    let alive = true;
    void Promise.resolve(api.packageAllowsHandwrittenGrn?.() ?? false).then((allowed) => { if (alive) setAllowHandwritten(allowed); }, () => undefined);
    return () => { alive = false; };
  }, []);

  if (sentForApproval) return (
    <SuccessPanel title="Sent for approval" next="A Document Authority must approve the official GRN before it replaces the handwritten GRN."
      actions={<ButtonLink to="/home" variant="secondary" size="lg">Back to Home</ButtonLink>}>
      <p>GRN No. <span className="font-mono">{sentForApproval.pendingGrnReplacement?.officialGrnRef}</span> is waiting for approval.</p>
    </SuccessPanel>
  );
  if (v.pendingGrnReplacement && !isCorrection) return (
    <GrnReplacementPanel v={v} onDecided={onSaved} onReload={onReload} />
  );
  if (done) return (
    <SuccessPanel title="GRN No. saved" next={v.exitStatus === 'exited' ? 'This truck is complete at the gate. The papers go into a document package.' : 'Let the truck out when it is ready.'}
      actions={<>
        {v.exitStatus !== 'exited' && <Button size="lg" onClick={() => go('exit')}>Let truck out</Button>}
        <ButtonLink to="/home" variant="secondary" size="lg">Back to Home</ButtonLink>
      </>}><p className="flex items-center gap-2"><CircleCheck aria-hidden size={20} className="text-done" />GRN No. <span className="font-mono">{done}</span></p></SuccessPanel>
  );
  if (!v.tareWeight && v.exitStatus === 'on_premises' && !isCorrection) return <Alert tone="info" title="Not yet">Weigh the empty truck first.</Alert>;
  if (!isCorrection && !needsGrn(v)) return <Alert tone="info" title="Not yet"><Bi l={v.qcStatus === 'rejected' ? L.grnRejectedLoad : L.grnNeedsQc} /></Alert>;

  function next() {
    const ex: Record<string, string> = {};
    if (!ref.trim()) {
      if (live && !dmGrn) ex.officialGrnRef = dm && dm.challanCount > 1 ? 'DataMan links more than one challan to this truck. Ask Head Office which GRN applies.' : 'DataMan has not made the GRN for this truck yet. It appears here within a minute of being made.';
      else ex.officialGrnRef = 'Enter the GRN No. from DataMan.';
    }
    if (!verified) ex.verifiedInDataManByStaff = 'Confirm you checked this GRN in DataMan.';
    if (isCorrection && !reason.trim()) ex.correctionReason = 'Enter the reason for changing the GRN No.';
    const why = replacementReason.trim();
    if (replacing && (why.length < 10 || why.length > 300)) ex.replacementReason = 'Give the reason for replacing the handwritten GRN (10 to 300 characters).';
    setErrs(ex);
    if (!Object.keys(ex).length) setStep(1);
  }
  async function save() {
    const value = ref.trim();
    // Stored exactly as typed (opaque string, leading zeros and suffixes kept).
    const res = await w.run('grn', (k) => api.recordGrn(v.id, { officialGrnRef: value, verifiedInDataManByStaff: verified, correctionReason: isCorrection ? reason : undefined,
      ...(replacing ? { replacementReason: replacementReason.trim() } : {}) }, { idempotencyKey: k, expectedVersion: v.version }));
    if (res.ok && res.data.pendingGrnReplacement) { setSentForApproval(res.data); onSaved(res.data); }
    else if (res.ok) { setDone(value); onSaved(res.data); }
    else if (res.error?.code === 'VALIDATION_FAILED') { setErrs(res.error.fields); setStep(0); }
  }

  if (showHandwritten && !v.handwrittenGrnRef && !dmGrn && !isCorrection) {
    return <HandwrittenGrnForm v={v} onReload={onReload} onCancel={() => setShowHandwritten(false)}
      onSaved={(updated) => { setShowHandwritten(false); onSaved(updated); }} />;
  }

  return (
    <>
      {v.handwrittenGrnRef && (
        <Alert tone={isCorrection ? 'info' : 'warning'} title={isCorrection ? 'Handwritten GRN' : 'Official GRN pending'}>
          {v.handwrittenGrnRef} · {v.handwrittenGrnDate}
        </Alert>
      )}
      {step === 0 && !isCorrection && !v.handwrittenGrnRef && !dmGrn && allowHandwritten && (
        <Button type="button" variant="secondary" onClick={() => setShowHandwritten(true)}>Record handwritten GRN</Button>
      )}
      <StepIndicator steps={['GRN No.', 'Check and confirm']} current={step} />
      <SafeForm onSubmit={() => (step === 0 ? next() : void save())} noValidate>
        <WriteError error={w.error?.code === 'VALIDATION_FAILED' ? null : w.error} onReload={onReload} className="mb-5" />
        {step === 0 ? (
          <StepPanel title={isCorrection ? 'Correct the GRN No.' : v.handwrittenGrnRef ? 'Link official GRN' : 'Enter the GRN No.'} hint="Use the GRN No. shown in DataMan.">
            {isCorrection && <p className="text-[17px]">Current GRN No.: <span className="font-mono">{v.officialGrnRef}</span></p>}
            {live && !dmGrn && !manual && <WaitingNote what="GRN" onCheck={onReload} onOverride={() => setManual(true)} />}
            {manual && !dmGrn && <Note>Manual override: DataMan had no GRN. Check it in DataMan; your name is saved with it in the history.</Note>}
            {dmGrn && <FromDataMan>GRN No. read from DataMan purchase challan {dm?.challan?.docId}. Nothing to type.</FromDataMan>}
            <TextField label={isCorrection ? 'Corrected GRN No.' : 'GRN No.'} required mono value={ref} maxLength={40} autoFocus={!dmGrn && !live} autoComplete="off" className="h-14 text-[20px]" {...(dmGrn ? { readOnly: true, badge: DM_BADGE } : { placeholder: dmGrn ? '' : 'Waiting for DataMan…' })}
              onChange={(e) => { setRef(e.target.value); setManual(true); setErrs((x) => ({ ...x, officialGrnRef: '' })); }} error={errs.officialGrnRef || undefined} />
            {isCorrection && <QuickReasons options={['GRN corrected in DataMan.', 'Wrong GRN picked earlier.']} onPick={setReason} />}
            {isCorrection && <TextAreaField label="Reason for correction" required rows={2} value={reason} onChange={(e) => setReason(e.target.value)} error={errs.correctionReason} {...(dmGrn ? { readOnly: true, badge: DM_BADGE } : {})} />}
            {replacing && <TextAreaField label="Reason for replacing the handwritten GRN" required rows={2} maxLength={300} value={replacementReason}
              hint="A Document Authority must approve the official GRN before it replaces the handwritten GRN."
              onChange={(e) => { setReplacementReason(e.target.value); setErrs((x) => ({ ...x, replacementReason: '' })); }} error={errs.replacementReason || undefined} />}
            <CheckboxField checked={verified} onChange={setVerified} error={errs.verifiedInDataManByStaff}>{dmGrn ? 'Read directly from DataMan.' : 'I checked this GRN in DataMan myself.'}</CheckboxField>
          </StepPanel>
        ) : (
          <StepPanel title="Check and confirm">
            <SummaryList rows={[
              { label: 'Truck', value: <NumberPlate value={v.vehicleNumber} /> },
              { label: 'GRN No.', value: <span className="font-mono text-[20px]">{ref.trim()}</span> },
              { label: 'Checked in DataMan', value: verified ? 'Yes, by me' : 'No' },
              ...(isCorrection ? [{ label: 'Reason for correction', value: reason }] : []),
              ...(replacing ? [{ label: 'Reason for replacing the handwritten GRN', value: replacementReason.trim() }] : []),
            ]} />
          </StepPanel>
        )}
        <WizardFooter onBack={step === 0 ? () => go(null) : () => setStep(0)} backLabel={step === 0 ? 'Cancel' : 'Back'} nextSubmits busy={w.busy === 'grn'}
          nextLabel={step === 0 ? 'Next' : isCorrection ? 'Save corrected GRN' : replacing ? 'Send for approval' : 'Save GRN'} />
      </SafeForm>
      <UnsavedChangesGuard when={!!ref && !w.busy && !done} message="The GRN No. has not been saved." />
    </>
  );
}

function HandwrittenGrnForm({ v, onSaved, onReload, onCancel }: Pick<JobProps, 'v' | 'onSaved' | 'onReload'> & { onCancel: () => void }) {
  const today = toIstInput().slice(0, 10);
  const [reference, setReference] = useState('');
  const [date, setDate] = useState(today);
  const w = useWrite();
  const fields = w.error?.fields;

  async function save() {
    const res = await w.run('handwritten-grn', (key) => api.recordGrn(v.id, {
      handwrittenGrnRef: reference.trim(), handwrittenGrnDate: date,
    }, { idempotencyKey: key, expectedVersion: v.version }), { reference, date, version: v.version });
    if (res.ok) onSaved(res.data);
  }

  return (
    <Card title="Handwritten GRN">
      <SafeForm onSubmit={() => void save()}>
        <div className="flex flex-col gap-4">
          <WriteError error={w.error?.code === 'VALIDATION_FAILED' ? null : w.error} onReload={onReload} />
          <TextField label="Handwritten GRN No." required maxLength={40} value={reference}
            onChange={(event) => setReference(event.target.value)} error={fields?.handwrittenGrnRef} />
          <TextField label="Handwritten GRN date" required type="date" max={today} value={date}
            onChange={(event) => setDate(event.target.value)} error={fields?.handwrittenGrnDate} />
          <div className="flex flex-wrap gap-3">
            <Button type="button" variant="ghost" onClick={onCancel}>Back to GRN</Button>
            <Button type="submit" disabled={!reference.trim() || !date} loading={!!w.busy}>Save handwritten GRN</Button>
          </div>
        </div>
      </SafeForm>
    </Card>
  );
}

/** While DataMan has not got a value yet, re-read the truck every 15 seconds. */
function useDataManWait(waiting: boolean, reload: () => void) {
  useEffect(() => {
    if (!waiting) return;
    const t = window.setInterval(reload, 15000);
    return () => window.clearInterval(t);
  }, [waiting, reload]);
}

function WaitingNote({ what, onCheck, onOverride }: { what: string; onCheck: () => void; onOverride?: () => void }) {
  return (
    <Alert tone="info" title="Waiting for DataMan">
      <p>The {what} is not in DataMan yet. This screen checks every 15 seconds and fills in by itself. Nothing to type.</p>
      <div className="mt-2 flex flex-wrap gap-2">
        <Button size="sm" variant="secondary" onClick={onCheck}>Check DataMan now</Button>
        {onOverride && <Button size="sm" variant="ghost" onClick={onOverride}>DataMan doesn't have it — enter manually</Button>}
      </div>
    </Alert>
  );
}
