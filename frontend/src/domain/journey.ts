import type { BiLabel } from '../lib/i18n';
import { L } from '../lib/i18n';
import type { DocumentPackageView, PackageJourney, PackageStatus, ReceivingVisit, TimelineEvent } from './types';

/**
 * v0.8.1 short truck tracker: nine stages from gate entry to the posted bill, derived only
 * from statuses and timestamps the API already returns (plus the additive v0.8.1 fields).
 * Pure functions — the same derivation feeds every page that shows the tracker.
 */

export type StageKey = 'gate' | 'qc' | 'exit' | 'grn' | 'docs' | 'ho' | 'accountant' | 'head' | 'posted';

export interface StageReturn { at: string | null; by: string | null; reason: string }

export interface TrackerStage {
  key: StageKey;
  n: number;
  label: BiLabel;
  hint?: BiLabel;
  done: boolean;
  at: string | null;
  by: string | null;
  /** Time from the nearest earlier stage that has a time; null when either side is unknown. */
  sincePrevMs: number | null;
  returns: StageReturn[];
  state: 'done' | 'current' | 'future';
}

export interface Tracker {
  stages: TrackerStage[];
  complete: boolean;
  /** Gate entry → bill posted, when posted. */
  totalMs: number | null;
  /** Gate entry → now, while not posted (the value at build time; the component re-ticks it from startedAt). */
  runningMs: number | null;
  /** v0.8.5 (F-20): gate entry time, so "Running" can be recomputed every minute. */
  startedAt: string | null;
}

const QC_DONE = ['accepted', 'accepted_with_deduction'];

/** Package status → how far the package has moved (0 = still with the Gate). */
const RANK: Record<PackageStatus, number> = {
  draft: 0, ready_for_gate_check: 0, correction_requested: 0,
  submitted_to_ho: 1, under_ho_review: 1, resubmitted: 1,
  verified: 2, with_accounting: 2,
  with_head_accountant: 3, accounting_approved: 4, bill_posted: 5,
  // v0.8.2: a Head Accountant return puts the package back with Head Office (stage 6 not done).
  returned_to_ho: 1,
  // v0.8.4 (F-16): legacy values ranked like their current equivalents.
  forwarded_to_head_accountant: 3, returned_to_accountant: 2,
};

/** History wording → stored code, for servers/mocks that do not send `code` yet. */
const WORD_CODES: Record<string, string> = {
  'Documents verified by Head Office': 'verify',
  'Correction requested': 'request_correction',
  'Returned to Accountant': 'return_to_accountant',
  'Returned to Head Office': 'return_to_ho',
};
const codeOf = (e: TimelineEvent) => e.code ?? WORD_CODES[e.action] ?? e.action;

const t = (iso: string | null | undefined) => (iso ? Date.parse(iso) : NaN);
function latest(...isos: (string | null | undefined)[]): string | null {
  let best: string | null = null;
  for (const i of isos) if (i && (best === null || t(i) > t(best))) best = i;
  return best;
}
function names(...ns: (string | null | undefined)[]): string | null {
  const u = [...new Set(ns.filter((n): n is string => !!n))];
  return u.length ? u.join(' · ') : null;
}

/** Compact package progress from a full package view (same shape the server sends on a visit). */
export function journeyFromPackage(p: DocumentPackageView): PackageJourney {
  const erp = (type: string) => p.erp.find((m) => m.type === type && m.status === 'confirmed');
  const ph = erp('plant_head_grn_approval');
  const pv = erp('purchase_voucher');
  const verify = p.history.filter((e) => codeOf(e) === 'verify').at(-1);
  const returns: PackageJourney['returns'] = [
    ...p.corrections.map((c) => ({ stage: 'docs' as const, at: c.requestedAt, by: c.requestedBy, reason: c.reason })),
    ...p.history.filter((e) => codeOf(e) === 'return_to_ho').map((e) => ({ stage: 'ho' as const, at: e.at, by: e.actor, reason: e.detail ?? '' })),
    ...p.history.filter((e) => codeOf(e) === 'return_to_accountant').map((e) => ({ stage: 'accountant' as const, at: e.at, by: e.actor, reason: e.detail ?? '' })),
  ];
  const a = p.accounting;
  return {
    packageId: p.id, packageRef: p.packageRef, status: p.status,
    docsSubmittedAt: p.submittedAt, docsSubmittedBy: p.submittedBy,
    plantHeadApprovedAt: ph?.confirmedAt ?? null, plantHeadApprovedBy: ph?.confirmedBy ?? null,
    hoVerifiedAt: verify?.at ?? null, hoVerifiedBy: verify?.actor ?? null,
    voucherAt: pv?.confirmedAt ?? null, voucherBy: pv?.confirmedBy ?? null,
    accountantCheckedAt: a?.submittedAt ?? null, accountantCheckedBy: a?.submittedBy ?? null,
    headApprovedAt: a?.approvedAt ?? null, headApprovedBy: a?.approvedBy ?? null,
    postedAt: a?.postedAt ?? null, postedBy: a?.postedBy ?? null,
    returns,
  };
}

type Raw = Pick<TrackerStage, 'key' | 'label' | 'hint' | 'done' | 'at' | 'by' | 'returns'>;

/**
 * Build the tracker for one or more trucks (a package can link several) and their package.
 * Truck stages are done when every linked truck is done; their time is the latest truck's.
 */
export function buildTracker(visits: ReceivingVisit[], journey: PackageJourney | null | undefined, now: number = Date.now()): Tracker {
  const vs = visits.slice().sort((x, y) => t(x.createdAt) - t(y.createdAt));
  const first = vs[0];
  const all = (f: (v: ReceivingVisit) => boolean) => vs.length > 0 && vs.every(f);
  const allAt = (f: (v: ReceivingVisit) => string | null | undefined) => (vs.every((v) => !!f(v)) ? latest(...vs.map(f)) : null);

  // v0.8.5 (F-21): every QC return / rejection with its time and author (server `qcReturns`);
  // older servers only send the latest reason, which stays the fallback.
  const qcReturns: StageReturn[] = vs.flatMap((v): StageReturn[] => (v.qcReturns?.length
    ? v.qcReturns.map((r) => ({ at: r.at, by: r.by, reason: r.reason || (r.outcome === 'rejected' ? 'QC rejected' : 'QC returned for re-check') }))
    : v.qcReturnReason || v.qcStatus === 'returned' || v.qcStatus === 'rejected'
      ? [{ at: v.qcStatus === 'rejected' ? v.qcDecidedAt ?? null : null, by: v.qcStatus === 'rejected' ? v.qcDecidedBy ?? null : null,
        reason: v.qcReturnReason ?? (v.qcStatus === 'rejected' ? 'QC rejected' : 'QC returned for re-check') }]
      : []));

  const j = journey ?? null;
  const rank = j ? (RANK as Record<string, number>)[j.status] ?? -1 : -1; // F-16: unknown status → no progress, never a crash
  const ret = (stage: 'docs' | 'ho' | 'accountant'): StageReturn[] => (j?.returns ?? []).filter((r) => r.stage === stage).map(({ at, by, reason }) => ({ at, by, reason }));

  const raw: Raw[] = [
    { key: 'gate', label: L.stageGate, done: !!first, at: first?.createdAt ?? null, by: first?.createdBy ?? null, returns: [] },
    { key: 'qc', label: vs.some((v) => v.qcStatus === 'submitted') ? L.stageQcAwaitingDecision : L.stageQc,
      done: all((v) => QC_DONE.includes(v.qcStatus)), at: allAt((v) => v.qcDecidedAt), by: names(...vs.map((v) => v.qcDecidedBy)), returns: qcReturns },
    { key: 'exit', label: L.stageExit, done: all((v) => v.exitStatus === 'exited'), at: allAt((v) => v.physicalExitAt), by: names(...vs.map((v) => v.exitRecordedBy)), returns: [] },
    { key: 'grn', label: L.stageGrn, done: all((v) => v.grnStatus === 'reference_recorded'), at: allAt((v) => v.grnRecordedAt), by: names(...vs.map((v) => v.grnRecordedBy)), returns: [] },
    { key: 'docs', label: L.stageDocs, hint: L.stageDocsHint, done: rank >= 1 && !!j?.plantHeadApprovedAt,
      at: j?.docsSubmittedAt && j.plantHeadApprovedAt ? latest(j.docsSubmittedAt, j.plantHeadApprovedAt) : null,
      by: names(j?.docsSubmittedBy, j?.plantHeadApprovedBy), returns: ret('docs') },
    { key: 'ho', label: L.stageHo, hint: L.stageHoHint, done: rank >= 2 && !!j?.voucherAt,
      at: j?.hoVerifiedAt && j.voucherAt ? latest(j.hoVerifiedAt, j.voucherAt) : null,
      by: names(j?.hoVerifiedBy, j?.voucherBy), returns: ret('ho') },
    { key: 'accountant', label: L.stageAccountant, done: rank >= 3, at: rank >= 3 ? j?.accountantCheckedAt ?? null : null, by: rank >= 3 ? j?.accountantCheckedBy ?? null : null, returns: ret('accountant') },
    // v0.8.2: stage 6 keeps every return to Head Office; stage 8 also shows the open one (the Head Accountant sent it back).
    { key: 'head', label: L.stageHead, done: rank >= 4, at: rank >= 4 ? j?.headApprovedAt ?? null : null, by: rank >= 4 ? j?.headApprovedBy ?? null : null, returns: j?.status === 'returned_to_ho' ? ret('ho').slice(-1) : [] },
    { key: 'posted', label: L.stagePosted, done: rank >= 5, at: rank >= 5 ? j?.postedAt ?? null : null, by: rank >= 5 ? j?.postedBy ?? null : null, returns: [] },
  ];

  // v0.8.3 (F-04): "current" is the first stage after the LAST done stage. An earlier stage left
  // undone (e.g. a truck without a GRN No. in a package that has moved on) stays not-done, but no
  // longer shows as "Now" behind later finished work. All done → no current stage.
  let lastDone = -1;
  raw.forEach((s, i) => { if (s.done) lastDone = i; });
  const currentIdx = lastDone + 1 < raw.length ? lastDone + 1 : -1;
  const stages: TrackerStage[] = raw.map((s, i) => {
    let sincePrevMs: number | null = null;
    if (s.done && s.at) {
      for (let k = i - 1; k >= 0; k--) {
        const prev = raw[k]!;
        if (prev.done && prev.at) { sincePrevMs = Math.max(0, t(s.at) - t(prev.at)); break; }
      }
    }
    return { ...s, n: i + 1, sincePrevMs, state: s.done ? 'done' : i === currentIdx ? 'current' : 'future' };
  });

  const start = stages[0]!.at;
  const posted = stages[8]!;
  const complete = posted.done;
  return {
    stages,
    complete,
    totalMs: complete && start && posted.at ? Math.max(0, t(posted.at) - t(start)) : null,
    runningMs: !complete && start ? Math.max(0, now - t(start)) : null,
    startedAt: start,
  };
}

/**
 * v0.8.5 (F-22): the trucks the tracker should count for a truck sheet — every truck of its package
 * when the server sends them (same set as the package page), otherwise just this truck.
 */
export function trackerTrucks(v: ReceivingVisit): ReceivingVisit[] {
  const trucks = v.journey?.trucks;
  return trucks && trucks.length ? trucks : [v];
}

/** "52h 10m", "5h 12m", "12m" (hours are not rolled into days, as the spec reads "Xh Ym"). */
export function formatDuration(ms: number): string {
  const mins = Math.floor(Math.max(0, ms) / 60000);
  const h = Math.floor(mins / 60);
  const m = mins % 60;
  return h > 0 ? `${h}h ${m}m` : `${m}m`;
}
