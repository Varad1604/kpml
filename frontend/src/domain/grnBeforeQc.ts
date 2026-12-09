import type { ReceivingVisit } from './types';

/** QC outcomes after which a GRN can be recorded (Gate -> QC -> GRN). */
const ACCEPTED_QC = ['accepted', 'accepted_with_deduction'];

/**
 * Round 6.2 (V-7): DataMan shows a GRN No. while QC has not given a final decision.
 * Not blocked (DataMan is the source), only flagged so staff can follow it up.
 */
export function isGrnBeforeQc(v: Pick<ReceivingVisit, 'officialGrnRef' | 'qcStatus'>): boolean {
  return !!v.officialGrnRef?.trim() && !ACCEPTED_QC.includes(v.qcStatus);
}

export const GRN_BEFORE_QC_LABEL = 'GRN before QC';
export const GRN_BEFORE_QC_TEXT = 'DataMan already has a GRN for this truck, but QC has not given a final decision yet. The KPMPL order is Gate, QC, then GRN. Please check with stores and QC.';
