import type { Capability } from '../../auth/permissions';
import type { RoleCode } from '../../domain/types';

export interface RoleQueueLink {
  label: string;
  to: string;
}

const roleQueues: Record<RoleCode, RoleQueueLink[]> = {
  gate: [{ label: 'Gate queue', to: '/gate' }],
  gate_doc: [{ label: 'Document packages', to: '/documents' }],
  gate_doc_authority: [
    { label: 'Gate queue', to: '/gate' },
    { label: 'Document packages', to: '/documents' },
    { label: 'GRN approvals', to: '/approvals/grn-replacements' },
    { label: 'Plate override approvals', to: '/approvals/plate-overrides' },
  ],
  qc: [{ label: 'QC queue', to: '/qc' }],
  qc_reviewer: [{ label: 'Awaiting QC decision', to: '/qc?tab=submitted' }],
  qc_manager: [{ label: 'Awaiting QC decision', to: '/qc?tab=submitted' }],
  plant_head: [{ label: 'QC decision queue', to: '/qc?tab=submitted' }],
  ho: [{ label: 'Head Office inbox', to: '/head-office' }],
  accountant: [{ label: 'Accounting queue', to: '/accounting' }],
  head_accountant: [{ label: 'Accounting queue', to: '/accounting' }],
  admin: [{ label: 'User administration', to: '/admin/users' }],
};

export function roleQueueLinks(roles: RoleCode[]): RoleQueueLink[] {
  const links = roles.flatMap((role) => roleQueues[role]);
  return [...new Map(links.map((link) => [link.to, link])).values()];
}

export interface NavItem {
  to: string;
  label: string;
  /** Shown when the user has ANY of these capabilities. */
  caps: Capability[];
  end?: boolean;
}

/** One flat menu, in the order work moves through the mill. */
export const navItems: NavItem[] = [
  { to: '/gate', label: 'Gate', caps: ['receiving.create'], end: true },
  { to: '/receiving/new', label: 'New receiving', caps: ['receiving.create'] },
  { to: '/receiving', label: 'Register', caps: ['receiving.view'], end: true },
  { to: '/gate/follow-up', label: 'Tare, exit, GRN', caps: ['gate.followup'] },
  { to: '/approvals/grn-replacements', label: 'GRN approvals', caps: ['erp.plant_head_approval'] },
  { to: '/approvals/plate-overrides', label: 'Plate override approvals', caps: ['plate.override.view'] },
  { to: '/qc', label: 'QC queue', caps: ['qc.measure', 'qc.decide'], end: true },
  { to: '/documents', label: 'Documents', caps: ['docs.prepare'] },
  { to: '/head-office', label: 'HO inbox', caps: ['ho.inbox'] },
  { to: '/erp-milestones', label: 'ERP milestones', caps: ['ho.inbox'] },
  { to: '/accounting', label: 'Accounting', caps: ['accounting.inbox'] },
  { to: '/overview', label: 'Overview', caps: ['overview.view'] },
  { to: '/admin/master', label: 'Master review', caps: ['admin.users'] },
  { to: '/admin/users', label: 'Users', caps: ['admin.users'] },
];
