import { useId, useState, type FormEvent } from 'react';
import { SafeForm } from '../../components/ui/SafeForm';
import { useNavigate, useParams } from 'react-router-dom';
import { api } from '../../api';
import { useAsync } from '../../hooks/useAsync';
import { useWrite } from '../../hooks/useWrite';
import { parseDecimalInput } from '../../domain/decimal';
import type { ReceivingVisit } from '../../domain/types';
import { FieldSet, FormFooter, PageHeader, ReadOnlyItem, kvGrid } from '../../components/ui/Layout';
import { Alert, ErrorState, LoadingState, Note } from '../../components/ui/States';
import { Button, ButtonLink } from '../../components/ui/Button';
import { DecimalUnitField, TextAreaField, TextField } from '../../components/ui/Field';
import { WriteError } from '../../components/ui/WriteError';
import { UnsavedChangesGuard } from '../../components/ui/UnsavedChangesGuard';
import { DM_BADGE, FromDataMan, QuickReasons, prefillOf } from '../dataman/DataManBits';
import { PLATE_FORMAT_HINT, PLATE_FORMAT_OTHERS, isPlateFormatRefusal, plateFormatOverridable } from '../../domain/plate';

/** Correct Gate-entered details with a reason; old values stay in history. */
export function CorrectVisitPage() {
  const { id = '' } = useParams();
  const { state, reload } = useAsync(() => api.getVisit(id), [id]);
  const crumbs = [{ label: 'Receiving Register', to: '/receiving' }, { label: 'Correct details' }];
  if (state.status === 'loading' && !state.data) return <><PageHeader back={`/receiving/${id}`} title="Correct Gate details" crumbs={crumbs} /><LoadingState /></>;
  if (state.status === 'error' && !state.data) return <><PageHeader back={`/receiving/${id}`} title="Correct Gate details" crumbs={crumbs} /><ErrorState error={state.error} onRetry={reload} /></>;
  return <Form key={state.data!.version} v={state.data!} onReload={reload} />;
}

type Vals = { vehicleNumber: string; supplierDisplayName: string; materialDisplayName: string; challanRef: string; poRef: string; notes: string; gross: string; reason: string };

function Form({ v, onReload }: { v: ReceivingVisit; onReload: () => void }) {
  const navigate = useNavigate();
  const listId = useId();
  const ref = useAsync(() => api.getReferenceData(), []);
  const initial: Vals = {
    vehicleNumber: v.vehicleNumber, supplierDisplayName: v.supplierDisplayName, materialDisplayName: v.materialDisplayName,
    challanRef: v.challanRef ?? '', poRef: v.poRef ?? '', notes: v.notes ?? '', gross: v.grossWeight?.value ?? '', reason: '',
  };
  const [vals, setVals] = useState(initial);
  const [errs, setErrs] = useState<Record<string, string>>({});
  const [saved, setSaved] = useState(false);
  // Round 10 R10-1: supervisor reason to accept a corrected plate that is not in Indian format.
  const [plateFormatAsked, setPlateFormatAsked] = useState(false);
  const [plateFormatReason, setPlateFormatReason] = useState('');
  const w = useWrite();
  const dirty = JSON.stringify(vals) !== JSON.stringify(initial);
  const set = (k: keyof Vals) => (e: { target: { value: string } }) => { setVals((x) => ({ ...x, [k]: e.target.value })); setErrs((x) => ({ ...x, [k]: '' })); };

  if (v.exitStatus === 'exited') {
    return (
      <>
        <PageHeader back={`/receiving/${v.id}`} title="Correct Gate details" crumbs={[{ label: 'Receiving Register', to: '/receiving' }, { label: v.officialGateEntryRef, to: `/receiving/${v.id}` }, { label: 'Correct' }]} />
        <Alert tone="warning" title="Locked after exit" className="max-w-3xl">This truck has left the mill, so its gate details can no longer be changed here.</Alert>
        <Note className="mt-4">Corrections after exit are pending KPMPL confirmation.</Note>
        <ButtonLink to={`/receiving/${v.id}`} variant="ghost" className="mt-4">Back to the entry</ButtonLink>
      </>
    );
  }

  async function submit(e: FormEvent) {
    e.preventDefault();
    const ex: Record<string, string> = {};
    if (!vals.vehicleNumber.trim()) ex.vehicleNumber = 'Enter the vehicle number.';
    if (!vals.supplierDisplayName.trim()) ex.supplierDisplayName = 'Enter the supplier.';
    if (!vals.materialDisplayName.trim()) ex.materialDisplayName = 'Enter the material.';
    const g = parseDecimalInput(vals.gross, { maxDecimals: 3, label: 'gross weight' });
    if (!g.ok) ex.gross = g.message;
    if (!vals.reason.trim()) ex.reason = 'Enter the reason for this correction.';
    if (plateFormatAsked && plateFormatReason.trim() && plateFormatReason.trim().length < 10) ex.plateFormatOverrideReason = 'Give the reason to accept this vehicle number (at least 10 characters).';
    setErrs(ex);
    if (Object.keys(ex).length || !g.ok) return;
    const r = await w.run('correct', (k) => api.correctVisit(v.id, {
      vehicleNumber: vals.vehicleNumber.trim(), supplierDisplayName: vals.supplierDisplayName.trim(), materialDisplayName: vals.materialDisplayName.trim(),
      challanRef: vals.challanRef.trim(), poRef: vals.poRef.trim(), notes: vals.notes.trim(), grossWeight: { value: g.value, unit: 'kg' }, reason: vals.reason,
      ...(plateFormatAsked && plateFormatReason.trim() ? { plateFormatOverrideReason: plateFormatReason.trim() } : {}),
    }, { idempotencyKey: k, expectedVersion: v.version }));
    if (r.ok) { setSaved(true); setTimeout(() => navigate(`/receiving/${v.id}`, { state: { notice: 'Gate details corrected. The earlier values are kept in the history.' } }), 0); }
    else if (r.error?.code === 'VALIDATION_FAILED') {
      setErrs({ ...r.error.fields, gross: r.error.fields.grossWeight ?? '' });
      if (plateFormatOverridable(r.error)) setPlateFormatAsked(true);
    }
  }

  const dmRo = prefillOf(v) ? { readOnly: true, badge: DM_BADGE } : {};
  return (
    <>
      <PageHeader back={`/receiving/${v.id}`} title="Correct Gate details" crumbs={[{ label: 'Receiving Register', to: '/receiving' }, { label: v.officialGateEntryRef, to: `/receiving/${v.id}` }, { label: 'Correct' }]}
        description="Each change is saved with your reason. The old values stay in the history." />
      <SafeForm onSubmit={submit} noValidate className="flex max-w-3xl flex-col gap-9">
        <WriteError error={w.error?.code === 'VALIDATION_FAILED' ? null : w.error} onReload={onReload} />
        <dl className={kvGrid}><ReadOnlyItem label="Gate Entry No." value={v.officialGateEntryRef} mono source="cannot be changed" /></dl>
        {prefillOf(v) && (
          <div className="flex flex-col gap-3">
            <FromDataMan>DataMan holds this gate entry. One tap copies its current values and the reason in.</FromDataMan>
            <Button type="button" variant="secondary" onClick={() => {
              const d = prefillOf(v)!;
              setVals((x) => ({
                ...x,
                vehicleNumber: d.entry.vehicle || x.vehicleNumber,
                supplierDisplayName: d.entry.supplier || x.supplierDisplayName,
                materialDisplayName: d.material ?? x.materialDisplayName,
                challanRef: d.challan?.challan ?? x.challanRef,
                poRef: d.purchaseOrder ?? x.poRef,
                gross: d.weighment?.gross ?? x.gross,
                // Gate remark (GateInOut.Remark) only when the entry has no note of its own.
                notes: x.notes || d.entry.remark || '',
                reason: `Synced from DataMan gate entry ${d.entry.docId}`,
              }));
              setErrs({});
            }}>Use DataMan values</Button>
          </div>
        )}
        {/* Live with DataMan: the values come from DataMan only (one tap above), never typed. */}
        <FieldSet legend="Gate entry">
            <TextField label="Vehicle No." required mono value={vals.vehicleNumber} onChange={set('vehicleNumber')} error={errs.vehicleNumber || undefined} maxLength={30}
              hint={PLATE_FORMAT_HINT} {...dmRo} />
            {plateFormatAsked && (
              <div className="sm:col-span-2"><TextAreaField label="Reason to accept this vehicle number (supervisor)" rows={2} maxLength={300} value={plateFormatReason}
                onChange={(e) => { setPlateFormatReason(e.target.value); setErrs((x) => ({ ...x, plateFormatOverrideReason: '' })); }} error={errs.plateFormatOverrideReason || undefined}
                hint="Only for a real plate in another format (army, temporary or foreign). At least 10 characters. Saved in the audit log." /></div>
            )}
            {isPlateFormatRefusal(w.error) && !plateFormatOverridable(w.error) && <div className="sm:col-span-2"><Note>{PLATE_FORMAT_OTHERS}</Note></div>}
            <TextField label="Supplier" required list={`${listId}-s`} value={vals.supplierDisplayName} onChange={set('supplierDisplayName')} error={errs.supplierDisplayName || undefined} autoComplete="off" {...dmRo} />
            <TextField label="Material" required list={`${listId}-m`} value={vals.materialDisplayName} onChange={set('materialDisplayName')} error={errs.materialDisplayName || undefined} autoComplete="off" {...dmRo} />
            <DecimalUnitField label="Gross Wt (kg)" required unit="kg" value={vals.gross} onChange={set('gross')} error={errs.gross || undefined} {...dmRo} />
            <TextField label="Challan No." mono value={vals.challanRef} onChange={set('challanRef')} error={errs.challanRef || undefined} maxLength={40} {...dmRo} />
            <TextField label="PO No." mono value={vals.poRef} onChange={set('poRef')} error={errs.poRef || undefined} maxLength={40} {...dmRo} />
            <div className="sm:col-span-2"><TextAreaField label="Remarks" rows={2} maxLength={500} value={vals.notes} onChange={set('notes')} error={errs.notes || undefined} {...dmRo} /></div>
          <datalist id={`${listId}-s`}>{ref.state.data?.suppliers.map((s) => <option key={s} value={s} />)}</datalist>
          <datalist id={`${listId}-m`}>{ref.state.data?.materials.map((s) => <option key={s} value={s} />)}</datalist>
        </FieldSet>
        <FieldSet legend="Why" cols={1}>
            <QuickReasons options={[...(prefillOf(v) ? [`Synced from DataMan gate entry ${v.officialGateEntryRef}`] : []), 'Vehicle number entered wrongly at entry.', 'Wrong supplier or material selected.', 'Weighbridge slip corrected in DataMan.']} onPick={(t) => setVals((x) => ({ ...x, reason: t }))} />
            <TextAreaField label="Reason for correction" required rows={2} maxLength={500} value={vals.reason} onChange={set('reason')} error={errs.reason || undefined}
              hint="For example: vehicle number typed wrongly at entry." />
        </FieldSet>
        <Note>Who may correct gate details is pending KPMPL confirmation.</Note>
        <FormFooter>
          <ButtonLink to={`/receiving/${v.id}`} variant="ghost">Cancel</ButtonLink>
          <Button type="submit" loading={!!w.busy}>Save correction</Button>
        </FormFooter>
      </SafeForm>
      <UnsavedChangesGuard when={dirty && !w.busy && !saved} message="Your corrections have not been saved." />
    </>
  );
}
