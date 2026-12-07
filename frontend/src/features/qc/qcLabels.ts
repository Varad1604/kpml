import type { QcReviewNote } from '../../domain/types';

export const measurementLabel: Record<string, string> = { moisture: 'Moisture (%)', impurity: 'Impurity (%)' };

export const decisionOutcomeLabel: Record<QcReviewNote['outcome'], string> = {
  returned: 'Returned for correction',
  accepted: 'Accepted',
  accepted_with_deduction: 'Accepted with deduction',
  rejected: 'Rejected',
};
