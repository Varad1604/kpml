import type { ReceivingVisit } from './types';

/** QC outcomes after which a GRN is in the normal order (Gate -> QC -> GRN). */
const FINAL_QC = ['accepted', 'accepted_with_deduction', 'rejected'];

/**
 * Round 6.2 (V-7): DataMan shows a GRN No. while QC has not given a final decision.
 * Not blocked (DataMan is the source), only flagged so staff can follow it up.
 */
export function isGrnBeforeQc(v: Pick<ReceivingVisit, 'grnStatus' | 'qcStatus'>): boolean {
  return v.grnStatus === 'reference_recorded' && !FINAL_QC.includes(v.qcStatus);
}

export const GRN_BEFORE_QC_LABEL = 'GRN before QC';
export const GRN_BEFORE_QC_TEXT = 'DataMan already has a GRN for this truck, but QC has not given a final decision yet. The KPMPL order is Gate, QC, then GRN. Please check with stores and QC.';
