import { historyLabel } from '../../lib/historyLabels';
import { useEffect, useId, useMemo, useRef, useState, type FormEvent } from 'react';
import { SafeForm } from '../../components/ui/SafeForm';
import { Link } from 'react-router-dom';
import { useAuth } from '../../auth/AuthContext';
import { canOverrideOpenPlate } from '../../auth/permissions';
import { UnsavedChangesGuard } from '../../components/ui/UnsavedChangesGuard';
import { api, ApiError, describeError, toApiError } from '../../api';
import { useAsync } from '../../hooks/useAsync';
import { parseDecimalInput } from '../../domain/decimal';
import type { CreateReceivingVisitInput, ReceivingVisit } from '../../domain/types';
import { formatDecimal } from '../../domain/decimal';
import { formatDateTime, newIdempotencyKey } from '../../lib/format';
import { readWorkflowDraft, removeWorkflowDraft, workflowDraftKey, writeWorkflowDraft } from '../../lib/workflowDrafts';
import { config } from '../../config';
import { Button, ButtonLink } from '../../components/ui/Button';
import { DecimalUnitField, TextAreaField, TextField } from '../../components/ui/Field';
import { PageHeader } from '../../components/ui/Layout';
import { Alert, Note } from '../../components/ui/States';
import { StepIndicator, StepPanel, SuccessPanel, SummaryList, WizardFooter } from '../../components/ui/Wizard';
import { NumberPlate } from '../../components/truck/TruckCard';
import type { DataManGateEntry, DataManPrefillData } from '../../domain/types';
import { DM_BADGE, FromDataMan, QuickReasons, istInputFromIso, useAutoRefresh } from '../dataman/DataManBits';
import { PLATE_FORMAT_HINT, isIndianPlate, normalizePlate } from '../../domain/plate';

interface FormValues {
  officialGateEntryRef: string;
  arrivedAt: string;
  vehicleNumber: string;
  supplierDisplayName: string;
  materialDisplayName: string;
  challanRef: string;
  poRef: string;
  gross: string;
  notes: string;
}
const empty: FormValues = {
  officialGateEntryRef: '', arrivedAt: '', vehicleNumber: '', supplierDisplayName: '',
  materialDisplayName: '', challanRef: '', poRef: '', gross: '', notes: '',
};
type Errors = Partial<Record<keyof FormValues, string>>;
interface ReceivingDraft {
  values: FormValues;
  step: number;
  locked: Partial<Record<keyof FormValues, boolean>>;
  manual: (keyof FormValues)[];
  manualReason: string;
  manualEntry: boolean;
  supplierIsCode: boolean;
}

/** Client-side guidance only; the backend re-validates everything. */
function validate(v: FormValues): { errors: Errors; payload?: CreateReceivingVisitInput } {
  const e: Errors = {};
  if (!v.officialGateEntryRef) e.officialGateEntryRef = 'Enter the Gate Entry No. from DataMan.';
  else if (v.officialGateEntryRef !== v.officialGateEntryRef.trim()) e.officialGateEntryRef = 'Remove the space at the start or end.';
  if (!v.vehicleNumber.trim()) e.vehicleNumber = 'Enter the vehicle number.';
  if (!v.supplierDisplayName.trim()) e.supplierDisplayName = 'Enter the supplier.';
  if (!v.materialDisplayName.trim()) e.materialDisplayName = 'Enter the material.';
  const g = parseDecimalInput(v.gross, { maxDecimals: 3, label: 'loaded truck weight', max: 100000 });
  if (!g.ok) e.gross = g.message;
  if (v.arrivedAt && new Date(v.arrivedAt).getTime() > Date.now() + 10 * 60000) {
    e.arrivedAt = 'Arrival time cannot be more than 10 minutes in the future.';
  }
  if (Object.keys(e).length || !g.ok) return { errors: e };
  return {
    errors: {},
    payload: {
      officialGateEntryRef: v.officialGateEntryRef, // exact string: zeros/suffixes preserved
      vehicleNumber: normalizePlate(v.vehicleNumber),
      supplierDisplayName: v.supplierDisplayName.trim(),
      materialDisplayName: v.materialDisplayName.trim(),
      challanRef: v.challanRef.trim() || undefined,
      poRef: v.poRef.trim() || undefined,
      arrivedAt: v.arrivedAt ? new Date(v.arrivedAt).toISOString() : undefined,
      grossWeight: { value: g.value, unit: 'kg' },
      notes: v.notes.trim() || undefined,
    },
  };
}

const fieldOrder: (keyof FormValues)[] = ['officialGateEntryRef', 'arrivedAt', 'vehicleNumber', 'supplierDisplayName', 'materialDisplayName', 'challanRef', 'poRef', 'gross', 'notes'];

const STEPS = ['Truck', 'Load', 'Weight', 'Check and confirm'];
const GATE_PREFILL_TIMEOUT_MS = 12_000;
const stepFields: (keyof FormValues)[][] = [
  ['officialGateEntryRef', 'vehicleNumber', 'arrivedAt'],
  ['supplierDisplayName', 'materialDisplayName', 'challanRef', 'poRef'],
  ['gross', 'notes'],
  [],
];
const stepOf = (k: keyof FormValues) => Math.max(0, stepFields.findIndex((f) => f.includes(k)));

/** New truck at the Gate — one step per screen, then Check and confirm. Same API call and idempotency key. */
export function NewReceivingPage() {
  const [values, setValues] = useState<FormValues>(empty);
  const [errors, setErrors] = useState<Errors>({});
  const [step, setStep] = useState(0);
  const [submitting, setSubmitting] = useState(false);
  const [serverError, setServerError] = useState<ApiError | null>(null);
  const [saved, setSaved] = useState<ReceivingVisit | null>(null);
  const idemKey = useRef(newIdempotencyKey());
  const { user } = useAuth();
  const draftKey = user ? workflowDraftKey(user.id, 'receiving') : null;
  const [restoreDraft, setRestoreDraft] = useState<ReceivingDraft | null>(null);
  const [draftReady, setDraftReady] = useState(false);
  useEffect(() => {
    if (!draftKey) return;
    const stored = readWorkflowDraft<ReceivingDraft>(draftKey);
    if (stored && stored.values && Number.isInteger(stored.step) && stored.step >= 0 && stored.step < STEPS.length) {
      setRestoreDraft(stored);
    }
    setDraftReady(true);
  }, [draftKey]);

  const ref = useAsync(() => api.getReferenceData(), []);
  // Zero typing: the truck is picked from DataMan and every field is filled from it.
  const dmList = useAsync(async () => (api.listDataManGateEntries ? api.listDataManGateEntries() : null), []);
  useAutoRefresh(dmList.reload);
  const [locked, setLocked] = useState<Partial<Record<keyof FormValues, boolean>>>({});
  const [picking, setPicking] = useState<string | null>(null);
  const [pickError, setPickError] = useState<string | null>(null);
  const [failedEntry, setFailedEntry] = useState<DataManGateEntry | null>(null);
  const [manualEntry, setManualEntry] = useState(false);
  const dmLive = dmList.state.status !== 'error' && Array.isArray(dmList.state.data);
  // Once a truck is picked from DataMan every field is read-only. A value DataMan does not
  // have yet shows "Waiting for DataMan" and the screen re-reads DataMan on its own.
  const picked = dmLive && !!locked.officialGateEntryRef;
  // Manual override: only when DataMan does not have a value (or has only the party code).
  // The operator must tap a reason; it is saved in the remarks with the fields overridden.
  const [manual, setManual] = useState<Set<keyof FormValues>>(new Set());
  const manualRef = useRef(manual); manualRef.current = manual;
  const [manualReason, setManualReason] = useState('');
  // S7-1: a supervisor may allow a second open visit for the same plate, with a reason.
  const [plateOverride, setPlateOverride] = useState('');
  // Round 10 R10-1: a supervisor may accept a vehicle number that is not in Indian format, with a reason.
  const [plateFormatAsked, setPlateFormatAsked] = useState(false);
  const [plateFormatReason, setPlateFormatReason] = useState('');
  const [plateFormatError, setPlateFormatError] = useState<string | undefined>();
  const [supplierIsCode, setSupplierIsCode] = useState(false);
  const overrideKeys = (keys: (keyof FormValues)[]) => { setManual((m) => new Set([...m, ...keys])); setPickError(null); };
  // Optional values never wait: DataMan may never hold them (a challan arrives with the GRN,
  // the remark is often blank). They show "Not in DataMan yet" and never block a step.
  const optionalKeys: (keyof FormValues)[] = ['arrivedAt', 'challanRef', 'poRef'];
  const lockProps = (k: keyof FormValues) => {
    if (manual.has(k)) return { hint: 'Manual override — DataMan did not have this.' };
    // Remarks: read-only when DataMan has a gate remark (GateInOut.Remark); otherwise optional and typed only if needed.
    if (k === 'notes') return locked.notes ? { readOnly: true, badge: DM_BADGE } : {};
    if (!(picked || locked[k])) return {};
    return { readOnly: true, badge: DM_BADGE, ...(values[k] ? {} : { placeholder: optionalKeys.includes(k) ? 'Not in DataMan yet (optional)' : 'Waiting for DataMan…' }) };
  };
  const waitingFor = picked ? (['vehicleNumber', 'supplierDisplayName', 'materialDisplayName', 'gross'] as const).filter((k) => !values[k]) : [];

  async function pick(entry: DataManGateEntry, silent = false) {
    if (!api.getGatePrefill) return;
    let timeout: number | undefined;
    if (!silent) {
      setPicking(entry.docId);
      setPickError(null);
      setFailedEntry(null);
      setManualEntry(false);
      setValues(empty);
      setLocked({});
      setManual(new Set());
      setManualReason('');
    }
    try {
      const d: DataManPrefillData = await Promise.race([
        api.getGatePrefill(entry.docId),
        new Promise<never>((_, reject) => {
          timeout = window.setTimeout(
            () => reject(new Error('DataMan did not respond within 12 seconds.')),
            GATE_PREFILL_TIMEOUT_MS,
          );
        }),
      ]);
      const next: FormValues = {
        officialGateEntryRef: d.entry.docId,
        arrivedAt: istInputFromIso(d.entry.arrivedAt),
        vehicleNumber: d.entry.vehicle,
        supplierDisplayName: d.entry.supplier || d.entry.partyCode,
        materialDisplayName: d.material ?? '',
        challanRef: d.challan?.challan ?? '',
        poRef: d.purchaseOrder ?? '',
        gross: d.weighment?.gross ?? '',
        notes: d.entry.remark ?? '',
      };
      const lock: Partial<Record<keyof FormValues, boolean>> = {};
      for (const k of Object.keys(next) as (keyof FormValues)[]) if (next[k]) lock[k] = true;
      setSupplierIsCode(!!d.entry.partyCode && (d.entry.supplier || d.entry.partyCode) === d.entry.partyCode);
      // A value typed under manual override is kept until DataMan has its own.
      setValues((prev) => {
        const merged = { ...next };
        for (const k of manualRef.current) if (prev[k] && (!next[k] || (k === 'supplierDisplayName' && next[k] === d.entry.partyCode))) merged[k] = prev[k];
        // A remark typed for this truck stays while DataMan has none (the 15 s re-read must not wipe it).
        if (!next.notes && prev.notes && prev.officialGateEntryRef === next.officialGateEntryRef) merged.notes = prev.notes;
        return merged;
      });
      setLocked(lock); setErrors({});
      if (!silent) setFailedEntry(null);
    } catch (err) {
      if (!silent) {
        setFailedEntry(entry);
        setPickError(err instanceof Error && err.message === 'DataMan did not respond within 12 seconds.'
          ? err.message
          : describeError(toApiError(err)).body);
      }
    } finally {
      if (timeout !== undefined) window.clearTimeout(timeout);
      setPicking(null);
    }
  }

  function continueWithManualEntry() {
    if (!failedEntry) return;
    setValues({ ...empty, officialGateEntryRef: failedEntry.docId });
    setLocked({});
    setManual(new Set());
    setManualReason('');
    setManualEntry(true);
    setPickError(null);
  }

  // Re-read DataMan every 15 s while the weighbridge slip / item is not in DataMan yet.
  useEffect(() => {
    if (!picked || waitingFor.length === 0 || saved) return;
    const id = values.officialGateEntryRef;
    const t = window.setInterval(() => { void pick({ docId: id } as DataManGateEntry, true); }, 15000);
    return () => window.clearInterval(t);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [picked, waitingFor.length, values.officialGateEntryRef, saved]);

  const unapproved = picked && ref.state.status === 'success'
    ? ([['Supplier', values.supplierDisplayName, ref.state.data.suppliers],
        ['Material', values.materialDisplayName, ref.state.data.materials]] as const)
      .filter(([, value, names]) => value && !names.some(name => normalizeMaster(name) === normalizeMaster(value)))
    : [];
  const unapprovedSupplier = unapproved.some(([label]) => label === 'Supplier');

  const dirty = useMemo(() => !saved && !picking && JSON.stringify(values) !== JSON.stringify(empty), [values, saved, picking]);
  useEffect(() => {
    if (!draftKey || !draftReady || restoreDraft || saved || picking) return;
    if (JSON.stringify(values) === JSON.stringify(empty) && step === 0 && manual.size === 0) return;
    writeWorkflowDraft(draftKey, { values, step, locked, manual: [...manual], manualReason, manualEntry, supplierIsCode } satisfies ReceivingDraft);
  }, [draftKey, draftReady, restoreDraft, saved, picking, values, step, locked, manual, manualReason, manualEntry, supplierIsCode]);

  function applyDraft(draft: ReceivingDraft) {
    setValues(draft.values);
    setStep(draft.step);
    setLocked(draft.locked);
    setManual(new Set(draft.manual));
    setManualReason(draft.manualReason);
    setManualEntry(draft.manualEntry);
    setSupplierIsCode(draft.supplierIsCode);
    setRestoreDraft(null);
  }
  useEffect(() => {
    const h = (e: BeforeUnloadEvent) => { if (dirty) e.preventDefault(); };
    window.addEventListener('beforeunload', h);
    return () => window.removeEventListener('beforeunload', h);
  }, [dirty]);

  const set = (k: keyof FormValues) => (e: { target: { value: string } }) => {
    setValues((v) => ({ ...v, [k]: e.target.value }));
    if (errors[k]) setErrors((x) => ({ ...x, [k]: undefined }));
  };

  /** U10: show a field's own error as soon as the user leaves it (not only on Next). */
  const blur = (k: keyof FormValues) => () => {
    if (!values[k]) return;
    const { errors: e } = validate(values);
    setErrors((x) => ({ ...x, [k]: e[k] }));
  };

  /** Validate only this step's fields before moving on. */
  async function next() {
    if (step === 0 && dmLive && !manualEntry && !locked.officialGateEntryRef) { setPickError('Tap the truck in the DataMan list first.'); return; }
    if (manual.size > 0 && manualReason.trim().length < 10 && step <= 2 && (step > 0 || manual.has('vehicleNumber'))) { setErrors({ notes: 'Give the reason DataMan was overridden (at least 10 characters).' }); return; }
    // U12 / V-4: a manual (non-DataMan) entry picks supplier and material from the list.
    if (step === 1 && !picked && ref.state.status === 'success') {
      const known = (list: string[], v: string) => list.some((x) => normalizeMaster(x) === normalizeMaster(v));
      const e: Errors = {};
      if (values.supplierDisplayName.trim() && !known(ref.state.data.suppliers, values.supplierDisplayName)) e.supplierDisplayName = 'Pick the supplier from the list. A new supplier must first be added by Admin.';
      if (values.materialDisplayName.trim() && !known(ref.state.data.materials, values.materialDisplayName)) e.materialDisplayName = 'Pick the material from the list. A new material must first be added by Admin.';
      if (Object.keys(e).length) { setErrors(e); return; }
    }
    // V-4: a truck that is not in DataMan needs a reason for the manual entry.
    if (step === 2 && !picked && values.notes.trim().length < 10) { setErrors({ notes: 'This truck is not in DataMan. Enter the reason for a manual entry (at least 10 characters).' }); return; }
    if (step === 1 && picked && !values.supplierDisplayName) { setErrors({ supplierDisplayName: 'Enter the supplier before continuing.' }); return; }
    if (step === 1 && picked && !values.materialDisplayName) { setErrors({ materialDisplayName: 'DataMan has no material for this truck yet. It fills in by itself once the weighbridge slip is saved in DataMan.' }); return; }
    if (step === 2 && picked && !values.gross) { setErrors({ gross: 'DataMan has no loaded weight for this truck yet. It fills in by itself once the weighbridge slip is saved in DataMan.' }); return; }
    const { errors: e } = validate(values);
    const mine: Errors = {};
    for (const k of stepFields[step] ?? []) if (e[k]) mine[k] = e[k];
    setErrors(mine);
    if (Object.keys(mine).length) return;
    if (step === 0 && !isIndianPlate(values.vehicleNumber) && (!picked || manual.has('vehicleNumber'))) {
      if (!plateFormatAsked) {
        setErrors({ vehicleNumber: PLATE_FORMAT_HINT });
        return;
      }
      const length = plateFormatReason.trim().length;
      if (length < 10 || length > 300) {
        setPlateFormatError('Enter a reason of 10 to 300 characters.');
        return;
      }
    }
    if (step === 0 && !locked.officialGateEntryRef && api.listVisits) {
      setSubmitting(true);
      setServerError(null);
      try {
        const found = await api.listVisits({ gateEntryNo: values.officialGateEntryRef.trim(), pageSize: 1 });
        const existing = found.data[0];
        if (existing) {
          setServerError(new ApiError('DUPLICATE_GATE_ENTRY', 'This gate entry is already in the register.', 409, {}, undefined, { existingId: existing.id }));
          return;
        }
      } catch (error) {
        setServerError(toApiError(error));
        return;
      } finally {
        setSubmitting(false);
      }
    }
    setStep((s) => s + 1);
    window.scrollTo({ top: 0 });
  }

  async function onSubmit(ev?: FormEvent) {
    ev?.preventDefault();
    if (submitting) return;
    if (step < STEPS.length - 1) { await next(); return; } // duplicate-click protection
    setServerError(null);
    const fieldName: Record<string, string> = { vehicleNumber: 'Vehicle No.', supplierDisplayName: 'Supplier', materialDisplayName: 'Material', challanRef: 'Challan No.', poRef: 'PO No.', gross: 'Loaded weight' };
    const withNote = manual.size > 0
      ? { ...values, notes: `${values.notes ? `${values.notes}\n` : ''}[Manual override: ${[...manual].map((k) => fieldName[k] ?? k).join(', ')} — ${manualReason.trim()}]`.slice(0, 500) }
      : values;
    const { errors: e, payload: basePayload } = validate(withNote);
    let payload = basePayload;
    if (payload && manual.has('vehicleNumber')) payload = { ...payload, vehicleOverrideReason: manualReason.trim() };
    if (payload && manual.has('supplierDisplayName')) payload = { ...payload, supplierOverrideReason: manualReason.trim() };
    if (payload && serverError?.code === 'VEHICLE_ALREADY_INSIDE' && plateOverride.trim()) {
      if (plateOverride.trim().length < 10) { setServerError(serverError); setErrors({ vehicleNumber: 'Give the reason for a second entry (at least 10 characters).' }); return; }
      payload = { ...payload, duplicateOverrideReason: plateOverride.trim() };
    }
    if (payload && !isIndianPlate(values.vehicleNumber) && (!picked || manual.has('vehicleNumber'))) {
      const length = plateFormatReason.trim().length;
      if (!plateFormatAsked || length < 10 || length > 300) {
        setErrors({ vehicleNumber: PLATE_FORMAT_HINT });
        setStep(0);
        return;
      }
      payload = { ...payload, plateFormatOverrideReason: plateFormatReason.trim() };
    }
    setPlateFormatError(undefined);
    setErrors(e);
    if (!payload) { const first = fieldOrder.find((k) => e[k]); if (first) setStep(stepOf(first)); return; }
    setSubmitting(true);
    try {
      const v = await api.createVisit(payload, { idempotencyKey: idemKey.current });
      if (draftKey) removeWorkflowDraft(draftKey);
      setSaved(v);
      window.scrollTo({ top: 0 });
    } catch (err) {
      const apiErr = toApiError(err);
      setServerError(apiErr);
      if (apiErr.code === 'VALIDATION_FAILED' || apiErr.code === 'DUPLICATE_CANDIDATE') {
        const mapped: Errors = {};
        for (const [k, msg] of Object.entries(apiErr.fields)) mapped[(k === 'grossWeight' ? 'gross' : k) as keyof FormValues] = msg;
        if (apiErr.code === 'DUPLICATE_CANDIDATE') mapped.officialGateEntryRef = apiErr.message;
        setErrors(mapped);
        const first = fieldOrder.find((k) => mapped[k]);
        if (first) setStep(stepOf(first));
      }
      window.scrollTo({ top: 0 });
    } finally {
      setSubmitting(false);
    }
  }

  function startAnother() {
    if (draftKey) removeWorkflowDraft(draftKey);
    setValues(empty); setErrors({}); setServerError(null); setSaved(null); setStep(0); setLocked({});
    dmList.reload();
    idemKey.current = newIdempotencyKey();
    window.scrollTo({ top: 0 });
  }

  if (saved) return <SavedConfirmation visit={saved} onAnother={startAnother} />;
  const describe = serverError ? describeError(serverError) : null;

  return (
    <div className="mx-auto max-w-3xl">
      <PageHeader back="/home" title="New Receiving" crumbs={[{ label: 'Home', to: '/home' }, { label: 'New truck' }]}
        description={dmLive ? 'Pick the truck from DataMan. Everything is filled in for you.' : 'Make the gate entry in DataMan first, then copy its number here.'} />
      {restoreDraft && <Alert tone="info" title="Saved local draft found" className="mb-5">
        <p>Restore the unfinished New Receiving form from this browser?</p>
        <div className="mt-2 flex gap-2">
          <Button size="sm" onClick={() => applyDraft(restoreDraft)}>Restore draft</Button>
          <Button size="sm" variant="secondary" onClick={() => {
            if (draftKey) removeWorkflowDraft(draftKey);
            setRestoreDraft(null);
          }}>Discard draft</Button>
        </div>
      </Alert>}
      <UnsavedChangesGuard when={dirty && !submitting} message="The entries on this form have not been saved and will be lost." />
      <StepIndicator steps={STEPS} current={step} />
      <SafeForm onSubmit={onSubmit} noValidate>
        {serverError && serverError.code !== 'VALIDATION_FAILED' && describe && (
          <Alert tone="danger" title={describe.title} className="mb-5">
            <p>{describe.body}</p>
            {(serverError.code === 'DUPLICATE_GATE_ENTRY' || serverError.code === 'DUPLICATE_CANDIDATE') && typeof serverError.meta.existingId === 'string' && (
              <p className="mt-1"><Link to={`/receiving/${serverError.meta.existingId}`} className="underline">Open the existing entry</Link>{' '}to check it. If this is a new truck, check the Gate Entry No. in DataMan.</p>
            )}
            {serverError.code === 'VEHICLE_ALREADY_INSIDE' && typeof serverError.meta.existingId === 'string' && (
              <p className="mt-1"><Link to={`/receiving/${serverError.meta.existingId}`} className="underline">Open the earlier visit</Link>{' '}to review its gate records.</p>
            )}
            {serverError.code === 'VEHICLE_ALREADY_INSIDE' && serverError.meta.canOverride === true && canOverrideOpenPlate(user) && (
              <div className="mt-3">
                <TextAreaField label="Reason to allow a second entry (supervisor)" required value={plateOverride}
                  onChange={(e) => setPlateOverride(e.target.value)} error={errors.vehicleNumber} maxLength={300}
                  hint="At least 10 characters. Saved in the audit log. Then press Save and send to QC again." />
              </div>
            )}
            {serverError.code === 'NETWORK_UNAVAILABLE' && <p className="mt-1">Nothing was saved. Press Save and send to QC again to retry.</p>}
            {serverError.requestId && <p className="mt-1 text-[13px] opacity-80">Reference: {serverError.requestId}</p>}
          </Alert>
        )}
        {step === 0 && (
          <StepPanel title="Which truck?" hint={dmLive ? 'Pick a waste-paper truck from DataMan. Stores deliveries are listed in the Gate Register.' : 'Copy the Gate Entry No. exactly as DataMan shows it.'}>
            {dmList.state.status === 'error' && <Alert tone="warning" title="DataMan unavailable" className="mb-4">
              <p>Could not load DataMan gate entries. Retry, or enter the gate details manually below.</p>
              <Button size="sm" variant="secondary" className="mt-2" onClick={dmList.reload}>Retry DataMan</Button>
            </Alert>}
            {dmLive && ref.state.status !== 'loading' && (
              <DataManPicker entries={dmList.state.data ?? []} materials={ref.state.data?.materials ?? []}
                selected={values.officialGateEntryRef} picking={picking} onPick={pick} />
            )}
            {pickError && <Alert tone="danger">
              <p>{pickError}</p>
              <div className="mt-2 flex flex-wrap gap-2">
                <Button size="sm" variant="secondary" disabled={!!picking} onClick={() => failedEntry && void pick(failedEntry)}>Retry</Button>
                <Button size="sm" variant="ghost" onClick={continueWithManualEntry}>Continue with manual entry</Button>
              </div>
            </Alert>}
            {manualEntry && <Note>Enter the gate details manually. The server will still verify the gate entry.</Note>}
            {/* The vehicle number is required: while DataMan has none, the screen waits, re-reads
                DataMan, and still offers the manual override (a gate entry saved without one). */}
            {picked && !values.vehicleNumber && !manual.has('vehicleNumber') && (
              <DataManWait missing onCheck={() => pick({ docId: values.officialGateEntryRef } as DataManGateEntry)} busy={!!picking}
                message="DataMan has no vehicle number for this gate entry yet. The screen checks again every 15 seconds."
                onOverride={() => overrideKeys(['vehicleNumber'])} />
            )}
            {locked.officialGateEntryRef && (!!values.vehicleNumber || manual.has('vehicleNumber')) && <FromDataMan />}
            {picked && !!values.vehicleNumber && !manual.has('vehicleNumber') && (
              <button type="button" className="self-start text-[15px] font-semibold text-brand-700 underline" onClick={() => overrideKeys(['vehicleNumber'])}>
                Plate wrong in DataMan? Correct it
              </button>
            )}
            {manual.has('vehicleNumber') && <ManualReason value={manualReason} onChange={setManualReason} error={errors.notes} />}
            {(!dmLive || locked.officialGateEntryRef || manualEntry) && <>
            <TextField label="Gate Entry No." required mono autoFocus={!dmLive} {...lockProps('officialGateEntryRef')} autoComplete="off" spellCheck={false} autoCapitalize="characters" placeholder="DEMO-GATE-0005"
              value={values.officialGateEntryRef} onChange={set('officialGateEntryRef')} error={errors.officialGateEntryRef} hint="Leading zeros too." />
            <TextField label="Vehicle No." required mono autoComplete="off" spellCheck={false} autoCapitalize="characters" placeholder="MH15-AB-1234"
              value={values.vehicleNumber} onChange={set('vehicleNumber')} onBlur={blur('vehicleNumber')} error={errors.vehicleNumber}
              hint={picked && !manual.has('vehicleNumber') ? undefined : PLATE_FORMAT_HINT} {...lockProps('vehicleNumber')} />
            {!isIndianPlate(values.vehicleNumber) && (!picked || manual.has('vehicleNumber')) && !!values.vehicleNumber.trim() && !plateFormatAsked && (
              <Button type="button" variant="ghost" onClick={() => setPlateFormatAsked(true)}>Plate wrong / non-standard</Button>
            )}
            {plateFormatAsked && !isIndianPlate(values.vehicleNumber) && (!picked || manual.has('vehicleNumber')) && (
              <TextAreaField label="Reason for plate override" value={plateFormatReason} maxLength={300} rows={2}
                onChange={(e) => { setPlateFormatReason(e.target.value); setPlateFormatError(undefined); }} error={plateFormatError}
                hint={canOverrideOpenPlate(user) ? "Enter 10 to 300 characters. Saved in the audit log." : "Enter 10 to 300 characters. The Document Authority will see this request."} />
            )}
            <TextField label="Arrival time" type="datetime-local" className="font-mono" value={values.arrivedAt} onChange={set('arrivedAt')} onBlur={blur('arrivedAt')} error={errors.arrivedAt} hint="Leave blank if not known." {...lockProps('arrivedAt')} />
            </>}
          </StepPanel>
        )}
        {step === 1 && (
          <StepPanel title="What is it carrying?" hint={locked.supplierDisplayName ? 'Read from DataMan.' : 'Start typing to pick from the list.'}>
            {!picked && ref.state.status === 'error' && <Alert tone="danger">Could not load the approved master. <button type="button" onClick={ref.reload}>Retry</button></Alert>}
            {picked && <DataManWait missing={waitingFor.filter((k) => k !== 'gross').length > 0 || supplierIsCode} onCheck={() => pick({ docId: values.officialGateEntryRef } as DataManGateEntry)} busy={!!picking}
              onOverride={() => overrideKeys([...(supplierIsCode || !values.supplierDisplayName ? ['supplierDisplayName' as const] : []), ...(['materialDisplayName', 'challanRef', 'poRef'] as const).filter((k) => !values[k])])} />}
            {picked && unapprovedSupplier && !manual.has('supplierDisplayName') &&
              <button type="button" className="self-start text-[15px] font-semibold text-brand-700 underline" onClick={() => overrideKeys(['supplierDisplayName'])}>
                Supplier not approved? Correct supplier
              </button>}
            {manual.size > 0 && <ManualReason value={manualReason} onChange={setManualReason} error={errors.notes} />}
            <MasterField options={ref.state.status === 'success' ? ref.state.data.suppliers : []} label="Supplier" required autoComplete="off" value={values.supplierDisplayName} onChange={set('supplierDisplayName')} error={errors.supplierDisplayName} autoFocus={!picked && !locked.supplierDisplayName} {...lockProps('supplierDisplayName')} />
            <MasterField options={ref.state.status === 'success' ? ref.state.data.materials : []} label="Material" required autoComplete="off" value={values.materialDisplayName} onChange={set('materialDisplayName')} error={errors.materialDisplayName} {...lockProps('materialDisplayName')} />
            <div className="grid gap-5 sm:grid-cols-2">
              <TextField label="Challan No." mono autoComplete="off" spellCheck={false} value={values.challanRef} onChange={set('challanRef')} error={errors.challanRef} hint={picked ? 'Comes from the GRN once stores save it in DataMan. Not needed to continue.' : 'If the driver has one.'} {...lockProps('challanRef')} />
              <TextField label="PO No." mono autoComplete="off" spellCheck={false} value={values.poRef} onChange={set('poRef')} error={errors.poRef} hint={picked ? 'Comes from the weighbridge slip or GRN in DataMan. Not needed to continue.' : 'If known.'} {...lockProps('poRef')} />
            </div>
          </StepPanel>
        )}
        {step === 2 && (
          <StepPanel title="Weigh the loaded truck" hint={locked.gross ? 'Loaded weight from the DataMan weighbridge slip.' : 'Read the weighbridge with the full truck on it.'}>
            {picked && <DataManWait missing={!values.gross} onCheck={() => pick({ docId: values.officialGateEntryRef } as DataManGateEntry)} busy={!!picking} onOverride={() => overrideKeys(['gross'])} />}
            {manual.has('gross') && <ManualReason value={manualReason} onChange={setManualReason} error={errors.notes} />}
            <DecimalUnitField label="Loaded truck weight (kg)" required unit="kg" placeholder="0.000" autoFocus={!picked && !locked.gross} {...lockProps('gross')}
              value={values.gross} onChange={set('gross')} onBlur={blur('gross')} error={errors.gross} hint="Up to 3 decimals." className="h-14 text-[22px]" />
            <TextAreaField label={locked.notes ? 'Remarks' : picked ? 'Remarks (optional)' : 'Reason for manual entry'} required={!picked && !locked.notes} error={errors.notes} maxLength={500} rows={2} value={values.notes} onChange={set('notes')} {...lockProps('notes')}
              hint={locked.notes ? 'Gate remark from DataMan.' : <span>{picked ? 'DataMan has no gate remark for this truck. Not needed to continue. ' : ''}<span className="font-mono">{values.notes.length}/500</span></span>} />
          </StepPanel>
        )}
        {step === 3 && (
          <StepPanel title="Check and confirm" hint="If something is wrong, press Back and change it.">
            <SummaryList rows={[
              { label: 'Gate Entry No.', value: <span className="font-mono">{values.officialGateEntryRef}</span> },
              { label: 'Vehicle No.', value: values.vehicleNumber && <NumberPlate value={values.vehicleNumber.trim()} /> },
              { label: 'Arrival time', value: values.arrivedAt ? values.arrivedAt.replace('T', ' ') : 'Not entered' },
              { label: 'Supplier', value: values.supplierDisplayName },
              { label: 'Material', value: values.materialDisplayName },
              { label: 'Challan No. / PO No.', value: [values.challanRef, values.poRef].filter(Boolean).join(' / ') },
              { label: 'Loaded truck weight', value: values.gross && <span className="font-mono">{values.gross} kg</span> },
              { label: 'Remarks', value: values.notes },
            ]} />
            <p className="text-[16px] text-ink-soft">When you save, the truck goes to the QC queue for a sample.</p>
          </StepPanel>
        )}
        <WizardFooter onBack={step > 0 ? () => setStep((s) => s - 1) : undefined} nextSubmits busy={submitting} nextDisabled={step === 1 && !picked && ref.state.status !== 'success'}
          nextLabel={step < STEPS.length - 1 ? 'Next' : submitting ? 'Saving…' : 'Save and send to QC'}
          extra={<ButtonLink to="/home" variant="ghost">Cancel</ButtonLink>} />
      </SafeForm>
    </div>
  );
}

function normalizeMaster(value: string) {
  return value.trim().replace(/\s+/g, ' ').toLowerCase();
}

function MasterField({ options, value, onChange, ...props }: Omit<React.ComponentProps<typeof TextField>, 'value' | 'onChange'> & {
  options: string[];
  value: string;
  onChange: (event: { target: { value: string } }) => void;
}) {
  const id = useId();
  const [open, setOpen] = useState(false);
  const [active, setActive] = useState(-1);
  const matches = useMemo(() => options.filter(item => normalizeMaster(item).includes(normalizeMaster(value))), [options, value]);
  const choose = (item: string) => { onChange({ target: { value: item } }); setOpen(false); setActive(-1); };
  if (props.readOnly) return <TextField {...props} value={value} />;
  return <div>
    <TextField {...props} role="combobox" aria-autocomplete="list" aria-expanded={open} aria-controls={id}
      aria-activedescendant={open && active >= 0 ? id + active : undefined} value={value}
      onFocus={() => setOpen(true)} onClick={() => setOpen(true)} onBlur={() => setOpen(false)}
      onChange={event => { onChange(event); setActive(-1); setOpen(true); }}
      onKeyDown={event => {
        if (event.key === 'Escape') { setOpen(false); return; }
        if (open && event.key === 'Enter' && matches[active]) { event.preventDefault(); event.stopPropagation(); choose(matches[active]); }
        if (event.key === 'ArrowDown' || event.key === 'ArrowUp') {
          event.preventDefault(); setOpen(true);
          const index = Math.min(matches.length - 1, Math.max(0, active + (event.key === 'ArrowDown' ? 1 : -1)));
          setActive(index); document.getElementById(id + index)?.scrollIntoView({ block: 'nearest' });
        }
      }} />
    {open && <ul id={id} role="listbox" aria-label={props.label} className="max-h-56 overflow-auto rounded border bg-surface">
      {matches.map((item, index) => <li key={item} id={id + index} role="option" aria-selected={active === index}
        className="cursor-pointer px-3 py-2 hover:bg-paper aria-selected:bg-paper"
        onMouseDown={event => event.preventDefault()} onClick={() => choose(item)}>{item}</li>)}
      {!matches.length && <li>No matching items</li>}
    </ul>}
  </div>;
}

function SavedConfirmation({ visit, onAnother }: { visit: ReceivingVisit; onAnother: () => void }) {
  return (
    <div className="mx-auto max-w-3xl">
      <SuccessPanel title="Saved and sent to QC"
        next="QC confirms the readings. Gate then confirms the available empty weight and exit details."
        actions={<>
          <Button size="lg" onClick={onAnother}>Record another truck</Button>
          <ButtonLink to={`/receiving/${visit.id}`} variant="secondary" size="lg">Open this entry</ButtonLink>
          <ButtonLink to="/home" variant="ghost">Back to Home</ButtonLink>
        </>}>
        <p className="flex flex-wrap items-center gap-3"><NumberPlate value={visit.vehicleNumber} /><span className="font-mono">{visit.officialGateEntryRef}</span></p>
        <p className="mt-2">{visit.supplierDisplayName} · {visit.materialDisplayName} · <span className="font-mono">{visit.grossWeight ? formatDecimal(visit.grossWeight.value) : '—'} kg</span></p>
        <p className="mt-1 text-[15px] text-muted">{historyLabel(visit.createdBy)} · <span className="font-mono">{formatDateTime(visit.createdAt)}</span></p>
        {config.isDemo && <Note className="mt-2">Demo entry. Nothing was sent to DataMan.</Note>}
      </SuccessPanel>
    </div>
  );
}

const paperGrade = /\b(?:paper|kraft|duplex|occ|occc|dsocc|core pipe|color record)\b/i;
const normalizeGrade = (value: string) => value.trim().replace(/\s+/g, ' ').toUpperCase();

function DataManPicker({ entries, materials, selected, picking, onPick }: { entries: DataManGateEntry[]; materials: string[]; selected: string; picking: string | null; onPick: (e: DataManGateEntry) => void }) {
  const grades = new Set(['OCC', 'OCCC', ...materials.map(normalizeGrade).filter((name) => paperGrade.test(name))]);
  const latestArrivalByVehicle = new Map<string, number>();
  for (const entry of entries) {
    const vehicle = normalizePlate(entry.vehicle);
    const arrivedAt = Date.parse(entry.arrivedAt ?? '');
    if (vehicle && Number.isFinite(arrivedAt)) {
      latestArrivalByVehicle.set(vehicle, Math.max(arrivedAt, latestArrivalByVehicle.get(vehicle) ?? arrivedAt));
    }
  }
  const open = entries.filter((e) => !e.gateConfirmed
    && grades.has(normalizeGrade(e.material ?? ''))
    && !(Date.parse(e.arrivedAt ?? '') < (latestArrivalByVehicle.get(normalizePlate(e.vehicle)) ?? 0)));
  if (!open.length) return <Note>No unconfirmed waste-paper trucks from DataMan in the last 7 days.</Note>;
  return (
    <ul className="flex max-h-[420px] flex-col gap-2 overflow-y-auto" aria-label="DataMan gate entries">
      {open.map((e) => (
        <li key={e.docId}>
            <button type="button" onClick={() => onPick(e)} disabled={!!picking || e.gateConfirmed}
              className={`flex w-full flex-wrap items-center gap-3 rounded-xl border-2 bg-surface p-3 text-left hover:border-brand-600 ${selected === e.docId ? 'border-brand-600 ring-2 ring-brand-600' : 'border-rule'}`}>
              <NumberPlate value={e.vehicle} />
              <span className="font-mono text-[15px]">{e.docId}</span>
              <span className="text-[15px] text-ink-soft">{e.supplier || e.partyCode}{e.material ? ` · ${e.material}` : ''}</span>
              <span className="ml-auto font-mono text-[14px] text-muted">{e.arrivedAt ? formatDateTime(e.arrivedAt) : ''}</span>
              {picking === e.docId && <span className="text-[14px] text-muted">Reading DataMan…</span>}
            </button>
        </li>
      ))}
    </ul>
  );
}

/** Shown on DataMan-filled steps: either "all filled" or "waiting, re-checking every 15 s". */
function DataManWait({ missing, onCheck, busy, onOverride, message }: { missing: boolean; onCheck: () => void; busy: boolean; onOverride?: () => void; message?: string }) {
  if (!missing) return <FromDataMan />;
  return (
    <Alert tone="info" title="Waiting for DataMan">
      <p>{message ?? "This truck's weighbridge slip is not in DataMan yet. The screen checks again every 15 seconds and fills in by itself. Nothing to type."}</p>
      <div className="mt-2 flex flex-wrap gap-2">
        <Button size="sm" variant="secondary" disabled={busy} onClick={onCheck}>{busy ? 'Checking…' : 'Check DataMan now'}</Button>
        {onOverride && <Button size="sm" variant="ghost" onClick={onOverride}>DataMan doesn't have it — enter manually</Button>}
      </div>
    </Alert>
  );
}

/** Required reason for a manual override, picked with one tap. */
function ManualReason({ value, onChange, error }: { value: string; onChange: (v: string) => void; error?: string }) {
  return (
    <div className="flex flex-col gap-2">
      <QuickReasons label="Why is DataMan overridden?" options={['Weighbridge slip not saved in DataMan yet.', 'DataMan shows only the party code.', 'DataMan is down.', 'Driver documents differ from DataMan.']} onPick={onChange} />
      {value && <p className="text-sm">Reason: <strong>{value}</strong></p>}
      {error && <p className="text-sm text-danger-700">{error}</p>}
    </div>
  );
}
