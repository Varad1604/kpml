import { useCallback, useEffect, useRef, useState, type FormEvent } from 'react';
import { notifyQcChange } from './qcRefresh';
import { SafeForm } from '../../components/ui/SafeForm';
import { useParams } from 'react-router-dom';
import { UnsavedChangesGuard } from '../../components/ui/UnsavedChangesGuard';
import { api, describeError, toApiError, type ApiError } from '../../api';
import { useAsync } from '../../hooks/useAsync';
import { parseDecimalInput } from '../../domain/decimal';
import { deriveNet, formatDecimal } from '../../domain/decimal';
import type { Measurement, QcDecisionOutcome, QcInspection, ReceivingVisit } from '../../domain/types';
import { newIdempotencyKey } from '../../lib/format';
import { readWorkflowDraft, removeWorkflowDraft, workflowDraftKey, writeWorkflowDraft } from '../../lib/workflowDrafts';
import { Button, ButtonLink } from '../../components/ui/Button';
import { DecimalUnitField, TextAreaField } from '../../components/ui/Field';
import { Card, PageHeader, ReadOnlyItem, kvGrid } from '../../components/ui/Layout';
import { Alert, ErrorState, LoadingState, Note } from '../../components/ui/States';
import { QcTag } from '../../components/ui/StatusTag';
import { StepIndicator, StepPanel, SuccessPanel, SummaryList, WizardFooter } from '../../components/ui/Wizard';
import { NumberPlate } from '../../components/truck/TruckCard';
import { NoDeductionNotice, QcHistory } from './QcReadings';
import { decisionOutcomeLabel } from './qcLabels';
import { QcDecisionCard } from './QcDecision';
import { useAuth } from '../../auth/AuthContext';
import { can } from '../../auth/permissions';
import { DM_BADGE, DataManNotice, FromDataMan, QuickReasons, prefillOf, reading } from '../dataman/DataManBits';

/** QC inspection form, then (D-03) the QC Operator's final decision on the same screen. */
export function QcInspectionPage() {
  const { visitId = '' } = useParams();
  // Lives above the form so the confirmation survives the reload/remount after saving.
  const [notice, setNotice] = useState<Notice>(null);
  const local = useAsync(() => api.getVisit(visitId, { local: true }), [visitId]);
  const { state, reload: reloadVisit } = useAsync(() => api.getVisit(visitId), [visitId]);
  const { state: inspection, reload: reloadInspection } = useAsync(() => api.getQcInspection(visitId), [visitId]);
  const reload = useCallback(() => { reloadVisit(); reloadInspection(); }, [reloadVisit, reloadInspection]);
  const visit = state.data?.id === visitId ? state.data : local.state.data?.id === visitId ? local.state.data : null;

  const crumbs = [{ label: 'QC Queue', to: '/qc' }, { label: 'Inspection' }];
  const error = state.status === 'error' ? state.error : inspection.status === 'error' ? inspection.error : null;
  if (error?.code === 'NOT_FOUND') return <><PageHeader back="/qc" title="QC Inspection" crumbs={crumbs} />
    <Alert tone="warning" title="QC inspection not found">This inspection does not exist or is no longer available. <ButtonLink to="/qc" variant="secondary" size="sm">Back to QC queue</ButtonLink></Alert>
  </>;
  if (error) return <><PageHeader back="/qc" title="QC Inspection" crumbs={crumbs} /><ErrorState error={error} onRetry={reload} /></>;
  if (!visit || inspection.data === undefined || (inspection.data && inspection.data.visitId !== visitId)) return <><PageHeader back="/qc" title="QC Inspection" crumbs={crumbs} /><LoadingState label="Loading inspection…" /></>;
  return <InspectionForm key={`${visit.id}-${visit.version}-${(visit.dataMan?.status === 'available' ? visit.dataMan.data?.readings ?? [] : []).map((x) => `${x.code}=${x.value}`).join(',')}`} visit={visit} inspection={inspection.data} onSaved={reload} notice={notice} setNotice={setNotice} />;
}

type Notice = 'draft' | 'submitted' | `decided:${QcDecisionOutcome}` | null;
import { useQcLimits, isAboveLimit } from './qcLimits';

interface FormVals { moisture: string; impurity: string; remarks: string; revisionReason: string }
interface QcDraft { vals: FormVals; step: number }

function InspectionForm({ visit, inspection, onSaved, notice, setNotice }: {
  visit: ReceivingVisit; inspection: QcInspection | null; onSaved: () => void; notice: Notice; setNotice: (n: Notice) => void;
}) {
  const { user } = useAuth();
  const editable = can(user, 'qc.measure') && ['pending', 'in_progress', 'returned'].includes(visit.qcStatus);
  const awaitingDecision = visit.qcStatus === 'submitted' && can(user, 'qc.decide');
  const decidedOutcome = notice?.startsWith('decided:') ? notice.slice('decided:'.length) as QcDecisionOutcome : null;
  const lastRev = inspection?.revisions.at(-1);
  const draft = lastRev?.state === 'draft' ? lastRev : null;
  const isResubmission = visit.qcStatus === 'returned' || !!inspection?.revisions.some((r) => r.state === 'submitted');
  const valueOf = (code: string) => draft?.measurements.find((m) => m.code === code)?.value ?? '';

  const lab = visit.dataManLab;
  const matchedTest = lab?.records.length === 1 ? lab.records[0] : undefined;
  const sourceRemark = matchedTest?.remarks?.trim();
  const prefillRemark = (!lastRev && !isResubmission && sourceRemark && sourceRemark.length <= 1000) ? sourceRemark : '';
  // Zero typing: moisture and impurity are read from the DataMan lab test linked to this truck.
  const dm = prefillOf(visit);
  const dmMoisture = reading(dm, 'moisture')?.value ?? '';
  const dmImpurity = reading(dm, 'impurity')?.value ?? '';
  const dmRevision = isResubmission && dm?.lab ? `Re-sampled; readings updated from DataMan lab test ${dm.lab.docId}.` : '';
  const initial: FormVals = {
    moisture: valueOf('moisture') || dmMoisture, impurity: valueOf('impurity') || dmImpurity,
    remarks: draft?.remarks ?? prefillRemark, revisionReason: draft?.revisionReason ?? dmRevision,
  };
  // Live with DataMan: readings are never typed. Until the lab test is in DataMan the boxes
  // show "Waiting for DataMan" and the page re-reads DataMan every 15 seconds.
  // KAYGAONNew24 keeps no lab tests (dbo.LabTest is empty, 4 Dec 2026), so moisture and impurity
  // are measured and entered here by the QC Operator. They lock only when DataMan does hold a lab test.
  const dmLive = visit.dataMan?.status === 'available' && !!dm?.lab;
  const [manual, setManual] = useState(false);
  const dmWaiting = dmLive && editable && !manual && (!dmMoisture || !dmImpurity);
  useEffect(() => {
    if (!dmWaiting) return;
    const t = window.setInterval(onSaved, 15000);
    return () => window.clearInterval(t);
  }, [dmWaiting, onSaved]);
  const dmLock = (code: 'moisture' | 'impurity') => {
    const v = code === 'moisture' ? dmMoisture : dmImpurity;
    if (v && vals[code] === v) return { readOnly: true, badge: DM_BADGE };
    return dmLive && !manual ? { readOnly: true, badge: DM_BADGE, placeholder: 'Waiting for DataMan…' } : {};
  };
  const limits = useQcLimits();
  const [vals, setVals] = useState<FormVals>(initial);
  const [errors, setErrors] = useState<Partial<Record<keyof FormVals, string>>>({});
  const [busy, setBusy] = useState<'draft' | 'submit' | null>(null);
  const [serverError, setServerError] = useState<ApiError | null>(null);
  const idem = useRef(newIdempotencyKey());
  const alertRef = useRef<HTMLDivElement>(null);

  const dirty = JSON.stringify(vals) !== JSON.stringify(initial);
  const draftKey = user ? workflowDraftKey(user.id, 'qc', visit.id) : null;
  const [restoreDraft, setRestoreDraft] = useState<QcDraft | null>(null);
  const [draftReady, setDraftReady] = useState(false);
  useEffect(() => {
    if (!draftKey) return;
    const stored = readWorkflowDraft<QcDraft>(draftKey);
    if (stored && stored.vals && Number.isInteger(stored.step) && stored.step >= 0 && stored.step <= 2) {
      setRestoreDraft(stored);
    }
    setDraftReady(true);
  }, [draftKey]);

  const set = (k: keyof FormVals) => (e: { target: { value: string } }) => {
    setVals((v) => ({ ...v, [k]: e.target.value }));
    setErrors((x) => ({ ...x, [k]: undefined }));
    setNotice(null);
  };

  function collect(intent: 'draft' | 'submit'): Measurement[] | null {
    const e: Partial<Record<keyof FormVals, string>> = {};
    const out: Measurement[] = [];
    for (const code of ['moisture', 'impurity'] as const) {
      const raw = vals[code];
      if (!raw.trim()) {
        if (intent === 'submit') e[code] = `Enter the ${code} reading before submitting.`;
        continue;
      }
      const r = parseDecimalInput(raw, { maxDecimals: 2, label: `${code} reading`, max: 100 });
      if (!r.ok) e[code] = r.message; else out.push({ code, value: r.value, unit: 'percent' });
    }
    const moisture = out.find((measurement) => measurement.code === 'moisture');
    const impurity = out.find((measurement) => measurement.code === 'impurity');
    if (moisture && impurity &&
        percentageHundredths(moisture.value) + percentageHundredths(impurity.value) > 10_000n) {
      e.moisture = 'Moisture plus impurity must not exceed 100%.';
    }
    if (intent === 'submit' && out.some(m => isAboveLimit(m.code, m.value, limits)) &&
        (vals.remarks.trim().length < 10 || vals.remarks.trim().length > 500)) e.remarks = 'Enter remarks of 10 to 500 characters for an above-limit reading.';
    if (intent === 'submit' && isResubmission && !vals.revisionReason.trim()) e.revisionReason = 'Explain what changed in this revision.';
    if (intent === 'draft' && out.length === 0 && !vals.remarks.trim() && !Object.keys(e).length) e.moisture = 'Enter at least one reading or a remark to save a draft.';
    setErrors(e);
    if (Object.keys(e).length) { requestAnimationFrame(() => alertRef.current?.focus()); return null; }
    return out;
  }

  async function send(intent: 'draft' | 'submit') {
    if (busy) return;
    const measurements = collect(intent);
    if (!measurements) return;
    setBusy(intent);
    setServerError(null);
    try {
      await api.submitQc(visit.id, { measurements, remarks: vals.remarks, revisionReason: isResubmission ? vals.revisionReason : undefined, intent },
        { idempotencyKey: idem.current, expectedVersion: visit.version });
      idem.current = newIdempotencyKey();
      if (intent === 'submit' && draftKey) removeWorkflowDraft(draftKey);
      setNotice(intent === 'submit' ? 'submitted' : 'draft');
      notifyQcChange();
      onSaved();
    } catch (err) {
      const e = toApiError(err);
      setServerError(e);
      if (e.code === 'VALIDATION_FAILED') setErrors(e.fields);
      requestAnimationFrame(() => alertRef.current?.focus());
    } finally {
      setBusy(null);
    }
  }

  const [step, setStep] = useState(0);
  useEffect(() => {
    if (!draftKey || !draftReady || restoreDraft || !editable || busy || notice) return;
    if (JSON.stringify(vals) === JSON.stringify(initial) && step === 0) return;
    writeWorkflowDraft(draftKey, { vals, step } satisfies QcDraft);
  }, [draftKey, draftReady, restoreDraft, editable, busy, notice, vals, initial, step]);
  const revNo = (inspection?.revisions.filter((r) => r.state === 'submitted').length ?? 0) + 1;
  const STEPS = ['Readings', 'Remarks', 'Check and confirm'];

  /** Check only the current step before moving on (Back keeps everything). */
  function next() {
    const e: Partial<Record<keyof FormVals, string>> = {};
    if (step === 0) {
      let moisture: string | undefined;
      let impurity: string | undefined;
      for (const code of ['moisture', 'impurity'] as const) {
        const r = parseDecimalInput(vals[code], { maxDecimals: 2, label: `${code} reading`, max: 100 });
        if (!r.ok) e[code] = r.message;
        else if (code === 'moisture') moisture = r.value;
        else impurity = r.value;
      }
      if (moisture !== undefined && impurity !== undefined &&
          percentageHundredths(moisture) + percentageHundredths(impurity) > 10_000n) {
        e.moisture = 'Moisture plus impurity must not exceed 100%.';
      }
    }
    if (step === 1 && isResubmission && !vals.revisionReason.trim()) e.revisionReason = 'Explain what changed in this revision.';
    setErrors(e);
    if (!Object.keys(e).length) setStep((x) => x + 1);
  }
  const onSubmit = (ev?: FormEvent) => {
    ev?.preventDefault();
    if (step < 2) { next(); return; }
    if (collect('submit')) void send('submit'); else setStep(0);
  };

  const d = serverError ? describeError(serverError) : null;
  const decidedLabel = decidedOutcome ? decisionOutcomeLabel[decidedOutcome] : '';
  // What the Gate does next depends on DataMan: with the empty weight already there, the truck is ready to leave.
  const gateNext = visit.tareWeight ? 'The Gate lets the truck out.' : 'The Gate weighs the empty truck and lets it out.';
  const decidedNext: Record<QcDecisionOutcome, string> = {
    accepted: gateNext,
    accepted_with_deduction: `${gateNext} Head Office sees the deduction reason.`,
    returned: 'Take a second sample and enter the corrected readings.',
    rejected: 'The Gate follows the mill procedure for rejected loads.',
  };

  return (
    <div className="mx-auto max-w-4xl">
      <PageHeader back="/qc"
        title={visit.officialGateEntryRef} mono
        crumbs={[{ label: 'Home', to: '/home' }, { label: 'QC Queue', to: '/qc' }, { label: visit.officialGateEntryRef }]}
        status={<QcTag s={visit.qcStatus} />}
        description={<span className="flex flex-wrap items-center gap-3"><NumberPlate value={visit.vehicleNumber} /><span>{visit.supplierDisplayName} · {visit.materialDisplayName} · <span className="font-mono">{visit.grossWeight ? formatDecimal(visit.grossWeight.value) : '—'} kg</span></span></span>}
      />

      <div className="flex flex-col gap-10">
        <div ref={alertRef} tabIndex={-1} className="flex flex-col gap-2 outline-none empty:hidden">
          {serverError && d && (
            <Alert tone="danger" title={d.title}>
              <p>{serverError.code === 'VALIDATION_FAILED' ? 'Please correct the marked fields.' : d.body}</p>
              {serverError.code === 'NETWORK_UNAVAILABLE' && <p className="mt-1">Nothing was saved. Your readings are still on screen. Please try again.</p>}
              {serverError.code === 'VERSION_CONFLICT' && <Button variant="secondary" size="sm" className="mt-2" onClick={onSaved}>Reload latest</Button>}
            </Alert>
          )}
        </div>

        <DataManNotice v={visit} onRetry={onSaved} />

        <DataManTruckFacts visit={visit} />

        {decidedOutcome ? (
          <SuccessPanel title={`Decision saved: ${decidedLabel}`} next={decidedNext[decidedOutcome]}
            actions={<>
              {decidedOutcome === 'returned' && editable && <Button size="lg" onClick={() => setNotice(null)}>Enter corrected readings</Button>}
              <ButtonLink to="/qc" variant={decidedOutcome === 'returned' ? 'secondary' : 'primary'} size="lg">Next truck in the queue</ButtonLink>
              <ButtonLink to="/home" variant="ghost">Back to Home</ButtonLink>
            </>}>The Gate and Head Office can see the decision on the entry.</SuccessPanel>
        ) : notice === 'submitted' && awaitingDecision ? (
          <SuccessPanel title="Readings submitted to Gate" next="Make the QC decision for this truck."
            actions={<>
              <Button size="lg" onClick={() => setNotice(null)}>Make the QC decision now</Button>
              <ButtonLink to="/qc" variant="ghost">Back to queue</ButtonLink>
            </>}>The readings are locked and the Gate can see them.</SuccessPanel>
        ) : editable ? (
          <div>
            <StepIndicator steps={STEPS} current={step} />
            {restoreDraft && <Alert tone="info" title="Saved QC draft found" className="mb-5">
              <p>Restore the unfinished readings and notes saved for this truck?</p>
              <div className="mt-2 flex gap-2">
                <Button size="sm" onClick={() => {
                  setVals(restoreDraft.vals);
                  setStep(restoreDraft.step);
                  setRestoreDraft(null);
                }}>Restore draft</Button>
                <Button size="sm" variant="secondary" onClick={() => {
                  if (draftKey) removeWorkflowDraft(draftKey);
                  setRestoreDraft(null);
                }}>Discard draft</Button>
              </div>
            </Alert>}
            {notice === 'draft' && <Alert tone="success" title="Draft saved" className="mb-5">The Gate will not see these readings until you submit.</Alert>}
            <SafeForm onSubmit={onSubmit} noValidate>
              {step === 0 && (
                <StepPanel title={isResubmission ? `Corrected readings — revision ${revNo}` : 'Sample readings'} hint={dmMoisture || dmImpurity ? 'Read from DataMan.' : 'Up to 2 decimals.'}>
                  {(dmMoisture || dmImpurity) && <FromDataMan>Readings from DataMan{dm?.lab?.docId ? ` lab test ${dm.lab.docId}` : ' GRN deductions'} ({[reading(dm, 'moisture')?.source, reading(dm, 'impurity')?.source].filter(Boolean).join(', ')}). Nothing to type.</FromDataMan>}
                  {dmWaiting && <Alert tone="info" title="Waiting for DataMan">The lab readings for this truck are not in DataMan yet. This page checks every 15 seconds and fills them in by itself. Nothing to type.<div className="mt-2"><Button size="sm" variant="secondary" type="button" onClick={onSaved}>Check DataMan now</Button> <Button size="sm" variant="ghost" type="button" onClick={() => setManual(true)}>DataMan doesn't have it — enter manually</Button></div></Alert>}
                  {manual && (!dmMoisture || !dmImpurity) && <Alert tone="info" title="Manual override">DataMan had no lab readings for this truck. Your name is saved with the values in the history.</Alert>}
                  <div className="grid gap-5 sm:grid-cols-2">
                    <DecimalUnitField label="Moisture (%)" required unit="%" placeholder="0.00" value={vals.moisture} onChange={set('moisture')} error={errors.moisture}
                      autoFocus={!dmMoisture} className="h-14 text-[22px]" {...dmLock('moisture')} />
                    <DecimalUnitField label="Impurity (%)" required unit="%" placeholder="0.00" value={vals.impurity} onChange={set('impurity')} error={errors.impurity}
                      className="h-14 text-[22px]" {...dmLock('impurity')} />
                  </div>
                  <Note>The field list and test method are pending KPMPL confirmation.</Note>
                  {lab?.status === 'unavailable' && <Note>DataMan lab records are temporarily unavailable.</Note>}
                  {matchedTest && <Note>DataMan lab test {matchedTest.docId}{matchedTest.method ? ` · Method ${matchedTest.method}` : ''}{matchedTest.weighmentDocId ? ` · Weighment ${matchedTest.weighmentDocId}` : ''}.</Note>}
                  {lab && lab.records.length > 1 && <Note>Multiple DataMan lab tests are linked to this gate entry. No single lab record was selected.</Note>}
                </StepPanel>
              )}
              {step === 1 && (
                <StepPanel title="Anything to note?" hint="Wet bales, plastic, mixed grades, anything the Gate should know.">
                  {prefillRemark && <Note>Remarks were filled from DataMan lab test {matchedTest?.docId}.</Note>}
                  <QuickReasons label="Tap a remark (optional)" options={[...(sourceRemark && sourceRemark.length <= 1000 ? [sourceRemark] : []), 'Sample looks normal.', 'Wet bales seen.', 'Plastic / foreign material seen.']} onPick={(t) => setVals((v) => ({ ...v, remarks: t }))} />
                  <TextAreaField label="Remarks" rows={3} maxLength={1000} value={vals.remarks} onChange={set('remarks')} error={errors.remarks} autoFocus={!isResubmission} />
                  {isResubmission && <QuickReasons options={['Second sample taken; readings updated.', 'First reading entered wrongly.', 'Readings updated from the DataMan lab test.']} onPick={(t) => setVals((v) => ({ ...v, revisionReason: t }))} />}
                  {isResubmission && <TextAreaField label="Reason for revision" required rows={2} maxLength={500} value={vals.revisionReason} onChange={set('revisionReason')}
                    error={errors.revisionReason} hint="The earlier version stays in history." autoFocus />}
                </StepPanel>
              )}
              {step === 2 && (
                <StepPanel title="Check and confirm" hint={can(user, 'qc.decide')
                  ? 'Once submitted, the readings are locked and you make the QC decision on this screen.'
                  : 'Once submitted, the readings are locked and the QC Reviewer / Manager records the decision.'}>
                  <SummaryList rows={[
                    { label: 'Truck', value: <NumberPlate value={visit.vehicleNumber} /> },
                    { label: 'Moisture', value: <span className="font-mono text-[20px]">{vals.moisture} %</span> },
                    { label: 'Impurity', value: <span className="font-mono text-[20px]">{vals.impurity} %</span> },
                    { label: 'Remarks', value: vals.remarks },
                    ...(isResubmission ? [{ label: 'Reason for revision', value: vals.revisionReason }] : []),
                  ]} />
                  <NoDeductionNotice />
                </StepPanel>
              )}
              <WizardFooter onBack={step > 0 ? () => setStep((x) => x - 1) : undefined} nextSubmits busy={busy === 'submit'}
                nextLabel={step < 2 ? 'Next' : 'Submit to Gate'}
                extra={<Button variant="ghost" loading={busy === 'draft'} disabled={!!busy} onClick={() => send('draft')}>{busy === 'draft' ? 'Saving…' : 'Save draft'}</Button>} />
            </SafeForm>
          </div>
        ) : awaitingDecision && inspection?.revisions.some((item) => item.state === 'submitted') ? (
          <QcDecisionCard visit={visit} inspection={inspection} onDecided={(outcome) => { setNotice(`decided:${outcome}`); onSaved(); }} onReload={onSaved} />
        ) : awaitingDecision ? (
          <Alert tone="danger" title="Submitted readings could not be loaded">Refresh the inspection before recording a decision.</Alert>
        ) : (
          <Card title={visit.qcStatus === 'submitted' ? 'Inspection submitted' :
            ['accepted', 'accepted_with_deduction', 'rejected'].includes(visit.qcStatus) ? 'QC decision recorded' : 'QC readings not submitted'}>
            <p className="text-[17px] text-ink">
              {visit.qcStatus === 'submitted'
                ? 'Submitted readings are locked until the QC decision is recorded.'
                : ['accepted', 'accepted_with_deduction', 'rejected'].includes(visit.qcStatus)
                  ? <>Decision: <QcTag s={visit.qcStatus} />. The readings and decision are locked and kept in history.</>
                  : 'There are no submitted readings or final QC decision for this truck.'}
            </p>
            {['accepted', 'accepted_with_deduction', 'rejected'].includes(visit.qcStatus) &&
              <div className="mt-3"><NoDeductionNotice /></div>}
            <div className="mt-4"><ButtonLink to="/qc" variant="secondary">Back to queue</ButtonLink></div>
          </Card>
        )}

        <Card title="History">
          {inspection && (inspection.revisions.length || inspection.reviews.length)
            ? <QcHistory inspection={inspection} />
            : <p className="py-3 text-[16px] text-muted">No readings yet.</p>}
        </Card>
      </div>

      <UnsavedChangesGuard when={editable && dirty && !busy && !notice} message="Your QC readings have not been saved and will be lost." />
    </div>
  );
}

function percentageHundredths(value: string): bigint {
  const [whole = '0', fraction = ''] = value.split('.');
  return BigInt(whole) * 100n + BigInt(fraction.padEnd(2, '0'));
}

/**
 * The truck as DataMan holds it, for the QC Operator and the QC Reviewer (read-only reference).
 * Weights come from the weighbridge slip (tonnes x 1000 = kg), challan and GRN No. from the GRN
 * (PChallan.PtyChNo / V_No). Shown only when DataMan has this gate entry.
 */
function DataManTruckFacts({ visit }: { visit: ReceivingVisit }) {
  if (visit.dataMan?.status !== 'available') return null;
  const dm = prefillOf(visit);
  const later = 'Not in DataMan yet';
  const kgText = (x: string | null | undefined) => (x ? `${formatDecimal(x)} kg` : later);
  const net = deriveNet(visit.grossWeight, visit.tareWeight) ?? dm?.weighment?.net ?? null;
  return (
    <Card title="Truck in DataMan" subtitle="Read from DataMan. Nothing to type.">
      <dl className={kvGrid}>
        <ReadOnlyItem label="Supplier" value={visit.supplierDisplayName || later} />
        <ReadOnlyItem label="Material" value={visit.materialDisplayName || later} />
        <ReadOnlyItem label="Loaded weight" value={kgText(visit.grossWeight?.value)} mono={!!visit.grossWeight} />
        <ReadOnlyItem label="Empty weight" value={kgText(visit.tareWeight?.value)} mono={!!visit.tareWeight} />
        <ReadOnlyItem label="Net weight" value={net ? `${formatDecimal(net)} kg` : later} mono={!!net} />
        <ReadOnlyItem label="Challan No." value={visit.challanRef || later} mono={!!visit.challanRef} />
        <ReadOnlyItem label="GRN No." value={visit.officialGrnRef || dm?.grn || later} mono={!!(visit.officialGrnRef || dm?.grn)} />
      </dl>
      {dm?.grnImpurity && <Note className="mt-3">Weight deducted on the DataMan GRN (PChallanDetail.Impurity): <span className="font-mono">{dm.grnImpurity} {dm.grnImpurityUnit ?? 'MT'}</span>. This is a weight, not a percentage.</Note>}
      {!!dm?.deductions?.length && <Note className="mt-3">DataMan GRN deductions: {dm.deductions.map((d) => `${d.name ?? d.code} found ${Number(d.foundPer ?? 0)}%, allowed ${Number(d.allowedPer ?? 0)}%, deducted ${d.deductedQty ?? '—'} ${dm.grnImpurityUnit ?? 'MT'}`).join('; ')}.</Note>}
    </Card>
  );
}
