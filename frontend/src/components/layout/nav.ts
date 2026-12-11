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
  /** Short label for the phone/tablet tab bar. */
  short?: string;
  /** Shown when the user has ANY of these capabilities. */
  caps: Capability[];
  end?: boolean;
}

/** One flat menu, in the order work moves through the mill. */
export const navItems: NavItem[] = [
  { to: '/gate', label: 'Gate', short: 'Gate', caps: ['receiving.create'], end: true },
  { to: '/receiving/new', label: 'New receiving', short: 'New', caps: ['receiving.create'] },
  { to: '/receiving', label: 'Register', short: 'Register', caps: ['receiving.view'], end: true },
  { to: '/gate/follow-up', label: 'Tare, exit, GRN', short: 'Tare/Exit', caps: ['gate.followup'] },
  { to: '/approvals/grn-replacements', label: 'GRN approvals', short: 'GRN', caps: ['erp.plant_head_approval'] },
  { to: '/approvals/plate-overrides', label: 'Plate override approvals', short: 'Plates', caps: ['plate.override.view'] },
  { to: '/qc', label: 'QC queue', short: 'QC', caps: ['qc.measure', 'qc.decide'], end: true },
  { to: '/documents', label: 'Documents', short: 'Docs', caps: ['docs.prepare'] },
  { to: '/head-office', label: 'HO inbox', short: 'HO', caps: ['ho.inbox'] },
  { to: '/erp-milestones', label: 'ERP milestones', short: 'ERP', caps: ['ho.inbox'] },
  { to: '/accounting', label: 'Accounting', short: 'Accounts', caps: ['accounting.inbox'] },
  { to: '/overview', label: 'Overview', short: 'Reports', caps: ['overview.view'] },
  { to: '/admin/master', label: 'Master review', short: 'Master', caps: ['admin.users'] },
  { to: '/admin/users', label: 'Users', short: 'Users', caps: ['admin.users'] },
];

/** A nav item is active on its own page and, unless `end`, on pages below it. */
export function isNavActive(item: NavItem, pathname: string): boolean {
  return item.end ? pathname === item.to : pathname === item.to || pathname.startsWith(`${item.to}/`);
}

/**
 * Put the pages a person works with first (their Home cards), then the rest in
 * workflow order. Unknown paths are ignored; every nav item appears exactly once.
 */
export function orderNavItems(items: NavItem[], priorityPaths: readonly string[]): NavItem[] {
  const byTo = new Map(items.map((item) => [item.to, item]));
  const out: NavItem[] = [];
  const seen = new Set<string>();
  for (const path of priorityPaths) {
    const item = byTo.get(path);
    if (item && !seen.has(item.to)) { seen.add(item.to); out.push(item); }
  }
  for (const item of items) {
    if (!seen.has(item.to)) { seen.add(item.to); out.push(item); }
  }
  return out;
}

/**
 * The tabs kept on the phone/tablet bar. `max` counts nav slots, not Home.
 * The page being viewed takes the last slot if it is not already visible.
 */
export function primaryNavItems(items: NavItem[], pathname: string, max: number): NavItem[] {
  const picked = items.slice(0, Math.max(0, max));
  const active = items.find((item) => isNavActive(item, pathname));
  if (active && picked.length > 0 && !picked.some((item) => item.to === active.to)) {
    picked[picked.length - 1] = active;
  }
  return picked;
}
