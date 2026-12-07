import type { DocCategory, ErpMilestoneType, QcStatus, TimelineEvent } from '../../domain/types';
import { docCategoryMeta, erpMilestoneMeta, qcStatusMeta } from '../../domain/status';
import { formatDateTime } from '../../lib/format';

/** How the history reads a stored action code; anything else is shown as stored. */
const ACTION_NAMES: Record<string, string> = {
  created: 'Truck entry recorded', gate_confirmed: 'Gate entry confirmed', corrected: 'Details corrected',
  tare_recorded: 'Empty weight recorded', exit_recorded: 'Truck let out', grn_recorded: 'GRN No. recorded', handwritten_grn_recorded: 'Handwritten GRN recorded',
  qc_submitted: 'QC readings submitted', qc_draft_saved: 'QC draft saved', qc_reviewed: 'QC decision recorded',
  package_created: 'Package created', package_updated: 'Package details updated',
  file_attached: 'PDF attached', file_removed: 'PDF removed', item_not_applicable: 'Document marked not applicable', item_applicability_restored: 'Document restored to checklist',
  mark_ready: 'Marked ready for authority check', back_to_draft: 'Sent back to the Gate', submit_to_ho: 'Sent to Head Office',
  start_review: 'Checking started at Head Office', request_correction: 'Head Office asked for a correction',
  verify: 'Verified by Head Office', return_to_ho: 'Sent back to Head Office', return_to_accountant: 'Returned to the Accountant',
  approve_accounting: 'Accounting approved', post_bill: 'Bill marked posted',
  ho_check: 'Document checked by Head Office', erp_milestone: 'DataMan milestone', reminder_sent: 'Plant Head reminder logged',
};

const capitalize = (s: string) => (s ? s[0]!.toUpperCase() + s.slice(1) : s);

/** `key=value` details the API stores, in words. Any other detail is shown as stored. */
function detailText(detail: string): string {
  const pairs: [string, string][] = [];
  for (const part of detail.split(' ')) {
    const at = part.indexOf('=');
    if (at < 1 || at === part.length - 1) return detail;
    pairs.push([part.slice(0, at), part.slice(at + 1)]);
  }
  const words: Record<string, (value: string) => string> = {
    category: (v) => docCategoryMeta[v as DocCategory]?.label ?? v,
    outcome: (v) => capitalize(qcStatusMeta[v as QcStatus]?.label.replace(/^QC /, '') ?? v),
    millChecksConfirmed: (v) => (v === 'true' ? 'mill checks confirmed' : 'mill checks not confirmed'),
    type: (v) => erpMilestoneMeta[v as ErpMilestoneType]?.short ?? v,
    action: (v) => ({ confirm: 'confirmed', reverse: 'reversed' } as Record<string, string>)[v] ?? v,
    check: (v) => ({ ok: 'in order', issue: 'issue found', unchecked: 'not checked' } as Record<string, string>)[v] ?? v,
  };
  return pairs.map(([key, value]) => words[key]?.(value) ?? `${key}: ${value}`).join(' · ');
}

/** History as a plain ruled list, time in mono on the left. */
export function Timeline({ events }: { events: TimelineEvent[] }) {
  if (!events.length) return <p className="text-[16px] text-muted">Nothing recorded yet.</p>;
  return (
    <ol className="@container border-t border-rule text-[15px]">
      {events.map((e) => (
        <li key={e.id} className="border-b border-rule py-2.5 @[520px]:grid @[520px]:grid-cols-[190px_minmax(0,1fr)] @[520px]:gap-4">
          <p className="pt-px font-mono text-[15px] text-muted">{formatDateTime(e.at)}</p>
          <div className="min-w-0">
          <p className="mt-0.5 font-medium text-ink @[520px]:mt-0">{ACTION_NAMES[e.action] ?? e.action}</p>
          {e.detail && <p className="mt-0.5 text-ink-soft">{detailText(e.detail)}</p>}
          <p className="mt-0.5 text-[16px] text-muted">
            {e.actor}
            {e.source === 'manual_staff_confirmation' && ' · entered by staff, not from ERP'}
          </p>
          </div>
        </li>
      ))}
    </ol>
  );
}
