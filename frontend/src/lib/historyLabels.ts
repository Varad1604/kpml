import type { DocCategory, ErpMilestoneType, QcStatus } from '../domain/types';
import { docCategoryMeta, erpMilestoneMeta, qcStatusMeta } from '../domain/status';

const LABELS: Record<string, string> = {
  erp_automation: 'DataMan sync', item_na_approved: 'Not applicable approved',
  manual_staff_confirmation: 'Entered by staff', app: 'App',
  created: 'Truck entry recorded', gate_confirmed: 'Gate entry confirmed', corrected: 'Details corrected',
  tare_recorded: 'Empty weight recorded', exit_recorded: 'Truck let out', grn_recorded: 'GRN No. recorded', handwritten_grn_recorded: 'Handwritten GRN recorded',
  grn_replacement_requested: 'Official GRN sent for approval', grn_replacement_rejected: 'Official GRN not approved',
  plate_format_override: 'Vehicle No. accepted by supervisor',
  qc_submitted: 'QC readings submitted', qc_draft_saved: 'QC draft saved', qc_reviewed: 'QC decision recorded',
  package_created: 'Package created', package_updated: 'Package details updated',
  file_attached: 'PDF attached', file_removed: 'PDF removed', item_not_applicable: 'Document marked not applicable', item_applicability_restored: 'Document restored to checklist',
  mark_ready: 'Marked ready for authority check', back_to_draft: 'Sent back to the Gate', submit_to_ho: 'Sent to Head Office',
  start_review: 'Checking started at Head Office', request_correction: 'Head Office asked for a correction',
  verify: 'Verified by Head Office', return_to_ho: 'Sent back to Head Office', return_to_accountant: 'Returned to the Accountant',
  approve_accounting: 'Accounting approved', post_bill: 'Bill marked posted',
  ho_check: 'Document checked by Head Office', erp_milestone: 'DataMan milestone', reminder_sent: 'Plant Head reminder logged',
};

export function historyLabel(value = ''): string {
  if (Object.prototype.hasOwnProperty.call(LABELS, value)) return LABELS[value]!;
  return value.replace(/\b[a-zA-Z0-9]+(?:_[a-zA-Z0-9]+)+\b/g, code => {
    const label = code.replace(/_/g, ' ');
    return LABELS[code] ?? label.charAt(0).toUpperCase() + label.slice(1);
  });
}

export function historyDetail(detail: string): string {
  const words: Record<string,(v: string) => string> = {
    category: v => docCategoryMeta[v as DocCategory]?.label ?? historyLabel(v),
    type: v => erpMilestoneMeta[v as ErpMilestoneType]?.short ?? historyLabel(v),
    outcome: v => (qcStatusMeta[v as QcStatus]?.label ?? historyLabel(v)).replace(/^QC /, '').replace(/^./, c => c.toUpperCase()),
    millChecksConfirmed: v => v === 'true' ? 'Mill checks confirmed' : 'Mill checks not confirmed',
    action: v => ({ confirm: 'confirmed', reverse: 'reversed' } as Record<string,string>)[v] ?? historyLabel(v),
    check: v => ({ ok: 'in order', issue: 'issue found', unchecked: 'not checked' } as Record<string,string>)[v] ?? historyLabel(v),
  };
  if (/^(?:\w+=\S+)(?: +\w+=\S+)*$/.test(detail)) {
    return detail.split(/ +/).flatMap(part => {
      const split = part.indexOf('=');
      const key = part.slice(0, split), value = part.slice(split + 1);
      return /_id$/i.test(key) ? [] : [words[key]?.(value) ?? historyLabel(value)];
    }).join(' \u00b7 ');
  }
  return historyLabel(detail.replace(/\b(\w+)=([^\s]*)/g, (_, key: string, value: string) =>
    /_id$/i.test(key) ? '' : words[key]?.(value) ?? value)).trim();
}
