import { useState } from 'react';
import { Ban, CircleCheck, CircleMinus, RotateCcw, type LucideIcon } from 'lucide-react';
import { useAuth } from '../../auth/AuthContext';
import { api } from '../../api';
import { useWrite } from '../../hooks/useWrite';
import type { QcDecisionOutcome, QcInspection, ReceivingVisit } from '../../domain/types';
import { TextAreaField } from '../../components/ui/Field';
import { WriteError } from '../../components/ui/WriteError';
import { SafeForm } from '../../components/ui/SafeForm';
import { StepIndicator, StepPanel, SummaryList, WizardFooter } from '../../components/ui/Wizard';
import { NumberPlate } from '../../components/truck/TruckCard';
import { cn } from '../../components/ui/cn';
import { NoDeductionNotice } from './QcReadings';
import { isAboveLimit, limitFor, useQcLimits } from './qcLimits';
import { FromDataMan, QuickReasons, labReasonLines, prefillOf, reading } from '../dataman/DataManBits';

/**
 * Final QC decision (D-03, decided 2026-11-03): the QC Operator who submitted the readings
 * records the outcome. Four clear choices, a reason where the API needs one, then confirm.
 */
const decisionOutcomes: { key: QcDecisionOutcome; label: string; icon: LucideIcon; tone: string; reasonRequired: boolean; help: string }[] = [
  { key: 'accepted', label: 'Accept', icon: CircleCheck, tone: 'border-done-line hover:border-done text-done', reasonRequired: false, help: 'Readings are fine. Accept the load as recorded.' },
  { key: 'accepted_with_deduction', label: 'Accept with deduction', icon: CircleMinus, tone: 'border-wait-line hover:border-wait text-wait', reasonRequired: true, help: 'Accept, but note why a deduction applies. No amount is calculated here.' },
  { key: 'returned', label: 'Re-check readings', icon: RotateCcw, tone: 'border-action-line hover:border-action text-action', reasonRequired: true, help: 'Open the readings again for a second sample. The current version stays in history.' },
  { key: 'rejected', label: 'Reject', icon: Ban, tone: 'border-problem-line hover:border-problem text-problem', reasonRequired: true, help: 'Reject the load. Handling of rejected loads is pending KPMPL confirmation.' },
];

export function QcDecisionCard({ visit, inspection, onDecided, onReload }: { visit: ReceivingVisit; inspection: QcInspection | null; onDecided: (outcome: QcDecisionOutcome) => void; onReload: () => void }) {
  const plantHead = useAuth().user?.roles.includes("plant_head");
  const [step, setStep] = useState(0);
  const [pick, setPick] = useState<QcDecisionOutcome | null>(null);
  const [reason, setReason] = useState('');
  const [err, setErr] = useState<string | undefined>();
  const w = useWrite();
  const meta = decisionOutcomes.find((o) => o.key === pick);

  const submitted = inspection?.revisions.filter((item) => item.state === 'submitted').at(-1);
  const limits = useQcLimits();
  const anyAbove = !!submitted?.measurements.some((m) => isAboveLimit(m.code, m.value, limits));
  const needsReason = meta?.reasonRequired || (anyAbove && pick === 'accepted');
  // Zero typing: DataMan's lab approval suggests the decision and the reason lines are built
  // from the DataMan lab test, so the reviewer only taps.
  const dm = prefillOf(visit);
  const status = (dm?.lab?.approvalStatus ?? '').trim().toLowerCase();
  const suggested: QcDecisionOutcome | null = reading(dm, 'deduction') ? 'accepted_with_deduction'
    : /reject/.test(status) ? 'rejected'
    : /approv|accept|^a$|^y$|^1$/.test(status) ? 'accepted' : null;
  const lines = labReasonLines(dm);
  const defaultReason = (o: QcDecisionOutcome) => (o === 'accepted' ? (dm?.lab ? `Accepted as per DataMan lab test ${dm.lab.docId}.` : '') : lines[0] ?? '');

  function next() {
    if (step === 1) {
      if (needsReason && (reason.trim().length < 10 || reason.trim().length > 500)) { setErr('Enter a reason of 10 to 500 characters.'); return; }
      setStep(2);
    }
  }
  async function confirm() {
    if (!pick || !meta || !submitted) { setStep(0); return; }
    const r = await w.run(`decide-${visit.id}`, (k) => api.decideQc(visit.id, { outcome: pick, reason }, { idempotencyKey: k, expectedVersion: visit.version }));
    if (r.ok) onDecided(pick);
    else if (r.error?.code === 'VALIDATION_FAILED') { setErr(r.error.fields.reason ?? r.error.message); setStep(1); }
  }

  return (
    <section aria-labelledby="qc-decision-h">
      <h2 id="qc-decision-h" className="mb-4 text-[24px] font-semibold text-ink">QC decision</h2>
      <StepIndicator steps={['Choose', 'Reason', 'Check and confirm']} current={step} />
      <WriteError error={w.error?.code === 'VALIDATION_FAILED' ? null : w.error} onReload={onReload} className="mb-5" />
      {step === 0 && (
        <StepPanel title="What is your decision?" hint="Readings are submitted. Choose one.">
          {submitted && <SummaryList rows={submitted.measurements.map((reading) => {
            const max = limitFor(reading.code, limits);
            const above = isAboveLimit(reading.code, reading.value, limits);
            return {
              label: reading.code === 'moisture' ? 'Moisture' : reading.code === 'impurity' ? 'Impurity' : reading.code,
              value: (
                <span className={above ? 'font-semibold text-problem' : 'text-done'}>
                  {[reading.value, reading.unit === 'percent' ? '%' : reading.unit].filter(Boolean).join(' ')}
                  {max !== null && <span className="ml-2 text-[15px] font-normal text-muted">limit {max}% · {above ? 'above limit' : 'within limit'}</span>}
                </span>
              ),
            };
          })} />}
          {anyAbove && <p id="above-limit-rule" className="mb-3 text-[15px] text-problem">This load is above the limit. Plant Head must accept it.</p>}
          <div className="grid gap-3 sm:grid-cols-2">
            {decisionOutcomes.map((o) => {
              const Icon = o.icon;
              return (
                <button key={o.key} type="button" disabled={anyAbove && !plantHead && o.key.startsWith('accepted')}
                  aria-describedby={anyAbove && !plantHead && o.key.startsWith('accepted') ? 'above-limit-rule' : undefined} onClick={() => { setPick(o.key); setReason(defaultReason(o.key)); setErr(undefined); w.setError(null); setStep(1); }}
                  className={cn('flex min-h-[96px] items-start gap-4 rounded-xl border-2 bg-surface p-4 text-left transition hover:shadow-md', o.tone, pick === o.key && 'ring-2 ring-brand-600')}>
                  <Icon aria-hidden size={30} strokeWidth={1.75} className="mt-0.5 shrink-0" />
                  <span className="flex flex-col gap-1">
                    <span className="text-[19px] font-semibold text-ink">{o.label}{suggested === o.key && <span className="ml-2 rounded-full bg-done-bg px-2 py-0.5 text-[13px] font-medium text-ink">DataMan suggests</span>}</span>
                    <span className="text-[15px] text-muted">{o.help}</span>
                  </span>
                </button>
              );
            })}
          </div>
          <NoDeductionNotice />
        </StepPanel>
      )}
      {step > 0 && meta && (
        <SafeForm onSubmit={() => (step === 1 ? next() : void confirm())} noValidate>
          {step === 1 ? (
            <StepPanel title={meta.label} hint={meta.help}>
              {reason && <FromDataMan>{pick === 'accepted' ? 'Remark' : 'Reason'} filled from DataMan. Tap another line below to change it.</FromDataMan>}
              <QuickReasons options={[...lines, ...(pick === 'returned' ? ['Sample not representative; take a second sample.', 'Readings look wrong; check the DataMan lab test.'] : pick === 'rejected' ? ['Load does not meet the material specification.'] : pick === 'accepted' ? (anyAbove ? [] : ['Readings within limits.']) : ['Deduction as per mill policy for the readings above.'])]} onPick={(t) => { setReason(t); setErr(undefined); }} />
              <TextAreaField label={pick === 'accepted' ? 'Remarks' : 'Reason'} required={needsReason} rows={3} maxLength={1000} autoFocus
                value={reason} onChange={(e) => { setReason(e.target.value); setErr(undefined); }} error={err}
                hint={needsReason ? '10 to 500 characters.' : 'Optional.'} />
            </StepPanel>
          ) : (
            <StepPanel title="Check and confirm">
              <SummaryList rows={[
                { label: 'Truck', value: <NumberPlate value={visit.vehicleNumber} /> },
                { label: 'Decision', value: meta.label },
                { label: pick === 'accepted' ? 'Remarks' : 'Reason', value: reason },
              ]} />
            </StepPanel>
          )}
          <WizardFooter onBack={() => setStep((s) => s - 1)} nextSubmits busy={!!w.busy}
            nextLabel={step === 1 ? 'Next' : `Save decision: ${meta.label}`} />
        </SafeForm>
      )}
    </section>
  );
}
