import { DataManPackageSources, dataManGstTotal, uniqueDataManBill } from '../documents/DataManPackageSources';
import { FromDataMan } from '../dataman/DataManBits';
import { useEffect, useMemo, useState, type ReactNode } from 'react';
import { Link, useParams, useSearchParams } from 'react-router-dom';
import { api } from '../../api';
import { useAsync } from '../../hooks/useAsync';
import { useWrite } from '../../hooks/useWrite';
import { useAuth } from '../../auth/AuthContext';
import { can } from '../../auth/permissions';
import { accountingStageMeta, statusMeta } from '../../domain/status';
import { toUiTone } from '../../components/ui/tone';
import type { AccountingCheck, AccountingChecks, AccountingChecksInput, AccountingField, DocumentPackageView, PackageStatus } from '../../domain/types';
import { L, biText, type BiLabel } from '../../lib/i18n';
import { Bi } from '../../components/ui/Bi';
import { TruckTracker } from '../../components/ui/TruckTracker';
import { buildTracker, journeyFromPackage } from '../../domain/journey';

type CheckType = AccountingCheck['type'];
import { formatDateTime, relativeAge } from '../../lib/format';
import { MONEY, formatRupees, netPayable } from '../../domain/money';
import { syncChecks } from './checks';
import { Card, ListCard, ListToolbar, PageHeader, ReadOnlyItem, TableWrap, TextButton, kvGrid } from '../../components/ui/Layout';
import { StatusLine, Tag } from '../../components/ui/StatusTag';
import { StatusChip } from '../../components/ui/StatusChip';
import { Tabs } from '../../components/ui/Tabs';
import { Note, EmptyState, ErrorState, LoadingState, Alert } from '../../components/ui/States';
import { Button } from '../../components/ui/Button';
import { TextAreaField, TextField } from '../../components/ui/Field';
import { CheckboxField, FormDialog } from '../../components/ui/Dialog';
import { WriteError } from '../../components/ui/WriteError';
import { Timeline } from '../../components/ui/Timeline';
import { Checklist, ErpPanel, LinkedVisits, PackageFacts, PackageStatusTag } from '../documents/shared';

/**
 * Accounting workflow (upgrade 2026-11-03): HO → Accountant → Head Accountant → Bill Posted.
 * Internal accounting state only — the DataMan ERP milestones stay a separate HO track.
 */

const tabs: { key: string; label: string; states: PackageStatus[] }[] = [
  { key: 'new', label: 'From Head Office', states: ['verified'] },
  { key: 'accountant', label: 'With Accountant', states: ['with_accounting'] },
  { key: 'head', label: 'With Head Accountant', states: ['with_head_accountant'] },
  { key: 'approved', label: 'Approved, to post', states: ['accounting_approved'] },
  { key: 'posted', label: 'Posted', states: ['bill_posted'] },
  // v0.8.2 (F-06): sent back to Head Office by the Head Accountant; HO acts next.
  { key: 'returned', label: 'Returned to HO', states: ['returned_to_ho'] },
];

/** Accounting queue: packages from HO verification onward. */
export function AccountingQueuePage() {
  const [params, setParams] = useSearchParams();
  const tab = tabs.find((t) => t.key === params.get('tab')) ?? tabs[0]!;
  const { state, reload } = useAsync(() => api.listPackages('accounting'), []);
  const counts = useMemo(() => Object.fromEntries(tabs.map((t) => [t.key, (state.data ?? []).filter((p) => t.states.includes(p.status)).length])), [state.data]);
  const headAccountantCount = useMemo(() => (state.data ?? []).filter((p) => p.status === 'with_head_accountant' || p.status === 'accounting_approved').length, [state.data]);
  const rows = (state.data ?? []).filter((p) => tab.states.includes(p.status))
    .sort((a, b) => (a.submittedAt ?? a.updatedAt).localeCompare(b.submittedAt ?? b.updatedAt));
  return (
    <>
      <PageHeader title="Accounting Queue" description="Verified document packages, from Head Office to the posted bill."
        actions={headAccountantCount > 0 ? (            <StatusChip tone={toUiTone['info']} size="sm">
            Head Accountant {headAccountantCount}
          </StatusChip>
        ) : undefined} />
      <ListCard>
        <h2 className="kicker mb-1">Accounting pipeline</h2>
        <ListToolbar>
          <Tabs label="Package status" active={tab.key} onSelect={(k) => setParams({ tab: k })}
            items={tabs.map((t) => ({ key: t.key, label: t.label, count: state.data ? counts[t.key] : null }))} />
          <TextButton onClick={reload} className="self-start pb-2.5 lg:self-auto">Refresh</TextButton>
        </ListToolbar>
        {state.status === 'loading' && !state.data && <LoadingState />}
        {state.status === 'error' && <ErrorState error={state.error} onRetry={reload} />}
        {state.data && state.status !== 'error' && (rows.length === 0 ? <EmptyState title="No packages here." /> : (
          <TableWrap>
            <table className="tbl min-w-[900px]">
              <thead><tr>
                <th scope="col">Package No.</th><th scope="col">Supplier</th><th scope="col">Invoice No.</th><th scope="col">Status</th>
                <th scope="col">Accounting ref.</th><th scope="col">Stage</th><th scope="col">Updated</th><th scope="col"><span className="sr-only">Action</span></th>
              </tr></thead>
              <tbody>
                {rows.map((p) => (
                  <tr key={p.id}>
                    <td className="nowrap"><Link to={`/accounting/${p.id}`} className="lnk font-mono">{p.packageRef}</Link></td>
                    <td>{p.supplierDisplayName}</td>
                    <td className="nowrap font-mono text-[15px]">{p.invoiceRef ?? '—'}</td>
                    <td><PackageStatusTag p={p} /></td>
                    <td className="nowrap font-mono text-[15px]">{p.accounting?.accountingRef ?? '—'}</td>
                    <td>{p.accounting && <Tag tone={accountingStageMeta[p.accounting.stage].tone}>{accountingStageMeta[p.accounting.stage].label}</Tag>}</td>
                    <td className="nowrap text-[15px] text-muted">{relativeAge(p.updatedAt)}</td>
                    <td className="w-0 text-right"><Link to={`/accounting/${p.id}`} className="act">{tab.key === 'new' ? 'Start' : 'Open'}</Link></td>
                  </tr>
                ))}
              </tbody>
            </table>
          </TableWrap>
        ))}
      </ListCard>
    </>
  );
}

/** One field row of the accounting card, with its authorized correction action. */
const CORRECTION_FIELD_LABEL: Record<string, string> = {
  accountingRef: 'Accounting reference', accountantNote: 'Accountant note', headAccountantNote: 'Head Accountant note',
  invoiceAmount: 'Invoice amount (before GST)', gstAmount: 'GST amount', tdsAmount: 'TDS amount',
};

function AccountingFieldRow({ label, value, mono, field, editable, onCorrect }: {
  label: string; value: string | null; mono?: boolean; field: AccountingField; editable: boolean;
  onCorrect: (field: AccountingField, current: string | null) => void;
}) {
  return (
    <div className="flex min-h-11 flex-wrap items-center justify-between gap-x-4 gap-y-1 border-b border-rule py-2 last:border-0">
      <div className="min-w-0">
        <p className="kicker">{label}</p>
        <p className={mono ? 'font-mono text-[16px] font-medium text-ink' : 'text-[16px] text-ink'}>{value ?? '—'}</p>
      </div>
      {editable && (
        // F-13 (v0.8.4): a first entry is "Enter…" with no reason; a change is "Correct…" with a reason.
        <button type="button" className="act shrink-0" data-testid={`edit-${field}`} onClick={() => onCorrect(field, value)}>{value?.trim() ? 'Correct…' : 'Enter…'}</button>
      )}
    </div>
  );
}

/** The accounting card: stage, authorized fields, corrections audit. Shared with the HO view (readOnly). */
export function AccountingPanel({ p, onChanged, interactive, header, documents, after }: {
  p: DocumentPackageView; onChanged: (msg: string, updated?: DocumentPackageView) => void; interactive: boolean;
  /** v0.8.1 page order: (1) case header, (2) documents, (3) verification [this panel], (4)+(5) `after`. */
  header?: ReactNode; documents?: ReactNode; after?: ReactNode;
}) {
  const { user } = useAuth();
  const w = useWrite();
  const acc = p.accounting;
  const isHead = can(user, 'accounting.approve');
  const canStart = interactive && can(user, 'accounting.review') && p.status === 'verified';
  const canWork = interactive && can(user, 'accounting.review') && p.status === 'with_accounting';
  const canHead = interactive && isHead && p.status === 'with_head_accountant';
  const canPost = interactive && can(user, 'accounting.post') && p.status === 'accounting_approved';
  /** v0.8.2 (F-06): the Head Accountant can send the package back to Head Office (backend: with_head_accountant or accounting_approved). */
  const canReturnHo = interactive && isHead && (p.status === 'with_head_accountant' || p.status === 'accounting_approved');
  // B-12 (v0.8.4): approved accounting is locked (the server answers LOCKED_AFTER_APPROVAL).
  const canCorrect = interactive && can(user, 'accounting.review') && p.status !== 'bill_posted' && p.status !== 'accounting_approved' && !!acc
    && (p.status === 'with_accounting' || (isHead && p.status === 'with_head_accountant'));
  /** B-11 (v0.8.4): the Accountant records amounts while working; the Head Accountant may change them while it is with them. */
  const canAmounts = !!canCorrect && (p.status === 'with_accounting' || p.status === 'with_head_accountant');
  const amounts = acc?.amounts ?? null;
  const amountsRecorded = !!amounts && amounts.invoiceAmount !== null && amounts.gstAmount !== null && amounts.tdsAmount !== null;
  const canCorrectHeadNote = canCorrect && isHead;
  /** v0.8.1: the three checks are the Accountant's; the Head Accountant sees them read-only. */
  const checksEditable = canWork && !isHead;

  const [dlg, setDlg] = useState<'post' | 'approve' | 'return' | 'returnHo' | 'handover' | null>(null);
  const [failed, setFailed] = useState<CheckType[]>([]);
  const [correcting, setCorrecting] = useState<{ field: AccountingField; current: string | null } | null>(null);
  const [billRef, setBillRef] = useState('');
  const [note, setNote] = useState('');
  const [value, setValue] = useState('');
  const [reason, setReason] = useState('');
  const [errs, setErrs] = useState<Record<string, string>>({});
  const [amountDlg, setAmountDlg] = useState(false);
  const [amt, setAmt] = useState({ invoiceAmount: '', gstAmount: '', tdsAmount: '' });
  const opts = (k: string) => ({ idempotencyKey: k, expectedVersion: p.version });
  const existingChecks = p.accountingChecks?.[0];
  const [checks, setChecks] = useState<AccountingChecks>(() => syncChecks(existingChecks));
  // F-12 (v0.8.4): whenever the package reloads (new version: return, correction, conflict reload), the
  // checks on screen follow the server again. Unsaved marks are only ever lost on a real reload.
  useEffect(() => { setChecks(syncChecks(p.accountingChecks?.[0])); w.forget(); }, [p.version]); // eslint-disable-line react-hooks/exhaustive-deps
  const checksChanged = (next: DocumentPackageView) => { setChecks(syncChecks(next.accountingChecks?.[0])); onChanged('Accounting checks recorded.', next); };
  const getCheck = (type: CheckType) => checks.checks.find((c) => c.type === type);
  const getStatus = (type: CheckType) => getCheck(type)?.status ?? 'pending';
  const setCheck = (type: CheckType, status: AccountingCheck['status'], issueNote?: string) =>
    setChecks((c) => ({ checks: c.checks.map((ch) => (ch.type === type ? { ...ch, status, note: status === 'issue' ? issueNote ?? null : null } : ch)) }));
  /** v0.8.3 (B-05/F-05): hand-over needs all three checks recorded (checked or issue); approval and posting need all three passed on the server. */
  const allRecorded = checks.checks.every((c) => c.status !== 'pending');
  const serverChecks = syncChecks(existingChecks).checks;
  const serverAllOk = serverChecks.every((c) => c.status === 'ok');
  const checksDirty = checks.checks.some((c, i) => c.status !== serverChecks[i]!.status || (c.status === 'issue' && (c.note ?? '') !== (serverChecks[i]!.note ?? '')));
  /** v0.8.3 (B-04): maker-checker — whoever started or handed over this accounting cannot approve or post it. */
  const preparedByMe = !!acc && !!user && (acc.startedBy === user.displayName || acc.submittedBy === user.displayName);
  const [issueFor, setIssueFor] = useState<CheckType | null>(null);
  const [issueText, setIssueText] = useState('');
  async function recordChecks() {
    if (!checksEditable) return null;
    // Write body: only type + status, and the note only when there is one (never null).
    const body: AccountingChecksInput = { checks: checks.checks.map((c) => ({ type: c.type, status: c.status, ...(c.status === 'issue' && c.note ? { note: c.note } : {}) })) };
    const r = await w.run('checks', (k) => api.recordAccountingChecks(p.id, body, opts(k)), { body, version: p.version });
    if (r.ok) { checksChanged(r.data); return r.data; }
    if (r.error?.code === 'VALIDATION_FAILED') setErrs(r.error.fields);
    return null;
  }

  function openCorrect(field: AccountingField, current: string | null) {
    setCorrecting({ field, current }); setValue(''); setReason(''); setErrs({}); w.setError(null);
  }
  function openDialog(kind: 'post' | 'approve' | 'return' | 'returnHo' | 'handover') {
    const erpBill = kind === 'post' ? uniqueDataManBill(p.dataManSources) : undefined;
    setBillRef(erpBill?.documentVoucher?.trim() || erpBill?.voucher?.trim() || ''); setNote(''); setReason(''); setErrs({}); w.setError(null); setDlg(kind);
    // Failed checks start from the checks the Accountant marked as an issue.
    if (kind === 'returnHo') setFailed(checks.checks.filter((c) => c.status === 'issue').map((c) => c.type));
  }
  async function run(action: Parameters<typeof api.accountingAction>[1], key: string, version = p.version) {
    const r = await w.run(key, (k) => api.accountingAction(p.id, action, { idempotencyKey: k, expectedVersion: version }), { action, version });
    if (r.ok) { setDlg(null); setCorrecting(null); return r.data; }
    if (r.error?.code === 'VALIDATION_FAILED') setErrs(r.error.fields);
    return null;
  }
  async function confirmDialog() {
    if (dlg === 'post') {
      if (!billRef.trim()) { setErrs({ billRef: 'Enter the bill reference exactly as it appears.' }); return; }
      const next = await run({ kind: 'post_bill', billRef, ...(note.trim() ? { note } : {}) }, 'post');
      if (next) onChanged(`Bill ${billRef.trim()} posted. This is the internal accounting status — DataMan milestones stay with Head Office.`, next);
    } else if (dlg === 'approve') {
      const next = await run({ kind: 'approve_accounting', ...(note.trim() ? { headAccountantNote: note } : {}) }, 'approve');
      if (next) onChanged('Accounting approved. You can now post the bill.', next);
    } else if (dlg === 'return') {
      if (!reason.trim()) { setErrs({ reason: 'Tell the Accountant what to check.' }); return; }
      const next = await run({ kind: 'return_to_accountant', reason }, 'return');
      if (next) onChanged('Returned to the Accountant with your reason.', next);
    } else if (dlg === 'returnHo') {
      const ex: Record<string, string> = {};
      if (!reason.trim()) ex.reason = 'Tell Head Office what to check.';
      if (!failed.length) ex.failedChecks = 'Choose at least one check that failed.';
      setErrs(ex); if (Object.keys(ex).length) return;
      // Body carries only kind, reason and the chosen checks (no optional/null fields).
      const next = await run({ kind: 'return_to_ho', reason: reason.trim(), failedChecks: failed }, 'returnHo');
      if (next) onChanged('Returned to Head Office with your reason.', next);
    } else if (dlg === 'handover') {
      // v0.8.3 (F-05): checks marked on screen are saved first; the hand-over stops if that fails.
      if (!allRecorded) { setErrs({ checks: biText(L.recordAllChecks) }); return; }
      if (!amountsRecorded) { setErrs({ checks: biText(L.amountsNeeded) }); return; }
      let version = p.version;
      if (checksDirty) { const saved = await recordChecks(); if (!saved) return; version = saved.version; }
      const next = await run({ kind: 'submit_to_head_accountant', confirmComplete: true, ...(note.trim() ? { accountantNote: note } : {}) }, 'handover', version);
      if (next) onChanged('Handed over to the Head Accountant.', next);
    }
  }
  async function confirmCorrection() {
    if (!correcting) return;
    const firstEntry = !correcting.current?.trim();
    if (!firstEntry && !reason.trim()) { setErrs({ reason: 'A reason is required for every correction.' }); return; }
    const next = await run({ kind: 'correct_accounting', field: correcting.field, value, ...(firstEntry ? {} : { reason }) }, 'correct');
    if (next) onChanged(firstEntry ? 'Saved.' : 'Correction recorded with its reason in the history below.', next);
  }
  // fix10 zero typing: amounts come from the single linked DataMan purchase bill
  // (TaxableValue, CGST+SGST+UGST+IGST, TDS from the posted Ledger voucher).
  const dmBill = uniqueDataManBill(p.dataManSources);
  const dmAmounts = dmBill ? {
    invoiceAmount: dmBill.taxableValue?.trim() || '',
    gstAmount: dataManGstTotal(dmBill) ?? '',
    tdsAmount: dmBill.postedInLedger ? (dmBill.tds?.trim() || '0.00') : '',
  } : null;
  function openAmounts() {
    setAmt(amountsRecorded
      ? { invoiceAmount: amounts?.invoiceAmount ?? '', gstAmount: amounts?.gstAmount ?? '', tdsAmount: amounts?.tdsAmount ?? '' }
      : { invoiceAmount: dmAmounts?.invoiceAmount || amounts?.invoiceAmount || '', gstAmount: dmAmounts?.gstAmount || amounts?.gstAmount || '', tdsAmount: dmAmounts?.tdsAmount || amounts?.tdsAmount || '' });
    setReason(''); setErrs({}); w.setError(null); setAmountDlg(true);
  }
  async function confirmAmounts() {
    const ex: Record<string, string> = {};
    for (const f of ['invoiceAmount', 'gstAmount', 'tdsAmount'] as const) if (!MONEY.test(amt[f].trim())) ex[f] = 'Enter an amount in rupees with at most 2 decimals.';
    if (!Object.keys(ex).length && netPayable(amt.invoiceAmount, amt.gstAmount, amt.tdsAmount) === null) ex.tdsAmount = biText(L.netNegative);
    if (amountsRecorded && !reason.trim()) ex.reason = 'A reason is required to change recorded amounts.';
    setErrs(ex); if (Object.keys(ex).length) return;
    const r = await w.run('amounts', (k) => api.accountingAction(p.id, { kind: 'record_amounts', invoiceAmount: amt.invoiceAmount.trim(), gstAmount: amt.gstAmount.trim(), tdsAmount: amt.tdsAmount.trim(), ...(amountsRecorded ? { reason: reason.trim() } : {}) }, opts(k)), { amt, reason, version: p.version });
    if (r.ok) { setAmountDlg(false); onChanged(amountsRecorded ? 'Amounts changed with your reason.' : 'Amounts recorded.', r.data); }
    else if (r.error?.code === 'VALIDATION_FAILED') setErrs(r.error.fields);
  }

  const stageTag = acc && <Tag tone={accountingStageMeta[acc.stage].tone}>{accountingStageMeta[acc.stage].label}</Tag>;
  const checkRows: { type: CheckType; label: BiLabel }[] = [
    { type: 'bill_passed', label: L.checkBill }, { type: 'gst_checked', label: L.checkGst }, { type: 'tds_checked', label: L.checkTds },
  ];

  return (
    <div className="flex min-w-0 flex-col gap-12">
      {/* F-27 (v0.8.5): while a dialog is open its own WriteError shows the error; the page copy stays hidden. */}
      <WriteError error={dlg || correcting || amountDlg || issueFor ? null : w.error} onReload={() => onChanged('')} className="-mb-6" />
      {header}
      {documents}

      {/* (3) Verification — the three accountant checks, then the stage's own work. */}
      <Card title={<Bi l={L.verification} />} actions={stageTag}>
      {!acc ? (
        <>
          <p className="text-[16px] text-ink">Head Office has verified the documents. Accounts can start the accounting review.</p>
          {canStart && (
            <div className="mt-4">
              <Button onClick={async () => { const next = await run({ kind: 'start_accounting' }, 'start'); if (next) onChanged('Accounting started. This package is now with the Accountant.', next); }} loading={w.busy === 'start'}>
                Start accounting
              </Button>
            </div>
          )}
          {!interactive && <Note>Sent to Accounts after Head Office verification.</Note>}
        </>
      ) : (
        <>
          {/* v0.8.2 (B-02/F-06): returned to Head Office, then re-verified — Accounts restarts the same record. */}
          {p.status === 'returned_to_ho' && (
            <p className="mb-6 text-[16px] text-ink" data-testid="returned-to-ho"><Bi l={L.statusReturnedToHo} />. {interactive ? 'Waiting for Head Office to re-verify the documents or ask the Gate for a correction.' : ''}</p>
          )}
          {p.status === 'verified' && (
            <div className="mb-6">
              <p className="text-[16px] text-ink">Head Office re-verified the documents. Accounts can start the accounting review again.</p>
              {canStart && (
                <div className="mt-4">
                  <Button data-testid="restart-accounting" onClick={async () => { const next = await run({ kind: 'start_accounting' }, 'start'); if (next) onChanged('Accounting restarted. This package is with the Accountant again.', next); }} loading={w.busy === 'start'}>
                    <Bi l={L.restartAccounting} />
                  </Button>
                </div>
              )}
            </div>
          )}
          {/* Stage guidance — one sentence per stage, for the role actually holding the ball. */}
          {p.status === 'with_accounting' && (
            <p className="mb-6 text-[16px] text-ink">
              {canWork ? 'Check the papers above, mark each check, record the amounts and the accounting reference, then hand over to the Head Accountant.'
                : `With the Accountant since ${formatDateTime(acc.startedAt)} (${acc.startedBy}).`}
            </p>
          )}
          {p.status === 'with_head_accountant' && !canHead && (
            <p className="mb-6 text-[16px] text-ink">{`Waiting for the Head Accountant (since ${acc.submittedAt ? formatDateTime(acc.submittedAt) : '—'}).`}</p>
          )}
          {p.status === 'accounting_approved' && (
            <p className="mb-6 text-[16px] text-ink">
              {canPost ? 'Approved. Post the bill to finish the accounting chain.' : 'Approved by the Head Accountant. Waiting for posting.'}
            </p>
          )}
          {p.status === 'bill_posted' && (
            <Note>Bill posted — the accounting chain is complete. The DataMan milestones below stay a separate Head Office track (internal bill posting ≠ external ERP confirmation).</Note>
          )}

          {/* The three checks: editable for the Accountant while it is with them, read-only for everyone else. */}
          <ul className="mb-6 border-t border-rule" data-testid="verification-checks">
            {checkRows.map(({ type, label }) => {
              const c = getCheck(type); const st = getStatus(type);
              return (
                <li key={type} className="flex min-h-11 flex-wrap items-center justify-between gap-x-4 gap-y-1 border-b border-rule py-2">
                  <div className="min-w-0">
                    <p className="text-[16px] font-medium text-ink"><Bi l={label} /></p>
                    <p className="text-[15px] text-muted">
                      {st === 'ok' && <><Tag tone="success">{L.checked.en} · {L.checked.mr}</Tag>{c?.checkedBy ? <span className="ml-2">{c.checkedBy}{c.checkedAt ? ` · ${formatDateTime(c.checkedAt)}` : ''}</span> : null}</>}
                      {st === 'issue' && <><Tag tone="danger">{L.issue.en} · {L.issue.mr}</Tag>{c?.note ? <span className="ml-2 text-ink-soft">{c.note}</span> : null}</>}
                      {st === 'pending' && <Bi l={L.notChecked} />}
                    </p>
                  </div>
                  {checksEditable && (
                    <div className="flex shrink-0 flex-wrap items-center gap-x-5 gap-y-1">
                      {st !== 'ok' && <button type="button" className="act" data-testid={`mark-checked-${type}`} onClick={() => setCheck(type, 'ok')}><Bi l={L.markChecked} /></button>}
                      <button type="button" className="act" data-testid={`note-issue-${type}`} onClick={() => { setIssueText(c?.note ?? ''); setErrs({}); setIssueFor(type); }}><Bi l={L.noteIssue} /></button>
                    </div>
                  )}
                </li>
              );
            })}
          </ul>

 {/* B-11 (v0.8.4): money fields — invoice (before GST), GST, TDS and the server's net payable. */}
          <div className="mb-6" data-testid="amounts">
            <div className="flex flex-wrap items-center justify-between gap-2">
              <h3 className="kicker"><Bi l={L.amounts} /></h3>
              {canAmounts && <button type="button" className="act" data-testid="edit-amounts" onClick={openAmounts}><Bi l={amountsRecorded ? L.changeAmounts : L.recordAmounts} /></button>}
            </div>
            <dl className={kvGrid}>
              <ReadOnlyItem label={biText(L.invoiceAmount)} value={formatRupees(amounts?.invoiceAmount)} mono />
              <ReadOnlyItem label={biText(L.gstAmount)} value={formatRupees(amounts?.gstAmount)} mono />
              <ReadOnlyItem label={biText(L.tdsAmount)} value={formatRupees(amounts?.tdsAmount)} mono />
              <ReadOnlyItem label={biText(L.netPayable)} value={<span data-testid="net-payable">{formatRupees(amounts?.netPayable)}</span>} mono />
            </dl>
            {p.status === 'accounting_approved' && interactive && <Note><span data-testid="locked-after-approval"><Bi l={L.lockedAfterApproval} /></span></Note>}
          </div>

          <div className="mb-6">
            <AccountingFieldRow label="Accounting reference (as typed)" value={acc.accountingRef} mono field="accountingRef"
              editable={!!canCorrect && p.status !== 'verified'} onCorrect={openCorrect} />
            <AccountingFieldRow label="Accountant note" value={acc.accountantNote} field="accountantNote"
              editable={!!canCorrect && p.status !== 'verified'} onCorrect={openCorrect} />
            {!isHead && <AccountingFieldRow label="Head Accountant note" value={acc.headAccountantNote} field="headAccountantNote"
              editable={!!canCorrectHeadNote && p.status !== 'verified'} onCorrect={openCorrect} />}
          </div>

          {/* Head Accountant: checks above are read-only; their own decision lives here. */}
          {isHead && (
            <div className="mt-8" data-testid="approve-return">
              <h3 className="kicker mb-2"><Bi l={L.approveReturn} /></h3>
              {canHead && <p className="mb-3 text-[16px] text-ink">Approve the accounting, or return it to the Accountant (or to Head Office) with a reason. Use the buttons at the bottom of the page.</p>}
              <AccountingFieldRow label="Head Accountant note" value={acc.headAccountantNote} field="headAccountantNote"
                editable={!!canCorrectHeadNote && p.status !== 'verified'} onCorrect={openCorrect} />
            </div>
          )}

          {acc.corrections.length > 0 && (
            <div className="mt-8">
              <h3 className="kicker mb-2">Corrections (authorized, with reason)</h3>
              <TableWrap>
                <table className="tbl min-w-[640px]">
                  <thead><tr>
                    <th scope="col">Field</th><th scope="col">Was</th><th scope="col">Now</th><th scope="col">Reason</th><th scope="col">By</th><th scope="col">When</th>
                  </tr></thead>
                  <tbody>
                    {acc.corrections.slice().reverse().map((c) => (
                      <tr key={c.id}>
                        <td>{CORRECTION_FIELD_LABEL[c.field] ?? c.field}</td>
                        <td className="font-mono text-[15px]">{c.oldValue ?? '—'}</td>
                        <td className="font-mono text-[15px] font-medium">{c.newValue ?? '—'}</td>
                        <td className="text-[15px]">{c.reason}</td>
                        <td className="text-ink-soft">{c.correctedBy}</td>
                        <td className="nowrap text-[15px] text-muted">{formatDateTime(c.correctedAt)}</td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </TableWrap>
            </div>
          )}
        </>
      )}
      </Card>

      {after}

      {/* Stage actions — sticky bottom bar (Part B), unchanged. */}
      {acc && (canWork || canHead || canPost || canReturnHo) && (
        <div className="sticky bottom-0 z-10 flex flex-wrap items-center justify-end gap-3 border-t border-rule bg-surface/95 px-4 py-3 pb-[calc(0.75rem+env(safe-area-inset-bottom))] backdrop-blur-sm">
          {checksEditable && (existingChecks?.checks?.length || checks.checks.some((c) => c.status === 'ok' || c.status === 'issue')) && (
            <Button onClick={() => { void recordChecks(); }} loading={w.busy === 'checks'}>
              Record checks
            </Button>
          )}
          {checksEditable && !allRecorded && <span className="text-[15px] text-muted" data-testid="handover-needs-checks"><Bi l={L.recordAllChecks} /></span>}
          {checksEditable && allRecorded && !amountsRecorded && <span className="text-[15px] text-muted" data-testid="handover-needs-amounts"><Bi l={L.amountsNeeded} /></span>}
          {(canHead || canPost) && preparedByMe && <span className="text-[15px] text-muted" data-testid="maker-checker-note"><Bi l={L.makerChecker} /></span>}
          {(canHead || canPost) && !preparedByMe && !serverAllOk && <span className="text-[15px] text-muted" data-testid="checks-must-pass"><Bi l={L.checksMustPass} /></span>}
          {canWork && !isHead && <Button data-testid="handover" onClick={() => openDialog('handover')} loading={w.busy === 'handover' || w.busy === 'checks'} disabled={!allRecorded || !amountsRecorded}>
            Send to Head Accountant
          </Button>}
          {canHead && <Button variant="ghost" onClick={() => openDialog('return')} loading={w.busy === 'return'}>Return to Accountant</Button>}
          {canReturnHo && <Button variant="ghost" data-testid="return-to-ho" onClick={() => openDialog('returnHo')} loading={w.busy === 'returnHo'}><Bi l={L.returnToHo} /></Button>}
          {canHead && <Button data-testid="approve" onClick={() => openDialog('approve')} loading={w.busy === 'approve'} disabled={preparedByMe || !serverAllOk}>Approve accounting</Button>}
          {canPost && <Button data-testid="post-bill" onClick={() => openDialog('post')} loading={w.busy === 'post'} disabled={preparedByMe || !serverAllOk}>Post bill…</Button>}
        </div>
      )}

      <FormDialog open={!!issueFor} busy={false} onCancel={() => setIssueFor(null)} title={`${L.noteIssue.en} / ${L.noteIssue.mr}`} confirmLabel="Save"
        onConfirm={() => {
          if (!issueText.trim()) { setErrs({ issue: 'Describe the issue.' }); return; }
          if (issueFor) setCheck(issueFor, 'issue', issueText.trim());
          setIssueFor(null);
        }}>
        <TextAreaField label={`${L.issueNote.en} / ${L.issueNote.mr}`} required rows={3} maxLength={500} value={issueText} onChange={(e) => setIssueText(e.target.value)} error={errs.issue} />
        <Note>Saved with the other checks when you press “Record checks”.</Note>
      </FormDialog>

      <FormDialog open={!!dlg} busy={!!w.busy} onCancel={() => setDlg(null)} onConfirm={confirmDialog}
        title={dlg === 'post' ? 'Post this bill?' : dlg === 'approve' ? 'Approve this accounting?' : dlg === 'return' ? 'Return to the Accountant?' : dlg === 'returnHo' ? `${L.returnToHo.en}? / ${L.returnToHo.mr}?` : 'Hand over to the Head Accountant?'}
        confirmLabel={dlg === 'post' ? 'Post bill' : dlg === 'approve' ? 'Approve' : dlg === 'return' || dlg === 'returnHo' ? 'Return' : 'Hand over'}>
        <WriteError error={w.error?.code === 'VALIDATION_FAILED' ? null : w.error} onReload={() => { setDlg(null); onChanged(''); }} />
        {dlg === 'post' && (
          <>
            <p>All documents are checked and the accounting is approved. Posting is final: a posted bill cannot be posted again or corrected here.</p>
            <TextField label="Bill reference" required mono maxLength={40} value={billRef} onChange={(e) => setBillRef(e.target.value)}
              error={errs.billRef} hint="Typed exactly as it appears — leading zeros are kept." />
            <TextAreaField label="Note (optional)" rows={2} maxLength={500} value={note} onChange={(e) => setNote(e.target.value)} error={errs.note} />
            <Note>“Bill Posted” is the internal accounting status. The DataMan milestones (Plant Head approval, voucher, posting) are confirmed by Head Office separately.</Note>
          </>
        )}
        {dlg === 'approve' && (
          <>
            <p>The Accountant handed this package over. Approving records your approval; posting the bill is a separate final step.</p>
            <TextAreaField label="Note (optional)" rows={2} maxLength={1000} value={note} onChange={(e) => setNote(e.target.value)} error={errs.headAccountantNote} />
          </>
        )}
        {dlg === 'return' && (
          <>
            <p>The package goes back to the Accountant. Your reason is recorded in the history.</p>
            <TextAreaField label="What should the Accountant check?" required rows={3} maxLength={1000} value={reason} onChange={(e) => setReason(e.target.value)} error={errs.reason} />
          </>
        )}
        {dlg === 'returnHo' && (
          <>
            <p>The package goes back to Head Office. Head Office re-verifies the documents or asks the Gate for a correction; Accounts then starts again. Your reason is recorded in the history.</p>
            <fieldset>
              <legend className="mb-1.5 text-[15px] font-medium text-ink"><Bi l={L.failedChecks} /></legend>
              {checkRows.map(({ type, label }) => (
                <CheckboxField key={type} checked={failed.includes(type)} onChange={(on) => setFailed((x) => (on ? [...x.filter((y) => y !== type), type] : x.filter((y) => y !== type)))}>
                  <Bi l={label} />
                </CheckboxField>
              ))}
              {errs.failedChecks && <p role="alert" className="mt-1 text-[15px] text-problem">{errs.failedChecks}</p>}
            </fieldset>
            <TextAreaField label={`${L.returnToHoReason.en} / ${L.returnToHoReason.mr}`} required rows={3} maxLength={1000} value={reason} onChange={(e) => setReason(e.target.value)} error={errs.reason} />
          </>
        )}
        {dlg === 'handover' && (
          <>
            <p>You confirm the accounting entries are complete. The Head Accountant then approves and posts the bill.</p>
            <TextAreaField label="Note (optional)" rows={2} maxLength={1000} value={note} onChange={(e) => setNote(e.target.value)} error={errs.accountantNote} />
            {checksDirty && <Note><span data-testid="handover-saves-checks"><Bi l={L.checksSavedOnHandover} /></span></Note>}
            {errs.checks && <p role="alert" className="text-[15px] text-problem">{errs.checks}</p>}
          </>
        )}
      </FormDialog>

      <FormDialog open={!!correcting} busy={!!w.busy} onCancel={() => setCorrecting(null)} onConfirm={confirmCorrection}
        title={correcting?.current?.trim() ? 'Correct with reason' : correcting?.field === 'accountingRef' ? biText(L.enterRef) : 'Enter'}
        confirmLabel={correcting?.current?.trim() ? 'Record correction' : 'Save'}>
        <WriteError error={w.error?.code === 'VALIDATION_FAILED' ? null : w.error} onReload={() => { setCorrecting(null); onChanged(''); }} />
        <p>Current value: <span className="font-mono font-medium text-ink">{correcting?.current ?? '—'}</span></p>
        <TextField label={correcting?.field === 'accountingRef' ? 'New accounting reference' : correcting?.field === 'accountantNote' ? 'New accountant note' : 'New Head Accountant note'}
          required mono={correcting?.field === 'accountingRef'} maxLength={correcting?.field === 'accountingRef' ? 40 : 1000}
          value={value} onChange={(e) => setValue(e.target.value)} error={errs.value} />
        {correcting?.current?.trim() ? (
          <>
            <TextAreaField label="Reason (kept in the audit history)" required rows={2} maxLength={500} value={reason} onChange={(e) => setReason(e.target.value)} error={errs.reason} />
            <Note>Every correction keeps the old value, the new value, the reason, who and when. Nothing is overwritten silently.</Note>
          </>
        ) : <Note>First entry — recorded in the history. A later change needs a reason.</Note>}
      </FormDialog>

      <FormDialog open={amountDlg} busy={!!w.busy} onCancel={() => setAmountDlg(false)} onConfirm={confirmAmounts}
        title={biText(amountsRecorded ? L.changeAmounts : L.recordAmounts)} confirmLabel="Save">
        <WriteError error={w.error?.code === 'VALIDATION_FAILED' ? null : w.error} onReload={() => { setAmountDlg(false); onChanged(''); }} />
        {dmBill && <FromDataMan>From DataMan bill {dmBill.docId}: taxable {formatRupees(dmBill.taxableValue ?? null)}, GST {formatRupees(dataManGstTotal(dmBill) ?? null)}, net {formatRupees(dmBill.netAmount ?? null)}{dmBill.roundOff && Number(dmBill.roundOff) !== 0 ? ` (round-off ${dmBill.roundOff})` : ''}. {dmBill.postedInLedger ? `TDS ${formatRupees(dmBill.tds ?? '0.00')} from the posted voucher.` : 'TDS appears once the bill is posted in DataMan.'}</FromDataMan>}
        <TextField label={biText(L.invoiceAmount)} required mono inputMode="decimal" maxLength={15} value={amt.invoiceAmount} onChange={(e) => setAmt((a) => ({ ...a, invoiceAmount: e.target.value }))} error={errs.invoiceAmount} />
        <TextField label={biText(L.gstAmount)} required mono inputMode="decimal" maxLength={15} value={amt.gstAmount} onChange={(e) => setAmt((a) => ({ ...a, gstAmount: e.target.value }))} error={errs.gstAmount} />
        <TextField label={biText(L.tdsAmount)} required mono inputMode="decimal" maxLength={15} value={amt.tdsAmount} onChange={(e) => setAmt((a) => ({ ...a, tdsAmount: e.target.value }))} error={errs.tdsAmount} />
        <p className="text-[16px]"><Bi l={L.netPayable} />: <span className="font-mono font-medium" data-testid="net-preview">{formatRupees(netPayable(amt.invoiceAmount, amt.gstAmount, amt.tdsAmount))}</span></p>
        {amountsRecorded && <TextAreaField label={biText(L.changeReason)} required rows={2} maxLength={500} value={reason} onChange={(e) => setReason(e.target.value)} error={errs.reason} />}
      </FormDialog>
    </div>
  );
}

/** One package under accounting. Read-only outside the accounting stage actions. */
export function AccountingPackagePage() {
  const { id = '' } = useParams();
  const { state, reload, setData } = useAsync(() => api.getPackage(id), [id]);
  const [notice, setNotice] = useState<string | null>(null);
  const changed = (m: string, upd?: DocumentPackageView) => { setNotice(m); if (upd) setData(upd); else reload(); };
  const crumbs = [{ label: 'Accounting Queue', to: '/accounting' }, { label: 'Package' }];

  if (state.status === 'loading' && !state.data) return <><PageHeader title="Package" crumbs={crumbs} /><LoadingState /></>;
  if (state.status === 'error' && !state.data) return <><PageHeader title="Package" crumbs={crumbs} /><ErrorState error={state.error} onRetry={reload} /></>;
  const p: DocumentPackageView = state.data!;

  return (
    <>
      <PageHeader mono title={p.packageRef} crumbs={crumbs}
        status={<StatusLine items={[<PackageStatusTag key="s" p={p} />, <span key="o" className="text-muted">Next with {statusMeta(p.status).owner}</span>]} />}
        description={<>{p.supplierDisplayName} · Invoice <span className="font-mono text-ink">{p.invoiceRef ?? 'not entered'}</span></>} />
      {notice && <Alert tone="success" className="mb-8">{notice}</Alert>}

      <AccountingCase p={p} onChanged={changed} />
    </>
  );
}

/** v0.8.1 case body in the fixed order: case header, documents, verification, DataMan, tracker. */
export function AccountingCase({ p, onChanged }: { p: DocumentPackageView; onChanged: (msg: string, updated?: DocumentPackageView) => void }) {
  const { user } = useAuth();
  const changed = onChanged;
  const interactive = can(user, 'accounting.inbox');
  const grnRefs = [...new Set(p.visits.map((v) => v.officialGrnRef).filter((r): r is string => !!r))];
  return (
      <div className="mx-auto min-w-0 max-w-[1216px] flex flex-col pb-24 gap-12">
        <DataManPackageSources sources={p.dataManSources} />
        <AccountingPanel p={p} onChanged={changed} interactive={interactive}
          header={(
            <Card title={<Bi l={L.caseHeader} />}>
              <dl className={kvGrid} data-testid="case-header">
                <ReadOnlyItem label={`${L.caseNo.en} / ${L.caseNo.mr}`} value={p.packageRef} mono />
                <ReadOnlyItem label={`${L.supplier.en} / ${L.supplier.mr}`} value={p.supplierDisplayName} />
                <ReadOnlyItem label={`${L.invoiceNo.en} / ${L.invoiceNo.mr}`} value={p.invoiceRef ?? '—'} mono />
                <ReadOnlyItem label={`${L.grnNo.en} / ${L.grnNo.mr}`} value={grnRefs.length ? grnRefs.join(', ') : '—'} mono />
                <ReadOnlyItem label={`${L.netPayable.en} / ${L.netPayable.mr}`} mono value={p.accounting?.amounts?.netPayable ? formatRupees(p.accounting.amounts.netPayable) : <span className="text-muted">{L.amountPending.en} · {L.amountPending.mr}</span>} />
                <ReadOnlyItem label={`${L.status.en} / ${L.status.mr}`} value={<PackageStatusTag p={p} />} />
              </dl>
            </Card>
          )}
          documents={(
            <Card title={<Bi l={L.documents} />}>
              <Checklist p={p} mode="ho" editable={false} reviewing={false} onChanged={changed} />
            </Card>
          )}
          after={(
            <>
              <ErpPanel p={p} canConfirm={can(user, 'erp.confirm')} onChanged={changed} />
              <TruckTracker tracker={buildTracker(p.visits, journeyFromPackage(p))} history={<Timeline events={p.history.slice().reverse()} />} />
              <div className="grid gap-12 xl:grid-cols-[minmax(0,1fr)_minmax(0,1.7fr)] xl:gap-14">
                <Card title="Package"><PackageFacts p={p} /></Card>
                <Card title="Linked trucks"><LinkedVisits p={p} linkToVisit={can(user, 'receiving.view')} /></Card>
              </div>
            </>
          )} />
      </div>
  );
}
