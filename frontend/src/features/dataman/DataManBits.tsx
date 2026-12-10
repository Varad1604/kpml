import { useEffect, type ReactNode } from 'react';
import { Database } from 'lucide-react';
import { Button } from '../../components/ui/Button';
import { Alert } from '../../components/ui/States';
import type { DataManPrefillData, DataManReading, ReceivingVisit } from '../../domain/types';
import { toIstInput } from '../../lib/format';

/**
 * Zero-typing helpers (roles 1–5). Values come from DataMan; screens show them read-only
 * with this badge. A person only taps, ticks and confirms.
 */
export const DM_BADGE = 'DataMan';

/** The DataMan prefill on a visit, or null when DataMan has nothing for it. */
export function prefillOf(v: Pick<ReceivingVisit, 'dataMan'>): DataManPrefillData | null {
  return v.dataMan?.status === 'available' ? v.dataMan.data : null;
}

/** "2026-11-30T04:38:00Z" → IST datetime-local value, or '' */
export function istInputFromIso(iso: string | null | undefined): string {
  if (!iso) return '';
  const t = Date.parse(iso);
  return Number.isNaN(t) ? '' : toIstInput(new Date(t));
}

export function reading(d: DataManPrefillData | null, code: DataManReading['code']): DataManReading | undefined {
  return d?.readings.find((r) => r.code === code);
}

const partNames: Record<string, string> = {
  weighment: 'weighbridge slip (weights)', challan: 'GRN', lab: 'lab test', material: 'material name', supplier: 'supplier name',
  purchaseOrder: 'PO No.', grnImpurity: 'GRN impurity', readings: 'lab readings',
};

/**
 * Said on a truck's screen when DataMan did not answer everything in time. The screen shows
 * what the app holds meanwhile, and the person can ask for DataMan again instead of typing.
 */
export function DataManNotice({ v, onRetry }: { v: Pick<ReceivingVisit, 'dataMan'>; onRetry?: () => void }) {
  const dm = v.dataMan;
  if (!dm) return null;
  if (dm.status === 'not_found') return (
    <Alert tone="warning" title="DataMan data needs review" className="mb-6">
      This gate entry was not found in DataMan. The details below come from the local record.
    </Alert>
  );
  const retry = onRetry && <Button size="sm" variant="secondary" className="mt-2" onClick={onRetry}>Read DataMan again</Button>;
  if (dm.status === 'unavailable') {
    return (
      <Alert tone="warning" title="DataMan did not answer in time" className="mb-6">
        <p>This screen shows what the app holds for this truck. Nothing to type.</p>
        {retry}
      </Alert>
    );
  }
  const missing = (dm.data?.partial ?? []).map((part) => partNames[part] ?? part);
  if (!missing.length) return null;
  return (
    <Alert tone="warning" title="DataMan is slow" className="mb-6">
      <p>Not read from DataMan yet: {missing.join(', ')}. What is already on screen stays until DataMan answers.</p>
      {retry}
    </Alert>
  );
}

/** A small line saying where the values on this step came from. */
export function FromDataMan({ children }: { children?: ReactNode }) {
  return (
    <p className="flex items-center gap-2 rounded-lg bg-done-bg px-3 py-2 text-[15px] text-ink">
      <Database aria-hidden size={18} className="shrink-0" />
      <span>{children ?? 'Filled from DataMan. Nothing to type — check and continue.'}</span>
    </p>
  );
}

/** One-tap reasons, so reason boxes never need typing. Tapping fills the box; it stays editable. */
export function QuickReasons({ options, onPick, label = 'Tap a reason' }: { options: string[]; onPick: (text: string) => void; label?: string }) {
  if (!options.length) return null;
  return (
    <div className="flex flex-col gap-2">
      <span className="text-[15px] text-muted">{label}</span>
      <div className="flex flex-wrap gap-2">
        {options.map((o) => (
          <button key={o} type="button" onClick={() => onPick(o)}
            className="min-h-11 rounded-full border border-rule bg-surface px-4 text-left text-[15px] hover:border-brand-600">
            {o}
          </button>
        ))}
      </div>
    </div>
  );
}

const pct = (r?: DataManReading) => (r ? `${r.value} %` : null);

/** Ready-made reason lines built from the DataMan lab record and readings. */
export function labReasonLines(d: DataManPrefillData | null): string[] {
  if (!d) return [];
  const m = reading(d, 'moisture'); const i = reading(d, 'impurity'); const x = reading(d, 'deduction');
  // fix10: with no LabTest row, readings come from the GRN deductions (PurBillDeduction).
  const lab = d.lab ? `DataMan lab test ${d.lab.docId}` : d.deductions?.length ? 'DataMan GRN deduction' : 'DataMan lab test';
  const lines: string[] = [];
  const both = [m && `moisture ${pct(m)}`, i && `impurity ${pct(i)}`].filter(Boolean).join(', ');
  if (x) lines.push(`Deduction ${pct(x)} as per ${lab}${both ? ` (${both})` : ''}.`);
  if (m) lines.push(`High moisture ${pct(m)} as per ${lab}.`);
  if (i) lines.push(`High impurity ${pct(i)} as per ${lab}.`);
  if (d.lab?.remarks?.trim()) lines.push(d.lab.remarks.trim().slice(0, 1000));
  for (const x of d.deductions ?? []) if (x.deductedQty && Number(x.deductedQty) > 0) lines.push(`${x.name ?? x.code} found ${Number(x.foundPer ?? 0)}%, allowed ${Number(x.allowedPer ?? 0)}%: ${x.deductedQty} ${d.grnImpurityUnit ?? 'MT'} deducted in DataMan.`);
  return lines;
}

/** Re-run a list's reload every `ms` while the tab is visible, so new DataMan trucks and
 *  other people's changes appear without a tap. */
export function useAutoRefresh(reload: () => void, ms = 30000) {
  useEffect(() => {
    const t = window.setInterval(() => { if (document.visibilityState === 'visible') reload(); }, ms);
    return () => window.clearInterval(t);
  }, [reload, ms]);
}
