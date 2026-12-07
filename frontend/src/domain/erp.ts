import type { DocumentPackageView, ErpMilestoneType } from './types';

/**
 * F-25 (v0.8.5): read a DataMan milestone by its type, never by its position in the array
 * (the server is free to send the three milestones in any order).
 */
export function milestoneStatus(p: Pick<DocumentPackageView, 'erp'>, type: ErpMilestoneType): 'pending' | 'confirmed' {
  return p.erp.find((m) => m.type === type)?.status === 'confirmed' ? 'confirmed' : 'pending';
}
export const plantHeadStatus = (p: Pick<DocumentPackageView, 'erp'>) => milestoneStatus(p, 'plant_head_grn_approval');
