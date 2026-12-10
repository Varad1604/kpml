import type { VisitListQuery } from '../../domain/types';
import { QC_ACCEPTED } from '../../domain/status';

/**
 * Gate work views. Each maps to server-side filters on the three independent
 * status fields — nothing here invents a combined status.
 */
export const gateViews = {
  all: { label: 'All', query: {}, hint: '' },
  awaiting_qc: { label: 'Waiting for QC', query: { gateWork: 'waiting_qc' }, hint: 'Waiting for a QC sample' },
  qc_returned: { label: 'Returned by QC', query: { qcStatus: ['returned'] }, hint: 'Sent back to QC for correction' },
  awaiting_decision: { label: 'Awaiting QC decision', query: { gateWork: 'awaiting_decision' }, hint: 'QC readings submitted' },
  needs_tare: { label: 'Need tare', query: { gateWork: 'needs_tare' }, hint: 'Empty truck weight is missing' },
  ready_exit: { label: 'Ready to exit', query: { gateWork: 'ready_exit' }, hint: 'Tare recorded and QC accepted' },
  exited_grn_pending: { label: 'GRN pending', query: { qcStatus: [...QC_ACCEPTED], grnStatus: 'official_pending' }, hint: 'QC accepted, GRN No. pending' },
} satisfies Record<string, { label: string; query: VisitListQuery; hint: string }>;

export type GateViewKey = keyof typeof gateViews;
export const isGateViewKey = (k: string | null): k is GateViewKey => !!k && k in gateViews;
