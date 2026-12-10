import type { ReactNode } from 'react';
import { Link } from 'react-router-dom';
import { Clock } from 'lucide-react';
import type { ReceivingVisit } from '../../domain/types';
import { formatDecimal } from '../../domain/decimal';
import { formatDate, formatTime, isToday } from '../../lib/format';
import { StatusChip } from '../ui/StatusChip';
import { toneClasses, type UiTone } from '../ui/tone';
import { stageLabel, truckStage, truckTone, type Actor } from './truckStage';
import { cn } from '../ui/cn';
import { GRN_BEFORE_QC_LABEL } from '../../domain/grnBeforeQc';
import { normalizePlate } from '../../domain/plate';
import { dataQualityWarnings, displayValue } from '../../domain/dataQuality';
import { QC_ACCEPTED } from '../../domain/status';

/** Vehicle number in a number-plate frame. */
export function NumberPlate({ value, className }: { value: string; className?: string }) {
  const plate = displayValue(normalizePlate(value));
  // U9: a very long value is cut with an ellipsis instead of pushing the card off-screen.
  // Round 6.2: .plate is a flex box, so the ellipsis sits on an inner span with a width cap.
  return <span className={cn('plate max-w-full min-w-0 text-[17px]', className)} title={plate}>{' '}<span className="min-w-0 max-w-[16rem] truncate">{plate}</span></span>;
}

export type { Actor, TruckStage } from './truckStage';

const when = (iso: string) => (isToday(iso) ? formatTime(iso) : `${formatDate(iso)} · ${formatTime(iso)}`);

/**
 * One truck. Card on phones/tablets; on wide screens the same element lays out as a row
 * (card/table hybrid). Left accent + chip use the shared tone mapping.
 */
export function TruckCard({ v, to, actors, chip, action, extra }: {
  v: ReceivingVisit; to?: string; actors: Actor[];
  /** Override the stage chip (e.g. a QC-only label). */
  chip?: { tone: UiTone; label: ReactNode };
  /** Right-side call to action text, e.g. "Weigh empty truck". */
  action?: ReactNode;
  extra?: ReactNode;
}) {
  const tone = chip?.tone ?? truckTone(v, actors);
  const gateEntry = displayValue(v.officialGateEntryRef);
  const qualityWarnings = dataQualityWarnings(v);
  const label = chip?.label ?? stageLabel[truckStage(v).stage];
  const qcPending = v.qcStatus !== 'rejected' && !QC_ACCEPTED.some(status => status === v.qcStatus);
  const body = (
    <div className={cn('grid gap-x-6 gap-y-2 rounded-xl border border-rule border-l-[6px] bg-surface p-4 shadow-sm transition-colors',
      'lg:grid-cols-[minmax(220px,auto)_minmax(0,1fr)_auto] lg:items-center', toneClasses[tone].accent,
      to && 'group-hover:border-brand-600 group-hover:shadow-md')}>
      <div className="flex min-w-0 flex-col gap-1.5">
        <NumberPlate value={v.vehicleNumber} className="self-start" />
        {' '}<span className="truncate font-mono text-[15px] text-muted">{gateEntry}</span>
      </div>
      <div className="min-w-0 text-[16px]">
        <p className="truncate font-semibold text-ink" title={displayValue(v.supplierDisplayName)}>{displayValue(v.supplierDisplayName)}</p>
        <p className="flex flex-wrap items-center gap-x-3 text-[15px] text-muted">
          <span className="max-w-full truncate">{displayValue(v.materialDisplayName)}</span>
          {v.grossWeight && <><span aria-hidden className="text-faint">·</span>{' '}<span className="font-mono">{formatDecimal(v.grossWeight.value)} kg</span></>}
          <span aria-hidden className="text-faint">·</span>{' '}
          <span className="inline-flex items-center gap-1"><Clock aria-hidden size={15} strokeWidth={1.75} />{v.arrivedAt ? when(v.arrivedAt) : 'Arrival not recorded'}</span>
        </p>
        {qualityWarnings.length > 0 && <p className="text-[14px] font-medium text-problem">DataMan data needs review</p>}
        {v.plateOverride && <StatusChip tone="waiting" size="sm">{v.plateOverrideNeedsReview ? 'Plate override ? review needed' : 'Plate override'}</StatusChip>}
        {extra}
      </div>
      <div className="flex flex-wrap items-center gap-3 lg:justify-end">
        <StatusChip tone={tone}>{label}</StatusChip>{' '}
        {qcPending && label !== 'QC pending' && <StatusChip tone="waiting">QC pending</StatusChip>}
        {v.grnQcException && <><StatusChip tone="problem">{GRN_BEFORE_QC_LABEL}</StatusChip>{' '}</>}
        {action && <span className="text-[16px] font-semibold text-brand-700 group-hover:underline">{action} <span aria-hidden>→</span></span>}
      </div>
    </div>
  );
  if (!to) return body;
  return <Link to={to} className="group block rounded-xl focus-visible:outline-3 focus-visible:outline-offset-2" aria-label={`${gateEntry} ${displayValue(v.vehicleNumber)}`}>{body}</Link>;
}

export function TruckCardList({ children }: { children: ReactNode }) {
  return <ul className="flex flex-col gap-3">{children}</ul>;
}
