import type { AccountingCheckEntry, AccountingChecks } from '../../domain/types';

/**
 * The three accountant checks as the screen holds them, built from the server's entry.
 * F-12 (v0.8.4): AccountingCase re-runs this whenever the package version changes (return,
 * correction, conflict reload), so the panel never keeps stale local marks.
 */
const pending = (type: 'bill_passed' | 'gst_checked' | 'tds_checked') => ({ type, status: 'pending' as const, note: null, checkedBy: null, checkedAt: null });
export function syncChecks(entry?: AccountingCheckEntry): AccountingChecks {
  const map = new Map((entry?.checks ?? []).map((c) => [c.type, c]));
  return { checks: [map.get('bill_passed') ?? pending('bill_passed'), map.get('gst_checked') ?? pending('gst_checked'), map.get('tds_checked') ?? pending('tds_checked')] };
}
