import type { User } from '../../domain/types';

/**
 * v0.8.1 Back button rules (kept out of the component file for fast refresh and tests).
 * The role's own list page is the fallback when there is no in-app history
 * (direct link, new tab, refresh). Paths are the real routes in App.tsx.
 */
export function roleListPath(user: User | null): string {
  const roles = user?.roles ?? [];
  if (roles.includes('head_accountant')) return '/accounting?tab=head';
  if (roles.includes('accountant')) return '/accounting';
  if (roles.includes('ho')) return '/head-office';
  if (roles.includes('gate_doc') || roles.includes('gate_doc_authority')) return '/documents';
  if (roles.some(r => ['qc_reviewer','qc_manager','plant_head'].includes(r))) return '/qc?tab=submitted';
  if (roles.includes('qc')) return '/qc';
  // F-24 (v0.8.5): the Gate operator and the administrator get their own list pages too.
  if (roles.includes('gate')) return '/gate';
  if (roles.includes('admin')) return '/admin/users';
  return '/home';
}

/** True when the router can step back inside the app. */
export function hasInAppHistory(locationKey: string, historyState: unknown = typeof window !== 'undefined' ? window.history.state : null): boolean {
  const idx = (historyState as { idx?: unknown } | null)?.idx;
  if (typeof idx === 'number') return idx > 0;
  return locationKey !== 'default';
}

/** -1 (step back) when there is history, otherwise the fallback path. Never the current page. */
export function backTarget(opts: { hasHistory: boolean; fallback?: string; user: User | null; pathname: string }): -1 | string {
  if (opts.hasHistory) return -1;
  const target = opts.fallback ?? roleListPath(opts.user);
  const bare = target.split('?')[0];
  return bare === opts.pathname ? '/home' : target;
}
