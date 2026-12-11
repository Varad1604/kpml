import { hasRecordedGrn } from '../../domain/status';
import type { ReceivingVisit, User } from '../../domain/types';
import { can } from '../../auth/permissions';
import type { UiTone } from '../ui/tone';

/** F-30 (v0.8.5): truck stage rules live outside the component file (fast refresh). */
export type Actor = 'gate' | 'qc';
export type TruckStage = 'done' | 'needs_grn' | 'rejected' | 'qc_recheck' | 'waiting_qc' | 'waiting_decision' | 'needs_tare' | 'plate_review' | 'ready_exit';

export const stageLabel: Record<TruckStage, string> = {
  done: 'Complete',
  needs_grn: 'GRN No. pending',
  rejected: 'QC rejected',
  qc_recheck: 'QC re-check',
  waiting_qc: 'Waiting for QC',
  waiting_decision: 'Waiting for QC decision',
  needs_tare: 'Weigh empty truck',
  plate_review: 'Vehicle number review',
  ready_exit: 'Ready to leave',
};

/** Where the truck stands, read from the three independent status fields (no combined status is stored). */
export function truckStage(v: ReceivingVisit): { stage: TruckStage; actor: Actor | null } {
  if (v.exitStatus === 'exited') {
    if (v.qcStatus === 'rejected') return { stage: 'rejected', actor: null };
    return hasRecordedGrn(v) ? { stage: 'done', actor: null } : { stage: 'needs_grn', actor: 'gate' };
  }
  if (v.qcStatus === 'rejected') return { stage: 'rejected', actor: null };
  if (v.qcStatus === 'returned') return { stage: 'qc_recheck', actor: 'qc' };
  if (v.qcStatus === 'pending' || v.qcStatus === 'in_progress') return { stage: 'waiting_qc', actor: 'qc' };
  if (v.qcStatus === 'submitted') return { stage: 'waiting_decision', actor: 'qc' };
  if (!v.tareWeight) return { stage: 'needs_tare', actor: 'gate' };
  if (v.plateOverrideNeedsReview) return { stage: 'plate_review', actor: 'gate' };
  return { stage: 'ready_exit', actor: 'gate' };
}

export function actorsFor(user: User | null): Actor[] {
  const a: Actor[] = [];
  if (can(user, 'gate.followup')) a.push('gate');
  if (can(user, 'qc.measure')) a.push('qc');
  return a;
}

/** Tone for a truck as seen by this user: blue only when the next step is theirs. */
export function truckTone(v: ReceivingVisit, actors: Actor[]): UiTone {
  const { stage, actor } = truckStage(v);
  if (stage === 'done') return 'done';
  if (stage === 'rejected') return 'problem';
  if (actor && actors.includes(actor)) return 'action';
  if (stage === 'qc_recheck') return 'problem';
  return 'waiting';
}

