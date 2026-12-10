import type { ComponentType } from 'react';
import {
  BarChart3, Calculator, ClipboardCheck, DoorOpen, FileText, FlaskConical, Inbox, ListChecks, Receipt, Scale, Send, Stamp, Truck, Users, type LucideProps,
} from 'lucide-react';
import { can, type Capability } from '../../auth/permissions';
import { cardCapability } from '../../auth/routeCaps';
import type { RoleCode, User } from '../../domain/types';

/** F-30 (v0.8.5): the Home card table and its capability filter, outside the component file. */
export type CountKey =
  | 'today' | 'needsTare' | 'readyExit' | 'grnPending' | 'qcWaiting' | 'qcDecide' | 'grnExceptions'
  | 'docsPrep' | 'docsSend' | 'docsFix' | 'hoCases' | 'erpPending' | 'activeUsers' | 'onPremises'
  | 'acctNew' | 'acctMine' | 'acctHead' | 'acctPost';

export interface HomeCard {
  id: string; title: string; desc: string; to: string; icon: ComponentType<LucideProps>;
  count?: CountKey; countText?: (n: number) => string;
  /** A job that needs more than opening its page (e.g. the QC decision). */
  cap?: Capability;
}
export const waiting = (n: number) => `${n} waiting`;

/** 2–4 large job cards per role; secondary links stay small. */
const reviewerCards: { main: HomeCard[]; more: HomeCard[] } = {
    main: [
      { id: 'qcd', title: 'QC decisions to make', desc: 'Review the readings submitted for this truck.', to: '/qc?tab=submitted', icon: ClipboardCheck, count: 'qcDecide', countText: waiting },
    ],
    more: [
      { id: 'reg', title: 'All trucks', desc: '', to: '/receiving', icon: ListChecks },
      { id: 'ov', title: 'Overview', desc: '', to: '/overview', icon: BarChart3 },
    ],
  };

const cardsByRole: Record<RoleCode, { main: HomeCard[]; more: HomeCard[] }> = {
  gate: {
    main: [
      { id: 'new', title: 'New truck', desc: 'Pick the truck from DataMan and confirm.', to: '/receiving/new', icon: Truck, count: 'today', countText: (n) => `${n} today` },
      { id: 'tare', title: 'Weigh empty truck', desc: 'Record tare before QC if needed; exit waits for a final QC decision.', to: '/gate/follow-up?tab=needs_tare', icon: Scale, count: 'needsTare', countText: waiting },
      { id: 'exit', title: 'Let truck out', desc: 'Weighed truck is ready to leave the mill.', to: '/gate/follow-up?tab=ready_exit', icon: DoorOpen, count: 'readyExit', countText: waiting },
      { id: 'grn', title: 'Enter GRN No.', desc: 'Confirm the GRN number read from DataMan.', to: '/gate/follow-up?tab=grn_pending', icon: Receipt, count: 'grnPending', countText: waiting },
    ],
    more: [
      { id: 'reg', title: 'All trucks', desc: '', to: '/receiving', icon: ListChecks },
      { id: 'ov', title: 'Overview', desc: '', to: '/overview', icon: BarChart3 },
    ],
  },
  // Gate work first, then the document work: this role does every Gate screen of role 1 and
  // every Document screen of role 2. The cards follow the capabilities, so each half shows
  // only when the role matrix grants it.
  gate_doc_authority: {
    main: [
      { id: 'new', title: 'New truck', desc: 'Pick the truck from DataMan and confirm.', to: '/receiving/new', icon: Truck, count: 'today', countText: (n) => `${n} today` },
      { id: 'tare', title: 'Weigh empty truck', desc: 'Record tare before QC if needed; exit waits for a final QC decision.', to: '/gate/follow-up?tab=needs_tare', icon: Scale, count: 'needsTare', countText: waiting },
      { id: 'exit', title: 'Let truck out', desc: 'Weighed truck is ready to leave the mill.', to: '/gate/follow-up?tab=ready_exit', icon: DoorOpen, count: 'readyExit', countText: waiting },
      { id: 'grn', title: 'Enter GRN No.', desc: 'Confirm the GRN number read from DataMan.', to: '/gate/follow-up?tab=grn_pending', icon: Receipt, count: 'grnPending', countText: waiting },
      { id: 'dprep', title: 'Documents to prepare', desc: 'Attach the papers for each supplier invoice.', to: '/documents', icon: FileText, count: 'docsPrep', countText: waiting },
      { id: 'dsend', title: 'Check and send to Head Office', desc: 'Packages ready for your check.', to: '/documents?tab=ready', icon: Send, count: 'docsSend', countText: waiting },
      { id: 'dfix', title: 'Corrections asked by HO', desc: 'Head Office sent a package back.', to: '/documents?tab=fix', icon: ListChecks, count: 'docsFix', countText: waiting },
    ],
    more: [
      { id: 'reg', title: 'All trucks', desc: '', to: '/receiving', icon: ListChecks },
      { id: 'ov', title: 'Overview', desc: '', to: '/overview', icon: BarChart3 },
    ],
  },
  qc: {
    main: [
      { id: 'qcq', title: 'Trucks waiting for QC', desc: 'Take a sample and enter the readings.', to: '/qc', icon: FlaskConical, count: 'qcWaiting', countText: waiting },
      // The decision is the reviewer's where the role has no qc.decide (live role `qc`).
      { id: 'qcd', title: 'QC decisions to make', desc: 'Readings are in. Accept, deduct, re-check or reject.', to: '/qc?tab=submitted', icon: ClipboardCheck, count: 'qcDecide', countText: waiting, cap: 'qc.decide' },
    ],
    more: [
      { id: 'reg', title: 'All trucks', desc: '', to: '/receiving', icon: ListChecks },
      { id: 'ov', title: 'Overview', desc: '', to: '/overview', icon: BarChart3 },
    ],
  },
  qc_reviewer: reviewerCards,
  qc_manager: {
    ...reviewerCards,
    main: [
      ...reviewerCards.main,
      { id: 'qcq', title: 'Trucks waiting for QC', desc: 'View trucks waiting for a sample.', to: '/qc', icon: FlaskConical, count: 'qcWaiting', countText: waiting },
      { id: 'grn-exceptions', title: 'GRN before QC exceptions', desc: 'View current truck exceptions.', to: '/receiving/grn-qc-exceptions', icon: Receipt,
        cap: 'grn.exception.view', count: 'grnExceptions', countText: (n) => `${n} current` },
    ],
  },
  plant_head: reviewerCards,
  gate_doc: {
    main: [
      { id: 'dprep', title: 'Documents to prepare', desc: 'Attach the papers for each supplier invoice.', to: '/documents', icon: FileText, count: 'docsPrep', countText: waiting },
      { id: 'dsend', title: 'Check and send to Head Office', desc: 'Packages ready for your check.', to: '/documents?tab=ready', icon: Send, count: 'docsSend', countText: waiting },
      { id: 'dfix', title: 'Corrections asked by HO', desc: 'Head Office sent a package back.', to: '/documents?tab=fix', icon: ListChecks, count: 'docsFix', countText: waiting },
    ],
    more: [
      { id: 'reg', title: 'All trucks', desc: '', to: '/receiving', icon: ListChecks },
      { id: 'ov', title: 'Overview', desc: '', to: '/overview', icon: BarChart3 },
    ],
  },
  ho: {
    main: [
      { id: 'hoc', title: 'Cases to check', desc: 'Document packages sent by the gate.', to: '/head-office', icon: Inbox, count: 'hoCases', countText: waiting },
      { id: 'erp', title: 'DataMan steps', desc: 'Plant Head approval, voucher and posting.', to: '/erp-milestones', icon: ClipboardCheck, count: 'erpPending', countText: (n) => `${n} pending` },
      { id: 'rep', title: 'Reports', desc: 'Today at the mill, in numbers.', to: '/overview', icon: BarChart3 },
    ],
    more: [{ id: 'reg', title: 'All trucks', desc: '', to: '/receiving', icon: ListChecks }],
  },
  accountant: {
    main: [
      { id: 'acct-new', title: 'New from Head Office', desc: 'Verified packages waiting for accounting.', to: '/accounting?tab=new', icon: Inbox, count: 'acctNew', countText: waiting },
      { id: 'acct-mine', title: 'Continue accounting', desc: 'Packages you are checking now.', to: '/accounting?tab=accountant', icon: Calculator, count: 'acctMine', countText: waiting },
    ],
    more: [
      { id: 'acct-posted', title: 'Posted bills', desc: '', to: '/accounting?tab=posted', icon: Receipt },
      { id: 'reg', title: 'All trucks', desc: '', to: '/receiving', icon: ListChecks },
      { id: 'ov', title: 'Overview', desc: '', to: '/overview', icon: BarChart3 },
    ],
  },
  head_accountant: {
    main: [
      { id: 'acct-head', title: 'To approve', desc: 'The Accountant handed these over.', to: '/accounting?tab=head', icon: ClipboardCheck, count: 'acctHead', countText: waiting },
      { id: 'acct-post', title: 'Ready to post', desc: 'Approved packages waiting for the bill.', to: '/accounting?tab=approved', icon: Stamp, count: 'acctPost', countText: waiting },
    ],
    more: [
      { id: 'acct-new', title: 'New from Head Office', desc: '', to: '/accounting?tab=new', icon: Inbox },
      { id: 'acct-posted', title: 'Posted bills', desc: '', to: '/accounting?tab=posted', icon: Receipt },
      { id: 'ov', title: 'Overview', desc: '', to: '/overview', icon: BarChart3 },
    ],
  },
  admin: {
    main: [
      { id: 'users', title: 'Users', desc: 'Add people, set roles, reset passwords.', to: '/admin/users', icon: Users, count: 'activeUsers', countText: (n) => `${n} active` },
      { id: 'rep', title: 'Reports', desc: 'Operations overview and CSV export.', to: '/overview', icon: BarChart3 },
      { id: 'hoc', title: 'Head Office inbox', desc: 'Document packages at Head Office.', to: '/head-office', icon: Inbox, count: 'hoCases', countText: waiting },
      { id: 'reg', title: 'All trucks', desc: 'Every truck, newest first.', to: '/receiving', icon: Truck, count: 'onPremises', countText: (n) => `${n} inside` },
    ],
    more: [],
  },
};

/** Cards for every role the user holds, de-duplicated, each behind its page's capability (F-08). */
export function homeCardsFor(user: User) {
  const seen = new Set<string>();
  const allowed = (c: HomeCard) => can(user, cardCapability(c.to)) && (!c.cap || can(user, c.cap));
  const pick = (list: HomeCard[]) => list.filter((c) => allowed(c) && !seen.has(c.id) && seen.add(c.id));
  const main = pick(user.roles.flatMap((r) => cardsByRole[r]?.main ?? []));
  const more = pick(user.roles.flatMap((r) => cardsByRole[r]?.more ?? []));
  return { main, more };
}

