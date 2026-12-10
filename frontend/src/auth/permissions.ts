/**
 * UI visibility only. The BACKEND is authoritative (03 §1, KPM-NFR-003); the mock adapter
 * enforces the same table so permission-denied paths can be demonstrated.
 * Grants follow the candidate matrix in 03 §2 ("Y" rows, plus a few "R" view rows).
 * D-03 (decided 2026-11-03): the QC Operator records the readings and makes the final QC decision.
 */
import type { RoleCode, User } from '../domain/types';
import matrixJson from './role-matrix.json';
import { biText, type BiLabel } from '../lib/i18n';
import { config } from '../config';

export type Capability =
  | 'receiving.view'
  | 'receiving.create'
  | 'receiving.edit'
  | 'grn.exception.resolve'
  | 'grn.exception.view'
  | 'plate.override.view'
  | 'gate.followup'      // tare, physical exit, GRN reference
  | 'qc.queue.view'
  | 'qc.measure'
  | 'qc.decide'         // final QC decision (accept / accept with deduction / return / reject)
  | 'overview.view'
  | 'docs.prepare'       // build checklist, attach PDFs
  | 'docs.submit'        // authorise and send package to HO (Pathak/Kishore role)
  | 'ho.inbox'           // view HO inbox and PDFs
  | 'ho.review'          // verify documents / request corrections
  | 'erp.reminder'
  | 'erp.confirm'             // record staff-confirmed DataMan milestones and reminders (HO)
  | 'erp.plant_head_approval' // Document Authority: confirm Plant Head GRN approval
  | 'erp.purchase_voucher'    // Head Office: confirm purchase voucher
  | 'erp.final_posting'       // Head Accountant: confirm final posting (after approve)
  | 'accounting.inbox'        // view the accounting queue and packages in accounting states
  | 'accounting.review'  // Accountant: start accounting, hand over, correct with reason
  | 'accounting.approve' // Head Accountant: approve or return to the Accountant
  | 'accounting.post'    // Head Accountant: post the bill (final internal state)
  | 'docs.return'
  | 'receiving.csv'
  | 'docs.read'
  | 'admin.users';

// The Rust API embeds the same role-matrix.json file.
const UI_CAPABILITIES: readonly Capability[] = [
  'receiving.view', 'receiving.create', 'receiving.edit', 'gate.followup', 'grn.exception.resolve', 'grn.exception.view', 'qc.queue.view', 'qc.measure', 'qc.decide', 'overview.view',
  'docs.prepare', 'docs.submit', 'ho.inbox', 'ho.review', 'erp.reminder', 'erp.confirm', 'erp.plant_head_approval', 'erp.purchase_voucher', 'erp.final_posting',
  'accounting.inbox', 'accounting.review', 'accounting.approve', 'accounting.post', 'docs.return', 'receiving.csv', 'docs.read', 'admin.users',
];
export const roleMatrix = matrixJson as { version: string; roles: Record<RoleCode, string[]> };
const grants = Object.fromEntries(Object.entries(roleMatrix.roles).map(([role, caps]) => [role, caps.filter((cap): cap is Capability => (UI_CAPABILITIES as readonly string[]).includes(cap))])) as Record<RoleCode, Capability[]>;

export const ALL_ROLES: RoleCode[] = ['gate', 'gate_doc', 'gate_doc_authority', 'qc', 'qc_reviewer', 'qc_manager', 'plant_head', 'ho', 'accountant', 'head_accountant', 'admin']
  .filter((role) => !config.isMock || !['qc_reviewer','qc_manager','plant_head'].includes(role)) as RoleCode[];

export function capsFor(role: RoleCode): Capability[] {
  if (config.isMock && role === 'qc') return [...grants.qc, 'qc.decide'];
  return grants[role];
}

/** S7-1: roles the API lets override "vehicle already inside" with a reason (mirrors PLATE_OVERRIDE_ROLES). */
export const PLATE_OVERRIDE_ROLES: readonly RoleCode[] = ['gate_doc_authority', 'admin'];
export function canOverrideOpenPlate(user: User | null): boolean {
  return !!user && user.active !== false && user.roles.some((r) => PLATE_OVERRIDE_ROLES.includes(r));
}

export function can(user: User | null, cap: Capability): boolean {
  if (cap === 'plate.override.view') return canOverrideOpenPlate(user);
  if (cap === 'overview.view' && user?.overviewAllowed !== undefined) return user.active && user.overviewAllowed;
  return !!user && user.active !== false && user.roles.some((r) => capsFor(r)?.includes(cap));
}

/**
 * F-19 (v0.8.5): every role and capability label in English and Marathi (was a mix of English,
 * Marathi, Hindi spellings and a garbled "रecord"; gate_doc and gate_doc_authority shared one label).
 */
export const roleLabels: Record<RoleCode, BiLabel> = {
  gate: { en: 'Gate Operator', mr: 'गेट ऑपरेटर' },
  gate_doc: { en: 'Document Operator', mr: 'डॉक्युमेंट ऑपरेटर' },
  gate_doc_authority: { en: 'Gate Operator + Document Authority', mr: 'गेट ऑपरेटर + डॉक्युमेंट अथॉरिटी' },
  qc_manager: { en: "QC Manager", mr: "गुणवत्ता व्यवस्थापक" },
  plant_head: { en: "Plant Head", mr: "प्रकल्प प्रमुख" },
  qc_reviewer: { en: 'QC Reviewer', mr: 'गुणवत्ता परीक्षक' },
  qc: { en: 'QC Operator', mr: 'क्यूसी ऑपरेटर' },
  ho: { en: 'Head Office Accounts', mr: 'मुख्य कार्यालय लेखा' },
  accountant: { en: 'Accountant', mr: 'लेखापाल' },
  head_accountant: { en: 'Head Accountant', mr: 'मुख्य लेखापाल' },
  admin: { en: 'System Admin', mr: 'सिस्टम ॲडमिन' },
};
/** "English / मराठी" text for places that need a plain string (lists, aria labels). */
export const roleLabel = Object.fromEntries(Object.entries(roleLabels).map(([role, label]) => [role, biText(label)])) as Record<RoleCode, string>;

export function accountDisplayName(user: User): string {
  if (user.username === 'qc-reviewer' && user.roles.includes('qc_reviewer') && user.displayName === 'QC Reviewer / Manager') {
    return roleLabels.qc_reviewer.en;
  }
  return user.displayName;
}

export const capabilityLabels: Record<Capability, BiLabel> = {
  'receiving.view': { en: 'View receiving register', mr: 'आवक नोंदवही पाहा' },
  'receiving.create': { en: 'Create receiving visit', mr: 'नवीन आवक नोंद करा' },
  'receiving.edit': { en: 'Correct Gate details (with reason)', mr: 'गेट तपशील दुरुस्त करा (कारणासह)' },
  'grn.exception.resolve': { en: 'Resolve GRN before QC exceptions', mr: 'QC पूर्वीच्या GRN अपवादांचे निराकरण करा' },
  'grn.exception.view': { en: 'View GRN before QC exceptions', mr: 'QC पूर्वीचे GRN अपवाद पहा' },
  'plate.override.view': { en: 'View plate override approvals', mr: 'वाहन क्रमांक मंजुरी पहा' },
  'gate.followup': { en: 'Record tare, exit and GRN reference', mr: 'रिकामे वजन, बाहेर जाणे आणि GRN संदर्भ नोंदवा' },
  'qc.queue.view': { en: 'View QC queue', mr: 'QC रांग पाहा' },
  'qc.measure': { en: 'Enter QC readings', mr: 'QC मोजमाप नोंदवा' },
  'qc.decide': { en: 'Record the final QC decision', mr: 'अंतिम QC निर्णय नोंदवा' },
  'overview.view': { en: 'View operations overview', mr: 'कामकाज आढावा पाहा' },
  'docs.prepare': { en: 'Prepare document checklist', mr: 'कागदपत्र यादी तयार करा' },
  'docs.submit': { en: 'Authorise and send package to HO', mr: 'पॅकेज मंजूर करून मुख्य कार्यालयाकडे पाठवा' },
  'ho.inbox': { en: 'View Head Office inbox and PDFs', mr: 'मुख्य कार्यालय इनबॉक्स आणि PDF पाहा' },
  'ho.review': { en: 'Verify documents / request corrections', mr: 'कागदपत्रे पडताळा / दुरुस्ती मागा' },
  'erp.reminder': { en: 'Log Plant Head reminders', mr: 'प्लांट हेड स्मरणपत्रे नोंदवा' },
  'erp.confirm': { en: 'Record staff-confirmed DataMan milestones and reminders (HO)', mr: 'कर्मचाऱ्यांनी निश्चित केलेले DataMan टप्पे आणि स्मरणपत्रे नोंदवा (मुख्य कार्यालय)' },
  'erp.plant_head_approval': { en: 'Confirm Plant Head GRN approval (DataMan)', mr: 'प्लांट हेड GRN मंजुरी निश्चित करा (DataMan)' },
  'erp.purchase_voucher': { en: 'Confirm purchase voucher (DataMan)', mr: 'खरेदी व्हाउचर निश्चित करा (DataMan)' },
  'erp.final_posting': { en: 'Confirm final posting (DataMan, after approval)', mr: 'अंतिम पोस्टिंग निश्चित करा (DataMan, मंजुरीनंतर)' },
  'accounting.inbox': { en: 'View the accounting queue and packages', mr: 'लेखा रांग आणि पॅकेजेस पाहा' },
  'accounting.review': { en: 'Start accounting and hand over to the Head Accountant', mr: 'लेखा सुरू करा आणि मुख्य लेखापालांकडे सुपूर्द करा' },
  'accounting.approve': { en: 'Approve accounting or return it to the Accountant', mr: 'लेखा मंजूर करा किंवा लेखापालांकडे परत पाठवा' },
  'accounting.post': { en: 'Post the bill (final accounting state)', mr: 'बिल पोस्ट करा (अंतिम लेखा स्थिती)' },
  'docs.return': { en: 'Return documents to draft', mr: 'कागदपत्रे मसुद्याकडे परत पाठवा' },
  'docs.read': { en: 'Open bill documents', mr: 'बिल कागदपत्रे उघडा' },
  'receiving.csv': { en: 'Export receiving CSV', mr: 'आवक CSV निर्यात करा' },
  'admin.users': { en: 'Administer users and roles', mr: 'वापरकर्ते आणि भूमिका व्यवस्थापित करा' },
};

/** Every role lands on its Home screen (role job cards). Old role pages stay reachable. */
export function landingPath(_user: User): string {
  return '/home';
}
