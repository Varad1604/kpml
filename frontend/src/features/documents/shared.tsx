import { isDataManApproved, uniqueDataManBill } from './DataManPackageSources';
import { useAuth } from '../../auth/AuthContext';
import { can } from '../../auth/permissions';
import { useEffect, useRef, useState } from 'react';
import { Link } from 'react-router-dom';
import { api } from '../../api';
import { config } from '../../config';
import { useWrite } from '../../hooks/useWrite';
import { deriveNet, formatDecimal } from '../../domain/decimal';
import { plantHeadStatus } from '../../domain/erp';
import { ERP_ORDER, ERP_TRACKED, REQUIRED_DOCUMENT_CATEGORIES, docCategoryMeta, erpMilestoneMeta, statusMeta } from '../../domain/status';
import type { DataManPackageRecord, DocCategory, DocumentItem, DocumentPackageView, ErpMilestoneType } from '../../domain/types';
import { formatBytes, formatDateTime, fromIstInput, toIstInput } from '../../lib/format';
import { ExitTag, QcTag, Tag } from '../../components/ui/StatusTag';
import { Button } from '../../components/ui/Button';
import { buttonClasses } from '../../components/ui/buttonClasses';
import { dialogCls } from '../../components/ui/ConfirmDialog';
import { Alert, Note } from '../../components/ui/States';
import { Card, ReadOnlyItem, TableWrap, kvGrid } from '../../components/ui/Layout';
import { TextAreaField, TextField } from '../../components/ui/Field';
import { CheckboxField, FormDialog } from '../../components/ui/Dialog';
import { WriteError } from '../../components/ui/WriteError';
import { cn } from '../../components/ui/cn';
import { L } from '../../lib/i18n';
import { Bi } from '../../components/ui/Bi';
import { DM_BADGE, FromDataMan, QuickReasons } from '../dataman/DataManBits';

/** Reason chips for marking a document not applicable, reused when the Authority approves the mark (R9-2). */
export const NA_REASON_CHIPS = ['Not issued by the supplier for this load.', 'Not required for this material.', 'Covered by another document in this package.', 'Supplier is exempt (no e-way bill needed).'];
/** R9-2: the server needs an approval note of 10 to 300 characters. */
export const naApprovalNoteOk = (note: string) => { const n = note.trim().length; return n >= 10 && n <= 300; };

export const PackageStatusTag = ({ p }: { p: { status: DocumentPackageView['status'] } }) =>
  <Tag tone={statusMeta(p.status).tone}>{statusMeta(p.status).label}</Tag>;

/** Linked truck entries with the facts HO needs, read-only. */
export function LinkedVisits({ p, linkToVisit }: { p: DocumentPackageView; linkToVisit: boolean }) {
  return (
    <TableWrap>
      <table className="tbl min-w-[620px]">
        <thead><tr>
          <th scope="col">Gate Entry No.</th><th scope="col">Vehicle No.</th><th scope="col" className="num">Net Wt (kg)</th><th scope="col">GRN No.</th><th scope="col">QC</th><th scope="col">Exit</th>
        </tr></thead>
        <tbody>
          {p.visits.map((v) => {
            const net = deriveNet(v.grossWeight, v.tareWeight);
            return (
              <tr key={v.id}>
                <td className="nowrap">{linkToVisit ? <Link to={`/receiving/${v.id}`} className="lnk font-mono">{v.officialGateEntryRef}</Link> : <span className="font-mono">{v.officialGateEntryRef}</span>}</td>
                <td className="nowrap font-mono text-[15px]">{v.vehicleNumber}</td>
                <td className="num font-mono">{net ? formatDecimal(net) : '—'}</td>
                <td className="nowrap">{v.officialGrnRef ? <span className="font-mono">{v.officialGrnRef}</span> : <Tag tone="warning">Pending</Tag>}</td>
                <td><QcTag s={v.qcStatus} /></td>
                <td><ExitTag s={v.exitStatus} /></td>
              </tr>
            );
          })}
        </tbody>
      </table>
    </TableWrap>
  );
}

function FileLink({ f }: { f: DocumentItem['files'][number] }) {
  const { user } = useAuth();
  // http: GET /document-files/{id}/content (server authorises). mock: in-tab blob URL, if still held.
  // B-17 (v0.8.4): an unscanned file is listed with a note and never opened.
  const unscanned = f.scanStatus === 'unscanned';
  const url = can(user, 'docs.read') && !f.synthetic && !unscanned ? api.fileContentUrl(f.id) : null;
  const [view, setView] = useState(false);
  const ref = useRef<HTMLDialogElement>(null);
  useEffect(() => { const d = ref.current; if (!d) return; if (view && !d.open) d.showModal(); if (!view && d.open) d.close(); }, [view]);
  return (
    <span className="flex min-w-0 flex-wrap items-baseline gap-x-2">
      {url ? (
        <button type="button" onClick={() => setView(true)} className="min-h-10 truncate text-left font-mono text-[15px] font-medium text-ink underline decoration-field underline-offset-[3px] hover:decoration-ink sm:min-h-0">{f.name}</button>
      ) : <span className="truncate font-mono text-[15px]">{f.name}</span>}
      {unscanned && <Tag tone="warning"><Bi l={L.scanPending} /></Tag>}
      <span className="shrink-0 font-mono text-[15px] text-muted">{formatBytes(f.sizeBytes)}{f.synthetic ? ', sample file' : url ? '' : config.isMock ? ', file not kept after reload' : ''}</span>
      {url && (
        <dialog ref={ref} aria-label={f.name} onCancel={(e) => { e.preventDefault(); setView(false); }} className={`${dialogCls} h-[88vh] w-[min(96vw,980px)] overflow-hidden`}>
          <div className="flex h-full flex-col">
            <div className="flex items-baseline justify-between gap-3 border-b border-rule px-5 py-3">
              <p className="truncate font-mono text-[16px] font-medium">{f.name}</p>
              <div className="flex shrink-0 items-baseline gap-5">
                <a href={url} target="_blank" rel="noreferrer" className="act text-[15px]">Open in new tab</a>
                <Button size="sm" variant="ghost" onClick={() => setView(false)}>Close</Button>
              </div>
            </div>
            {view && <iframe title={f.name} src={url} className="min-h-0 flex-1 bg-white" />}
          </div>
        </dialog>
      )}
    </span>
  );
}

const stateTag = (i: DocumentItem) => i.state === 'attached' ? <Tag tone="success">Attached</Tag>
  : i.state === 'not_applicable' ? <Tag tone="neutral">Not applicable</Tag> : <Tag tone="warning">Not attached</Tag>;

/**
 * Checklist rows. Gate mode: attach/remove/not-applicable. HO mode: open and mark checked / issue.
 * Rows are candidates from the sample, never hard-required flags.
 */
export function Checklist({ p, mode, editable, onChanged, reviewing }: {
  p: DocumentPackageView; mode: 'gate' | 'ho'; editable: boolean; reviewing?: boolean; onChanged: (msg: string, updated?: DocumentPackageView) => void;
}) {
  const w = useWrite();
  const inputs = useRef<Partial<Record<DocCategory, HTMLInputElement | null>>>({});
  const [removal, setRemoval] = useState<{ category: DocCategory; fileId: string; name: string } | null>(null);
  const [removalReason, setRemovalReason] = useState('');
  const [removalError, setRemovalError] = useState<string>();
  const [na, setNa] = useState<DocCategory | null>(null);
  const [naReason, setNaReason] = useState('');
  const [naErr, setNaErr] = useState<string>();
  const { user } = useAuth();
  const [naApprove, setNaApprove] = useState<DocCategory | null>(null);
  const [naApproveNote, setNaApproveNote] = useState('');
  const [naApproveErr, setNaApproveErr] = useState<string>();
  const [naReject, setNaReject] = useState<DocCategory | null>(null);
  const [naRejectNote, setNaRejectNote] = useState('');
  const [naRejectErr, setNaRejectErr] = useState<string>();
  const [issue, setIssue] = useState<DocCategory | null>(null);
  const [issueNote, setIssueNote] = useState('');
  const [issueErr, setIssueErr] = useState<string>();
  const opts = (k: string) => ({ idempotencyKey: k, expectedVersion: p.version });

  async function attach(category: DocCategory, file: File | undefined) {
    if (!file) return;
    const r = await w.run(`attach-${category}`, (k) => api.attachFile(p.id, { category, file }, opts(k)));
    if (r.ok) onChanged(`${file.name} attached to ${docCategoryMeta[category].label}.`, r.data);
    const el = inputs.current[category];
    if (el) el.value = '';
  }
  async function confirmRemoval() {
    if (!removal) return;
    const reason = removalReason.trim();
    if (!reason) { setRemovalError('Enter why you are removing this file.'); return; }
    const { category, fileId, name } = removal;
    const r = await w.run(`rm-${fileId}`, (key) => api.removeFile(p.id, category, fileId, reason, opts(key)));
    if (r.ok) { onChanged(`${name} removed.`, r.data); setRemoval(null); }
    else if (r.error?.code === 'VALIDATION_FAILED') setRemovalError(r.error.fields.reason);
  }
  async function saveNa() {
    if (!na) return;
    if (!naReason.trim()) { setNaErr('Enter why this document does not apply.'); return; }
    const r = await w.run(`na-${na}`, (k) => api.setNotApplicable(p.id, na, naReason, opts(k)));
    if (r.ok) { onChanged(`${docCategoryMeta[na].label} marked not applicable.`, r.data); setNa(null); }
    else if (r.error?.code === 'VALIDATION_FAILED') setNaErr(r.error.fields.notApplicableReason ?? r.error.fields.reason);
  }
  async function undoNa(category: DocCategory) {
    const r = await w.run(`unna-${category}`, (k) => api.setNotApplicable(p.id, category, null, opts(k)));
    if (r.ok) onChanged(`${docCategoryMeta[category].label} is back on the checklist.`, r.data);
  }
  async function approveNa() {
    if (!naApprove) return;
    const note = naApproveNote.trim();
    // R9-2: the server refuses an approval without a 10-300 character note.
    if (!naApprovalNoteOk(note)) { setNaApproveErr('Enter a note of 10 to 300 characters saying why this paper is not needed.'); return; }
    const category = naApprove;
    const r = await w.run(`naok-${category}`, (k) => api.decideNotApplicable(p.id, category, 'approve', note, opts(k)));
    if (r.ok) { onChanged(`${docCategoryMeta[category].label}: not applicable approved.`, r.data); setNaApprove(null); }
    else if (r.error?.code === 'VALIDATION_FAILED') setNaApproveErr(r.error.fields.note);
  }
  async function rejectNa() {
    if (!naReject) return;
    const note = naRejectNote.trim();
    if (note.length < 10) { setNaRejectErr('Enter a reason of at least 10 characters.'); return; }
    const r = await w.run(`nano-${naReject}`, (k) => api.decideNotApplicable(p.id, naReject, 'reject', note, opts(k)));
    if (r.ok) { onChanged(`${docCategoryMeta[naReject].label} is back on the checklist.`, r.data); setNaReject(null); }
    else if (r.error?.code === 'VALIDATION_FAILED') setNaRejectErr(r.error.fields.note);
  }
  async function check(category: DocCategory, c: 'ok' | 'unchecked') {
    const r = await w.run(`chk-${category}`, (k) => api.hoCheckItem(p.id, category, c, null, opts(k)));
    if (r.ok) onChanged(c === 'ok' ? `${docCategoryMeta[category].label} marked checked.` : `Check cleared.`, r.data);
  }
  async function saveIssue() {
    if (!issue) return;
    if (!issueNote.trim()) { setIssueErr('Describe the issue.'); return; }
    const r = await w.run(`iss-${issue}`, (k) => api.hoCheckItem(p.id, issue, 'issue', issueNote, opts(k)));
    if (r.ok) { onChanged(`Issue noted on ${docCategoryMeta[issue].label}.`, r.data); setIssue(null); }
  }

  return (
    <>
      <WriteError error={na || naApprove || naReject || issue || removal ? null : w.error} className="mb-4" />
      <div className="hidden grid-cols-[44px_minmax(240px,1.1fr)_140px_minmax(0,1fr)_250px] gap-x-5 border-b border-rule pb-2 text-[15px] font-semibold uppercase tracking-[0.06em] text-muted lg:grid">
        <span>No.</span><span>Document</span><span>Status</span><span>Files and remarks</span><span className="sr-only">Actions</span>
      </div>
      <ol className="border-t border-rule lg:border-t-0">
        {p.items.map((i, n) => {
          const meta = docCategoryMeta[i.category];
          const gateEdit = mode === 'gate' && editable;
          const hoActs = mode === 'ho' && reviewing && i.state === 'attached';
          return (
            <li key={i.category} className="grid grid-cols-[36px_minmax(0,1fr)] gap-x-3 gap-y-1.5 border-b border-rule py-3.5 lg:grid-cols-[44px_minmax(240px,1.1fr)_140px_minmax(0,1fr)_250px] lg:items-start lg:gap-x-5">
              <span className="pt-px font-mono text-[15px] text-muted">{String(n + 1).padStart(2, '0')}</span>
              <div className="min-w-0">
                <p className="font-medium text-ink">{meta.label}</p>
                {meta.hint && <p className="mt-0.5 text-[16px] text-muted">{meta.hint}</p>}
              </div>
              <div className="col-start-2 flex flex-col gap-0.5 text-[15px] lg:col-start-auto">
                {stateTag(i)}
                {i.hoCheck === 'ok' && <Tag tone="success">HO checked</Tag>}
                {i.hoCheck === 'issue' && <Tag tone="danger">HO issue</Tag>}
              </div>
              <div className="col-start-2 min-w-0 text-[15px] lg:col-start-auto">
                {i.state === 'not_applicable' && <p className="text-ink-soft"><span className="text-muted">Reason:</span> {i.notApplicableReason}</p>}
                {i.state === 'not_applicable' && i.naApproval === 'pending_approval' && <Tag tone="warning">Awaiting Authority approval</Tag>}
                {i.state === 'not_applicable' && i.naApproval === 'approved' && <Tag tone="success">N/A approved</Tag>}
                {i.files.length > 0 && (
                  <ul className="flex flex-col gap-0.5">
                    {i.files.map((f) => (
                      <li key={f.id} className="flex items-baseline justify-between gap-3">
                        <FileLink f={f} />
                        {gateEdit && (
                          <button type="button" onClick={() => { setRemoval({ category: i.category, fileId: f.id, name: f.name }); setRemovalReason(''); setRemovalError(undefined); w.setError(null); }} disabled={!!w.busy} aria-label={`Remove ${f.name}`}
                            className="min-h-10 shrink-0 text-[15px] text-problem underline decoration-rule underline-offset-[3px] hover:decoration-problem sm:min-h-0">Remove</button>
                        )}
                      </li>
                    ))}
                  </ul>
                )}
                {i.hoNote && <p className="mt-1 text-problem"><span className="font-medium">HO note:</span> {i.hoNote}</p>}
                {i.state === 'missing' && !i.hoNote && <span className="hidden text-faint lg:inline">—</span>}
              </div>
              {(gateEdit || hoActs) ? (
                <div className="col-start-2 flex flex-wrap items-center gap-x-5 gap-y-2 pt-1 lg:col-start-auto lg:flex-nowrap lg:justify-end lg:pt-0">
                  {gateEdit && (i.state !== 'not_applicable' || REQUIRED_DOCUMENT_CATEGORIES.includes(i.category)) && (
                    <>
                      {/* A real <label> around the file input: works where scripted .click() on a hidden input is blocked (sandboxed previews). */}
                      <label className={cn(buttonClasses('secondary', 'sm'), 'relative cursor-pointer focus-within:outline-2 focus-within:outline-offset-2 focus-within:outline-ink', w.busy && 'pointer-events-none opacity-60')}>
                        {w.busy === `attach-${i.category}` ? 'Uploading…' : i.files.length ? 'Add PDF' : 'Attach PDF'}
                        <input ref={(el) => { inputs.current[i.category] = el; }} type="file" accept="application/pdf,.pdf" disabled={!!w.busy}
                          aria-label={`Attach PDF to ${meta.label}`} className="absolute inset-0 cursor-pointer opacity-0"
                          onChange={(e) => attach(i.category, e.target.files?.[0])} />
                      </label>
                      {i.files.length === 0 && !REQUIRED_DOCUMENT_CATEGORIES.includes(i.category) && <Button size="sm" variant="ghost" disabled={!!w.busy} onClick={() => { setNa(i.category); setNaReason(''); setNaErr(undefined); w.setError(null); }}>Not applicable</Button>}
                    </>
                  )}
                  {gateEdit && i.state === 'not_applicable' && (
                    <Button size="sm" variant="ghost" disabled={!!w.busy} onClick={() => undoNa(i.category)}>Undo</Button>
                  )}
                  {gateEdit && i.state === 'not_applicable' && i.naApproval === 'pending_approval' && can(user, 'docs.submit') && (
                    <>
                      <Button size="sm" variant="secondary" disabled={!!w.busy} onClick={() => { setNaApprove(i.category); setNaApproveNote(i.notApplicableReason ?? ''); setNaApproveErr(undefined); w.setError(null); }}>Approve N/A</Button>
                      <Button size="sm" variant="ghost" className="!text-problem hover:!decoration-problem" disabled={!!w.busy}
                        onClick={() => { setNaReject(i.category); setNaRejectNote(''); setNaRejectErr(undefined); w.setError(null); }}>Reject N/A</Button>
                    </>
                  )}
                  {hoActs && (
                    <>
                      {i.hoCheck !== 'ok'
                        ? <Button size="sm" variant="secondary" disabled={!!w.busy} onClick={() => check(i.category, 'ok')}>Mark checked</Button>
                        : <Button size="sm" variant="ghost" disabled={!!w.busy} onClick={() => check(i.category, 'unchecked')}>Clear check</Button>}
                      <Button size="sm" variant="ghost" className="!text-problem hover:!decoration-problem" disabled={!!w.busy}
                        onClick={() => { setIssue(i.category); setIssueNote(i.hoNote ?? ''); setIssueErr(undefined); w.setError(null); }}>Note issue</Button>
                    </>
                  )}
                </div>
              ) : <span className="hidden lg:block" />}
            </li>
          );
        })}
      </ol>
      <FormDialog open={!!removal} title="Remove document?" confirmLabel="Remove document" busy={!!w.busy} onCancel={() => setRemoval(null)} onConfirm={confirmRemoval}>
        <p className="font-medium">{removal?.name}</p>
        <WriteError error={w.error?.code === 'VALIDATION_FAILED' && removalError ? null : w.error} />
        <TextAreaField label="Reason for removal" required rows={3} maxLength={500} value={removalReason}
          onChange={(event) => { setRemovalReason(event.target.value); setRemovalError(undefined); }} error={removalError} />
      </FormDialog>
      <FormDialog open={!!na} title="Mark not applicable?" confirmLabel="Mark not applicable" busy={!!w.busy} onCancel={() => setNa(null)} onConfirm={saveNa}>
        <p className="font-medium">{na && docCategoryMeta[na].label}</p>
        <WriteError error={w.error?.code === 'VALIDATION_FAILED' && naErr ? null : w.error} />
        <QuickReasons options={NA_REASON_CHIPS} onPick={(t) => { setNaReason(t); setNaErr(undefined); }} />
        <TextAreaField label="Why it does not apply" required rows={2} maxLength={300} value={naReason} onChange={(e) => { setNaReason(e.target.value); setNaErr(undefined); }} error={naErr}
          hint="Head Office will see this reason." />
      </FormDialog>
      <FormDialog open={!!naApprove} title="Approve not applicable?" confirmLabel="Approve N/A" busy={!!w.busy} onCancel={() => setNaApprove(null)} onConfirm={approveNa}
        confirmDisabled={!naApprovalNoteOk(naApproveNote)}>
        <p className="font-medium">{naApprove && docCategoryMeta[naApprove].label}</p>
        <WriteError error={w.error?.code === 'VALIDATION_FAILED' && naApproveErr ? null : w.error} />
        <QuickReasons options={NA_REASON_CHIPS} onPick={(t) => { setNaApproveNote(t); setNaApproveErr(undefined); }} />
        <TextAreaField label="Why this paper is not needed" required rows={2} maxLength={300} value={naApproveNote}
          onChange={(e) => { setNaApproveNote(e.target.value); setNaApproveErr(undefined); }} error={naApproveErr}
          hint="10 to 300 characters. Saved with the approval." />
      </FormDialog>
      <FormDialog open={!!naReject} title="Reject not applicable?" confirmLabel="Reject" busy={!!w.busy} onCancel={() => setNaReject(null)} onConfirm={rejectNa}>
        <p className="font-medium">{naReject && docCategoryMeta[naReject].label}</p>
        <WriteError error={w.error?.code === 'VALIDATION_FAILED' && naRejectErr ? null : w.error} />
        <TextAreaField label="Why this document is needed" required rows={2} maxLength={300} value={naRejectNote}
          onChange={(e) => { setNaRejectNote(e.target.value); setNaRejectErr(undefined); }} error={naRejectErr} />
      </FormDialog>
      <FormDialog open={!!issue} title="Note an issue" confirmLabel="Save issue" busy={!!w.busy} onCancel={() => setIssue(null)} onConfirm={saveIssue}>
        <p className="font-medium">{issue && docCategoryMeta[issue].label}</p>
        <WriteError error={w.error?.code === 'VALIDATION_FAILED' && issueErr ? null : w.error} />
        <TextAreaField label="Issue" required rows={3} maxLength={500} value={issueNote} onChange={(e) => { setIssueNote(e.target.value); setIssueErr(undefined); }} error={issueErr}
          hint="For follow-up only. To send it back to the Gate, use Request correction." />
      </FormDialog>
    </>
  );
}

export function CorrectionList({ p }: { p: DocumentPackageView }) {
  if (!p.corrections.length) return null;
  return (
    <Card title="Corrections asked for">
      <TableWrap>
        <table className="tbl tbl-wrap min-w-[720px]">
          <thead><tr><th scope="col">Documents</th><th scope="col">Reason</th><th scope="col">Requested</th><th scope="col">Gate response</th><th scope="col">Status</th></tr></thead>
          <tbody>
            {p.corrections.slice().reverse().map((c) => (
              <tr key={c.id}>
                <td className="align-top">{c.categories.map((x) => docCategoryMeta[x].label).join(', ')}</td>
                <td className="align-top">{c.reason}</td>
                <td className="align-top text-[15px] text-muted">{c.requestedBy}<br /><span className="font-mono text-[15px]">{formatDateTime(c.requestedAt)}</span></td>
                <td className="align-top">{c.responseNote ? <>{c.responseNote}<div className="font-mono text-[15px] text-muted">{formatDateTime(c.resolvedAt)}</div></> : '—'}</td>
                <td className="align-top"><Tag tone={c.resolvedAt ? 'success' : 'danger'}>{c.resolvedAt ? 'Resubmitted' : 'Open'}</Tag></td>
              </tr>
            ))}
          </tbody>
        </table>
      </TableWrap>
    </Card>
  );
}

/** DataMan's own Plant Head GRN approval for a package with one GRN (" by VINOD S on
 *  2026-12-01 15:16"), when DataMan says approved; otherwise undefined. */
export function dataManGrnApproval(p: DocumentPackageView): string | undefined {
  const challans = new Map((p.dataManSources ?? []).flatMap((x) => x.challans ?? []).map((c) => [c.docId, c]));
  if (challans.size !== 1) return undefined;
  const challan = challans.values().next().value;
  if (!isDataManApproved(challan)) return undefined;
  return approvedText(challan);
}

function approvedText(r: DataManPackageRecord | undefined): string {
  return `${r?.approvedBy?.trim() ? ` by ${r.approvedBy.trim()}` : ''}${r?.approvedDate?.trim() ? ` on ${r.approvedDate.trim()}` : ''}`;
}

/** What DataMan itself holds for a milestone, shown under a step nobody confirmed here yet. */
function dataManState(p: DocumentPackageView, type: ErpMilestoneType): string | null {
  const grns = [...new Set(p.visits.map((v) => v.officialGrnRef).filter(Boolean))];
  const bill = uniqueDataManBill(p.dataManSources);
  const challans = new Map((p.dataManSources ?? []).flatMap((x) => x.challans ?? []).map((c) => [c.docId, c]));
  const challan = challans.size === 1 ? challans.values().next().value : undefined;
  if (type === 'plant_head_grn_approval') {
    return isDataManApproved(challan) ? `DataMan: approved${approvedText(challan)}` : challan || grns.length ? 'DataMan: not approved yet' : null;
  }
  if (type === 'purchase_voucher') {
    if (!bill) return null;
    const voucher = bill.documentVoucher?.trim() || bill.voucher?.trim();
    return `DataMan: bill ${bill.invoice?.trim() || bill.docId}${voucher ? `, voucher ${voucher}` : ''}${isDataManApproved(bill) ? `, approved${approvedText(bill)}` : ', not approved yet'}`;
  }
  return bill ? (bill.postedInLedger ? `DataMan: posted${bill.postedDate?.trim() ? ` on ${bill.postedDate.trim()}` : ''}` : 'DataMan: not posted yet') : null;
}

/**
 * Manually verified DataMan milestones. No sync: each confirmation carries who checked,
 * when it was recorded here, the DataMan reference, and source = staff confirmed.
 */
export function ErpPanel({ p, canConfirm, onChanged }: { p: DocumentPackageView; canConfirm: boolean; onChanged: (msg: string, updated?: DocumentPackageView) => void }) {
  const { user } = useAuth();
  function canDo(type: ErpMilestoneType) {
    // F-07 / F-18 (v0.8.4): exactly the server's capabilities (role-matrix.json); no erp.confirm fallback.
    if (type === 'plant_head_grn_approval') return can(user, 'erp.plant_head_approval');
    if (type === 'purchase_voucher') return can(user, 'erp.purchase_voucher');
    if (type === 'final_posting') return can(user, 'erp.final_posting');
    return canConfirm;
  }
  const w = useWrite();
  const [dlg, setDlg] = useState<{ type: ErpMilestoneType; action: 'confirm' | 'reverse' } | null>(null);
  const [ref, setRef] = useState('');
  const [at, setAt] = useState('');
  const [note, setNote] = useState('');
  const [verified, setVerified] = useState(false);
  const [dmFilled, setDmFilled] = useState(false);
  const [refManual, setRefManual] = useState(false);
  const [errs, setErrs] = useState<Record<string, string>>({});
  const [remind, setRemind] = useState(false);
  const [remindNote, setRemindNote] = useState('');
  // v0.8.2 (F-01): same status list as the backend erp() guard (HO_VISIBLE), accounting states included,
  // so the Head Accountant can confirm Final Posting and a late voucher can still be confirmed.
  const tracked = ERP_TRACKED.includes(p.status);

  function open(type: ErpMilestoneType, action: 'confirm' | 'reverse') {
    const grns = [...new Set(p.visits.map((visit) => visit.officialGrnRef).filter(Boolean))];
    const bill = uniqueDataManBill(p.dataManSources);
    const billVoucher = bill?.documentVoucher?.trim() || bill?.voucher?.trim() || '';
    const suggested = type === 'plant_head_grn_approval' && grns.length === 1
      ? grns[0] ?? ''
      : type === 'purchase_voucher' ? billVoucher
      : type === 'final_posting' && bill?.postedInLedger ? billVoucher : '';
    // Zero typing: the Plant Head GRN approval is read from the DataMan purchase challan
    // (ApprovalStatus / ApprovedBy / ApprovedDate); the voucher from the purchase bill.
    const challans = new Map((p.dataManSources ?? []).flatMap((x) => x.challans ?? []).map((c) => [c.docId, c]));
    const challan = challans.size === 1 ? challans.values().next().value : undefined;
    // fix10: DataMan writes approval as "1/1 VINOD S" plus ApprovedDate (never 'A').
    const approved = isDataManApproved(challan);
    const dmRef = type === 'plant_head_grn_approval' ? (suggested || challan?.grn?.trim() || challan?.voucher?.trim() || '') : suggested;
    const dmNote = type === 'plant_head_grn_approval' && approved
      ? `Approved in DataMan${challan?.approvedBy ? ` by ${challan.approvedBy.trim()}` : ''}${challan?.approvedDate ? ` on ${challan.approvedDate}` : ''} (status ${challan?.approvalStatus?.trim()}).`
      : type === 'purchase_voucher' && bill ? `Voucher read from DataMan purchase bill ${bill.docId}${isDataManApproved(bill) ? `, approved${bill.approvedBy ? ` by ${bill.approvedBy.trim()}` : ''}${bill.approvedDate ? ` on ${bill.approvedDate}` : ''}` : ' (bill not yet approved in DataMan)'}.`
      : type === 'final_posting' && bill?.postedInLedger ? `Posted in DataMan Ledger${bill.postedDate ? ` on ${bill.postedDate}` : ''} under bill ${bill.docId}.` : '';
    // Pre-tick "checked in DataMan" only when DataMan itself shows the step done.
    const dmVerified = action === 'confirm' && !!dmRef && (type === 'plant_head_grn_approval' ? approved
      : type === 'purchase_voucher' ? isDataManApproved(bill)
      : type === 'final_posting' ? !!bill?.postedInLedger : false);
    setDmFilled(action === 'confirm' && !!dmRef);
    // The approval time comes from PChallan.ApprovedDate ("YYYY-MM-DD HH:MM", IST) when DataMan has it.
    const approvedAt = type === 'plant_head_grn_approval' && approved && /^\d{4}-\d{2}-\d{2} \d{2}:\d{2}/.test(challan?.approvedDate ?? '') ? (challan?.approvedDate ?? '').slice(0, 16).replace(' ', 'T') : '';
    setRef(dmRef); setAt(action === 'confirm' ? approvedAt : ''); setNote(action === 'confirm' ? dmNote : ''); setVerified(dmVerified); setErrs({}); w.setError(null); setDlg({ type, action });
  }
  async function save() {
    if (!dlg) return;
    const ex: Record<string, string> = {};
    if (dlg.action === 'confirm') {
      if (dlg.type !== 'final_posting' && !ref.trim()) ex.dataManRef = `Enter the ${erpMilestoneMeta[dlg.type].refLabel.toLowerCase()}.`;
      if (at && !fromIstInput(at)) ex.erpOccurredAt = 'Enter a valid date and time.';
      if (!verified) ex.verifiedInDataManByStaff = 'Confirm you checked this in DataMan.';
    } else if (!note.trim()) ex.note = 'Enter the reason for reversing.';
    setErrs(ex);
    if (Object.keys(ex).length) return;
    const r = await w.run(`erp-${dlg.type}-${dlg.action}`, (k) => api.recordErpMilestone(p.id, {
      type: dlg.type, action: dlg.action, dataManRef: ref.trim() || undefined, erpOccurredAt: at ? fromIstInput(at)! : undefined, note, verifiedInDataManByStaff: verified,
    }, { idempotencyKey: k, expectedVersion: p.version }));
    if (r.ok) { onChanged(`${erpMilestoneMeta[dlg.type].short} ${dlg.action === 'confirm' ? 'confirmed' : 'reversed'}.`, r.data); setDlg(null); }
    else if (r.error?.code === 'VALIDATION_FAILED') setErrs(r.error.fields);
  }
  async function sendReminder() {
    const r = await w.run('remind', (k) => api.sendReminder(p.id, remindNote, { idempotencyKey: k, expectedVersion: p.version }));
    if (r.ok) { onChanged('Reminder logged.', r.data); setRemind(false); }
  }

  return (
    <Card title={<span id="erp">DataMan milestones</span>} subtitle="What DataMan holds is shown under each step. Staff confirm the milestone here once they have checked it.">
      {!tracked && <p className="mb-3 text-[16px] text-ink">Tracking starts once the package reaches Head Office.</p>}
      <WriteError error={dlg || remind ? null : w.error} className="mb-3" />
      <TableWrap>
        <table className="tbl tbl-wrap min-w-[760px]">
          <thead><tr>
            <th scope="col">Step</th><th scope="col">Status</th><th scope="col">DataMan Ref.</th><th scope="col">Checked by / entered</th>
            {tracked && <th scope="col"><span className="sr-only">Action</span></th>}
          </tr></thead>
          <tbody>
            {ERP_ORDER.map((type, idx) => {
              const m = p.erp.find((x) => x.type === type)!;
              const meta = erpMilestoneMeta[type];
              const held = m.status === 'confirmed' ? null : dataManState(p, type);
              const prevOk = idx === 0 || p.erp.find((x) => x.type === ERP_ORDER[idx - 1])!.status === 'confirmed';
              const nextConfirmed = ERP_ORDER.slice(idx + 1).some((t) => p.erp.find((x) => x.type === t)!.status === 'confirmed');
              return (
                <tr key={type}>
                  <td className="align-top">
                    <p className="font-medium text-ink"><span className="mr-2 font-mono text-[15px] font-normal text-muted">{String(idx + 1).padStart(2, '0')}</span>{meta.label}</p>
                    <p className="mt-0.5 pl-[30px] text-[16px] text-muted">{meta.hint}</p>
                  </td>
                  <td className="align-top"><Tag tone={m.status === 'confirmed' ? 'success' : 'warning'}>{m.status === 'confirmed' ? 'Confirmed' : 'Pending'}</Tag></td>
                  {/* Until staff confirm the step here, the column says what DataMan itself holds. */}
                  <td className="min-w-48 align-top font-mono">{m.status === 'confirmed' && m.dataManRef ? m.dataManRef : held ? <span className="font-sans text-ink-soft">{held}</span> : '—'}</td>
                  <td className="align-top text-[15px]">
                    {m.status === 'confirmed' ? (
                      <>
                        {m.confirmedBy} · <span className="font-mono text-[15px]">{formatDateTime(m.confirmedAt)}</span>
                        {m.erpOccurredAt && <div className="text-muted">DataMan time: <span className="font-mono text-[15px]">{formatDateTime(m.erpOccurredAt)}</span></div>}
                        {m.note && <div className="text-ink-soft">{m.note}</div>}
                      </>
                    ) : canConfirm && tracked && !prevOk ? <span className="text-muted">After “{erpMilestoneMeta[ERP_ORDER[idx - 1] ?? m.type].short}”</span> : '—'}
                  </td>
                  {tracked && canDo(type) && (
                    <td className="w-0 text-right align-top">
                      {m.status === 'pending'
                        ? <Button size="sm" variant="secondary" disabled={!prevOk || !!w.busy} onClick={() => open(type, 'confirm')} title={prevOk ? undefined : 'Confirm the previous milestone first'}>Confirm</Button>
                        : p.status === 'bill_posted' ? <span className="text-[13px] text-muted" data-testid="erp-locked" title={L.lockedAfterPosting.mr}>{L.lockedAfterPosting.en}</span> /* B-13 (v0.8.4) */
                        : <Button size="sm" variant="ghost" className="!text-problem hover:!decoration-problem" disabled={nextConfirmed || !!w.busy} onClick={() => open(type, 'reverse')} title={nextConfirmed ? 'Reverse the later milestone first' : undefined}>Reverse</Button>}
                    </td>
                  )}
                  {tracked && !canDo(type) && <td className="w-0" />}
                </tr>
              );
            })}
          </tbody>
        </table>
      </TableWrap>

      {tracked && plantHeadStatus(p) === 'pending' && (
        <div className="mt-6">
          <div className="flex flex-wrap items-baseline justify-between gap-2">
            <p className="text-[16px] font-semibold">Plant Head reminders <span className="font-normal text-muted">· logged here only, nothing is sent</span></p>
            {can(user, 'erp.reminder') && p.erp.find((m) => m.type === 'plant_head_grn_approval')?.status !== 'confirmed' && <Button size="sm" variant="ghost" data-testid="log-reminder" onClick={() => { setRemindNote(''); w.setError(null); setRemind(true); }}>Log reminder</Button>}
          </div>
          {p.reminders.length > 0 && (
            <ul className="mt-2 border-t border-rule text-[15px]">
              {p.reminders.slice().reverse().map((r) => <li key={r.id} className="border-b border-rule py-2"><span className="font-mono text-[15px] text-muted">{formatDateTime(r.sentAt)}</span> · {r.sentBy}{r.note ? ` — ${r.note}` : ''}</li>)}
            </ul>
          )}
        </div>
      )}

      <FormDialog open={!!dlg} title={dlg ? `${dlg.action === 'confirm' ? 'Confirm' : 'Reverse'}: ${erpMilestoneMeta[dlg.type].short}` : ''}
        confirmLabel={dlg?.action === 'reverse' ? 'Reverse milestone' : 'Confirm milestone'} danger={dlg?.action === 'reverse'} busy={!!w.busy} onCancel={() => setDlg(null)} onConfirm={save}>
        <WriteError error={w.error?.code === 'VALIDATION_FAILED' && Object.keys(errs ?? {}).length ? null : w.error} />
        {dlg?.action === 'confirm' ? (
          <>
            {dmFilled && <FromDataMan>Reference{note ? ' and approval' : ''} read from DataMan. Nothing to type — check and confirm.</FromDataMan>}
            {!dmFilled && dlg.type === 'plant_head_grn_approval' && <Alert tone="info">DataMan does not show a single approved GRN for this package yet. It fills in here once the Plant Head approves it in DataMan.</Alert>}
            {!dmFilled && dlg.type === 'plant_head_grn_approval' && !config.isDemo && !refManual && <Button type="button" size="sm" variant="ghost" onClick={() => setRefManual(true)}>DataMan doesn't have it — enter manually</Button>}
            <TextField label={erpMilestoneMeta[dlg.type].refLabel} required={dlg.type !== 'final_posting'} mono value={ref} maxLength={40} onChange={(e) => setRef(e.target.value)} error={errs.dataManRef}
              hint="Exactly as DataMan shows it." autoComplete="off" {...(dmFilled ? { readOnly: true, badge: DM_BADGE } : !config.isDemo && dlg.type === 'plant_head_grn_approval' && !refManual ? { readOnly: true, badge: DM_BADGE, placeholder: 'Waiting for DataMan…' } : {})} />
            <TextField label="When it happened in DataMan (IST)" type="datetime-local" value={at} max={toIstInput()} onChange={(e) => setAt(e.target.value)} error={errs.erpOccurredAt}
              hint="Optional. The system also records its own time." />
            <TextAreaField label="Note" rows={2} maxLength={500} value={note} onChange={(e) => setNote(e.target.value)} error={errs.note} />
            <CheckboxField checked={verified} onChange={setVerified} error={errs.verifiedInDataManByStaff}>{dmFilled && verified ? 'Read directly from DataMan.' : 'I checked this in DataMan myself.'}</CheckboxField>
          </>
        ) : (
          <>
            <QuickReasons options={['Confirmed by mistake.', 'DataMan entry was changed or cancelled.', 'Wrong reference selected.']} onPick={setNote} />
            <TextAreaField label="Reason for reversing" required rows={3} maxLength={500} value={note} onChange={(e) => setNote(e.target.value)} error={errs.note}
              hint="The earlier confirmation stays in the history." />
          </>
        )}
      </FormDialog>
      <FormDialog open={remind} title="Log a Plant Head reminder?" confirmLabel="Log reminder" busy={!!w.busy} onCancel={() => setRemind(false)} onConfirm={sendReminder}>
        <p>This records that a reminder is due. It does not send an email, SMS or WhatsApp message.</p>
        <WriteError error={w.error} />
        <TextAreaField label="Note" rows={2} maxLength={300} value={remindNote} onChange={(e) => setRemindNote(e.target.value)} />
      </FormDialog>
      <Note className="mt-4">The milestone list is pending KPMPL confirmation.</Note>
    </Card>
  );
}

export function PackageFacts({ p }: { p: DocumentPackageView }) {
  return (
    <dl className={kvGrid}>
      <ReadOnlyItem label="Supplier" value={p.supplierDisplayName} />
      <ReadOnlyItem label="Invoice No." value={p.invoiceRef ?? '—'} mono />
      <ReadOnlyItem label="Sent by" value={p.submittedBy ?? 'Not sent yet'} />
      <ReadOnlyItem label="Sent on" value={p.submittedAt ? <span className="font-mono">{formatDateTime(p.submittedAt)}</span> : '—'} />
    </dl>
  );
}

export function ChecklistNotice() {
  return (
    <Note>Attach the supplier invoice, factory GRN, and weighbridge slips. For each other item, attach a PDF or give a reason it does not apply.</Note>
  );
}
