import { historyLabel, historyDetail } from '../../lib/historyLabels';
import { useEffect, useState, type ReactNode } from 'react';
import { Check } from 'lucide-react';
import type { Tracker, TrackerStage } from '../../domain/journey';
import { formatDuration } from '../../domain/journey';
import { formatDateTime } from '../../lib/format';
import { L, biText } from '../../lib/i18n';
import { Bi } from './Bi';
import { Section } from './Layout';
import { Tag } from './StatusTag';
import { cn } from './cn';

/**
 * Small red "Returned" tag. v0.8.5: F-21 — it carries the time of the latest return and the count
 * of every return (repeated QC returns no longer collapse into one); F-23 — it is only the button,
 * the reasons list is rendered by the row as a block sibling (never a <ul> inside a <span>).
 */
function ReturnedTag({ stage, open, onToggle }: { stage: TrackerStage; open: boolean; onToggle: () => void }) {
  const reasons = returnLines(stage);
  const last = stage.returns.map((r) => r.at).filter((at): at is string => !!at).sort().at(-1);
  return (
    <button type="button" onClick={onToggle} aria-expanded={open} title={reasons.join('\n')}
      aria-label={`${biText(L.returned)}: ${reasons.join('; ')}`} className="align-baseline" data-testid={`returned-${stage.key}`}>
      <Tag tone="danger">{L.returned.en}{stage.returns.length > 1 ? ` ×${stage.returns.length}` : ''}{last ? ` · ${formatDateTime(last)}` : ''}</Tag>
    </button>
  );
}
const returnLines = (stage: TrackerStage) => stage.returns.map((r) => [historyDetail(r.reason), r.by && historyLabel(r.by), r.at ? formatDateTime(r.at) : null].filter(Boolean).join(' — '));

/** F-20 (v0.8.5): a clock that ticks every minute while it is needed, so "Running" stays current. */
function useNow(active: boolean, everyMs = 60_000): number | null {
  // null until mounted: the first paint uses the value buildTracker computed.
  const [now, setNow] = useState<number | null>(null);
  useEffect(() => {
    if (!active) return undefined;
    setNow(Date.now());
    const id = window.setInterval(() => setNow(Date.now()), everyMs);
    return () => window.clearInterval(id);
  }, [active, everyMs]);
  return now;
}

/**
 * v0.8.1 short tracker, gate entry → bill posted, nine stages. One component for the truck
 * sheet, package page, HO case, accountant / head accountant case and the admin drill-down.
 * The full event-by-event history stays available behind "Show full history".
 */
export function TruckTracker({ tracker, history, className }: { tracker: Tracker; history?: ReactNode; className?: string }) {
  const [showHistory, setShowHistory] = useState(false);
  const [openReturns, setOpenReturns] = useState<string | null>(null);
  const total = tracker.totalMs != null ? formatDuration(tracker.totalMs) : null;
  const ticking = !tracker.complete && !!tracker.startedAt;
  const now = useNow(ticking);
  const runningMs = ticking && now !== null ? Math.max(0, now - Date.parse(tracker.startedAt!)) : tracker.runningMs;
  const running = runningMs != null ? formatDuration(runningMs) : null;
  return (
    <Section title={<Bi l={L.tracker} />} className={className}>
      <ol className="@container border-t border-rule" data-testid="truck-tracker">
        {tracker.stages.map((s) => (
          <li key={s.key} data-stage={s.key} data-state={s.state} aria-current={s.state === 'current' ? 'step' : undefined}
            className={cn('grid grid-cols-[28px_minmax(0,1fr)] gap-x-3 border-b border-rule py-2.5 @[640px]:grid-cols-[28px_minmax(0,1fr)_220px_minmax(0,180px)_88px]',
              s.state === 'future' && 'text-muted')}>
            <span className="pt-px font-mono text-[15px]" aria-hidden>
              {s.done ? <Check className="size-4 text-ink" strokeWidth={2.5} /> : <span className={s.state === 'current' ? 'font-medium text-signal' : 'text-muted'}>{s.n}</span>}
            </span>
            <span className="min-w-0 text-[16px]">
              <span className={cn(s.state === 'current' ? 'font-semibold text-ink' : s.done ? 'text-ink' : 'text-muted')}>
                <span className="sr-only">{s.done ? 'Done: ' : s.state === 'current' ? 'Current: ' : 'Not yet: '}</span>
                <Bi l={s.label} mrClassName="text-[15px]" />
              </span>
              {s.state === 'current' && <span className="ml-2 align-baseline"><Tag tone="info">{L.current.en} · {L.current.mr}</Tag></span>}
              {s.returns.length > 0 && <span className="ml-2 align-baseline"><ReturnedTag stage={s} open={openReturns === s.key} onToggle={() => setOpenReturns((k) => (k === s.key ? null : s.key))} /></span>}
              {s.hint && <span className="block text-[15px] text-muted">{s.hint.en}</span>}
            </span>
            <span className="col-start-2 font-mono text-[15px] text-muted @[640px]:col-start-auto">{s.done ? formatDateTime(s.at) : ''}</span>
            <span className="col-start-2 min-w-0 truncate text-[15px] text-ink-soft @[640px]:col-start-auto" title={s.by ? historyLabel(s.by) : undefined}>{s.done ? historyLabel(s.by ?? '—') : ''}</span>
            <span className="col-start-2 font-mono text-[15px] text-muted @[640px]:col-start-auto @[640px]:text-right">
              {s.done && s.sincePrevMs != null ? <><span className="sr-only">{L.took.en} </span>+{formatDuration(s.sincePrevMs)}</> : ''}
            </span>
            {openReturns === s.key && s.returns.length > 0 && (
              <ul className="col-span-full mt-1 text-[15px] text-ink-soft" data-testid={`returned-reasons-${s.key}`}>
                {returnLines(s).map((r, i) => <li key={i}>{r}</li>)}
              </ul>
            )}
          </li>
        ))}
      </ol>
      <p className="mt-3 text-[15px] text-ink" data-testid="tracker-total" aria-live="polite">
        {total != null
          ? <><Bi l={L.totalTime} />: <span className="font-mono font-medium">{total}</span></>
          : running != null
            ? <><Bi l={L.running} />: <span className="font-mono font-medium">{running}</span></>
            : null}
      </p>
      {history && (
        <div className="mt-3">
          <button type="button" className="act text-[15px]" aria-expanded={showHistory} onClick={() => setShowHistory((v) => !v)}>
            <Bi l={showHistory ? L.hideHistory : L.showHistory} />
          </button>
          {showHistory && <div className="mt-4">{history}</div>}
        </div>
      )}
    </Section>
  );
}
