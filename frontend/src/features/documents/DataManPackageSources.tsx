import { Card } from '../../components/ui/Layout';
import { Button } from '../../components/ui/Button';
import { relativeAge } from '../../lib/format';
import type { DataManDeduction, DataManPackageRecord, DocumentPackageView } from '../../domain/types';
import { formatRupees } from '../../domain/money';

/** DataMan approval text is "<done>/<needed> <approver>" (e.g. "1/1 VINOD S") with ApprovedDate.
 *  Uses the server's `approved` flag when present; NULL status = pending. */
export function isDataManApproved(r: Pick<DataManPackageRecord, 'approved' | 'approvalStatus' | 'approvedDate'> | undefined | null): boolean {
  if (!r) return false;
  if (typeof r.approved === 'boolean') return r.approved;
  const status = r.approvalStatus?.trim() ?? '';
  if (!status || !r.approvedDate?.trim()) return false;
  if (status.toUpperCase() === 'A') return true;
  const m = /^(\d+)\s*\/\s*(\d+)/.exec(status);
  return !!m && Number(m[2]) > 0 && Number(m[1]) >= Number(m[2]);
}

const money = (v?: string | null) => (v?.trim() ? formatRupees(v.trim().replace(/^(-?)(\d+)$/, '$1$2.00')) : undefined);
const qty = (v?: string | null, unit?: string | null) => (v?.trim() ? `${v.trim()} ${unit?.trim() || ''}`.trim() : undefined);
const pct = (v?: string | null) => (v?.trim() ? `${Number(v)}%` : undefined);

/** GST total on a DataMan bill (CGST + SGST + UGST + IGST) as rupees with 2 decimals, or undefined. */
export function dataManGstTotal(b: DataManPackageRecord | undefined): string | undefined {
  if (!b) return undefined;
  const parts = [b.cgst, b.sgst, b.ugst, b.igst].map((x) => x?.trim()).filter((x): x is string => !!x);
  if (!parts.length) return undefined;
  const paise = parts.reduce((t, x) => t + Math.round(Number(x) * 100), 0);
  return (paise / 100).toFixed(2);
}

function Deductions({ list, unit }: { list: DataManDeduction[]; unit?: string | null }) {
  if (!list.length) return <p className="text-muted">No quality deductions on this GRN in DataMan.</p>;
  return <table className="tbl mt-2"><thead><tr>
    <th scope="col">Deduction</th><th scope="col">Found</th><th scope="col">Allowed</th><th scope="col">Deducted</th><th scope="col">Weight</th><th scope="col">Amount</th>
  </tr></thead><tbody>
    {list.map((d, i) => <tr key={`${d.code}-${i}`}>
      <td>{d.name ?? d.code}</td><td className="font-mono">{pct(d.foundPer) ?? '—'}</td><td className="font-mono">{pct(d.allowedPer) ?? '—'}</td>
      <td className="font-mono">{pct(d.deductedPer) ?? '—'}</td><td className="font-mono">{qty(d.deductedQty, unit) ?? '—'}</td><td className="font-mono">{money(d.amount) ?? '—'}</td>
    </tr>)}
  </tbody></table>;
}

/** The supplier invoice No. DataMan writes on the GRN (PChallan.MfgBillNo) before the purchase
 *  bill exists; used only when every linked challan names the same one. */
export function uniqueDataManPartyInvoice(sources: DocumentPackageView['dataManSources']): string | undefined {
  if (!sources?.length || sources.some((source) => !source.challans?.length)) return undefined;
  const numbers = new Set(sources.flatMap((source) => source.challans ?? []).map((c) => c.partyInvoice?.trim() || ''));
  if (numbers.size !== 1) return undefined;
  const only = numbers.values().next().value;
  return only || undefined;
}

export function uniqueDataManBill(sources: DocumentPackageView['dataManSources']) {
  if (!sources?.length || sources.some((source) => !source.bills?.length)) return undefined;
  const bills = new Map(sources.flatMap((source) => source.bills ?? []).map((bill) => [bill.docId, bill]));
  return bills.size === 1 ? bills.values().next().value : undefined;
}

function RecordFields({ record, bill }: { record: DataManPackageRecord; bill: boolean }) {
  const approved = isDataManApproved(record);
  const u = record.unit;
  const fields: [string, string | null | undefined][] = bill
    ? [
        ['Supplier invoice', record.invoice], ['Invoice date', record.invoiceDate],
        ['Document voucher', record.documentVoucher],
        ['Quantity billed', qty(record.billQty, 'MT')], ['Rate', money(record.rate)],
        ['Paid on', record.weightPaidOn ? (record.weightPaidOn.toUpperCase() === 'D' ? 'Party document weight' : `Mill weight (${record.weightPaidOn})`) : undefined],
        ['Taxable value', money(record.taxableValue)], ['GST rate', pct(record.gstPer)],
        ['CGST', money(record.cgst)], ['SGST', money(record.sgst)], ['UGST', money(record.ugst)], ['IGST', money(record.igst)],
        ['Round-off', money(record.roundOff)], ['Net amount', money(record.netAmount)],
        ['TDS', record.postedInLedger ? (record.tds ? `${money(record.tds)}${record.tdsPer ? ` @ ${Number(record.tdsPer)}%` : ''}${record.tdsOnAmount ? ` on ${money(record.tdsOnAmount)}` : ''}` : 'None on the posted voucher') : 'Not posted yet'],
        ['TDS section', record.tdsSection],
        ['Posted in DataMan', record.postedInLedger ? `Yes${record.postedDate ? `, ${record.postedDate}` : ''}` : 'No'],
        ['Prepared by', record.preparedBy], ['On hold', record.onHold ? 'Yes' : undefined],
        ['Currency', record.currency], ['Transfer status', record.transferStatus], ['Transfer date', record.transferDate],
      ]
    : [['Party challan', record.challan], ['GRN No.', record.grn], ['GRN date', record.grnDate],
        ['Supplier invoice (on GRN)', record.partyInvoice], ['Lorry receipt (GR No.)', record.lorryReceipt],
        ['Party quantity', qty(record.partyQty, u)], ['Received quantity', qty(record.receivedQty, u)],
        ['Impurity (weight)', qty(record.impurityQty, u)], ['Accepted quantity', qty(record.acceptedQty, u)],
        ['Rate', money(record.rate)], ['GRN amount', money(record.amount)], ['GRN net amount', money(record.netAmount)],
        ['Foreign currency amount', record.fcAmount ? `${record.fcAmount}${record.currency ? ` (${record.currency})` : ''}` : undefined],
        ['FC rate', record.fcRate], ['Exchange rate', record.exchangeRate],
        ['Lot No.', record.lotNo], ['Remark', record.remark], ['Verified by', record.verifiedBy], ['Verified date', record.verifiedDate]];
  const rows = ([
    ['Voucher no.', record.voucher], ...fields,
    ['ERP approval', record.approvalStatus?.trim() ? `${approved ? 'Approved' : 'Pending'} (${record.approvalStatus.trim()})` : 'Pending'],
    ['Approved by', record.approvedBy], ['Approval date', record.approvedDate], ['E-way bill', record.eWayBill],
    ['ERP file reference', record.fileManagerId],
  ] as [string, string | null | undefined][]).filter(([, value]) => value?.trim());
  return <div className="rounded-xl border border-rule p-4">
    <h4 className="font-semibold">{bill ? 'Purchase bill' : 'Purchase challan (GRN)'} <span className="font-mono">{record.docId}</span></h4>
    <dl className="mt-2 grid gap-3 sm:grid-cols-2">
      {rows.map(([label, value]) => <div key={label}><dt className="text-muted">{label}</dt><dd className="break-words">{value}</dd></div>)}
    </dl>
    {!bill && record.deductions === null && <p className="mt-2">DataMan quality deductions are temporarily unavailable.</p>}
    {!bill && record.deductions && <div className="mt-3"><h5 className="font-semibold">Quality deductions (DataMan)</h5><Deductions list={record.deductions} unit={u} /></div>}
  </div>;
}

/**
 * The page keeps its last good read of these records for two minutes; `onRefresh` reads
 * DataMan again. `stale`: DataMan did not answer in time and an earlier read is shown.
 */
export function DataManPackageSources({ sources, readAt, stale, onRefresh, refreshing }: {
  sources: DocumentPackageView['dataManSources']; readAt?: string; stale?: boolean; onRefresh?: () => void; refreshing?: boolean;
}) {
  if (!sources?.length) return null;
  const read = readAt ? relativeAge(readAt) : '';
  const older = !!stale || (!!readAt && read !== 'just now');
  return <Card title="Linked DataMan records" subtitle={older && <span className="flex flex-wrap items-center gap-x-3">
    {stale
      ? <span className="text-signal">DataMan did not answer in time. Showing the read from {read}.</span>
      : <span>Read from DataMan {read}.</span>}
    {onRefresh && <Button size="sm" variant="secondary" onClick={onRefresh} disabled={refreshing}>{refreshing ? 'Reading DataMan…' : 'Read DataMan again'}</Button>}
  </span>}>
    <div className="flex flex-col gap-4">
      {sources.map(({ gateDocId, bills, challans }) => <section key={gateDocId} className="flex flex-col gap-2">
        <h3 className="font-semibold">Gate entry <span className="font-mono">{gateDocId}</span></h3>
        {bills === null && <p>DataMan purchase bills are temporarily unavailable.</p>}
        {challans === null && <p>DataMan challans are temporarily unavailable.</p>}
        {bills?.length === 0 && challans?.length === 0 && <p>No purchase bills or challans are linked in DataMan.</p>}
        {challans?.map((record) => <RecordFields key={record.docId} record={record} bill={false} />)}
        {bills?.map((record) => <RecordFields key={record.docId} record={record} bill />)}
      </section>)}
    </div>
  </Card>;
}
