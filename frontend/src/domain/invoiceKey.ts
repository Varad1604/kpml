/**
 * v0.8.3 (B-08) — same rules as the backend's invoice-key.ts, used by the demo (mock) adapter so
 * demo mode refuses the same duplicate invoices: supplier + invoice No. + Indian financial year
 * (1 April – 31 March, IST) of the package's creation.
 */
const IST_OFFSET_MS = 330 * 60_000;
export const normalizeInvoiceRef = (value: string) => value.normalize('NFKC').toUpperCase().replace(/[\s\-/._\\]/g, '');
export const normalizeSupplier = (value: string) => value.normalize('NFKC').trim().replace(/\s+/g, ' ').toLowerCase();
export function financialYear(at: Date): string {
  const ist = new Date(at.getTime() + IST_OFFSET_MS);
  const start = ist.getUTCMonth() >= 3 ? ist.getUTCFullYear() : ist.getUTCFullYear() - 1;
  return `${start}-${String((start + 1) % 100).padStart(2, '0')}`;
}
export function invoiceKey(supplier: string | null | undefined, invoiceRef: string | null | undefined, at: Date): string | null {
  const invoice = invoiceRef ? normalizeInvoiceRef(invoiceRef) : '';
  const who = supplier ? normalizeSupplier(supplier) : '';
  return invoice && who ? `${who}|${invoice}|${financialYear(at)}` : null;
}
export const normalizeBillRef = (value: string) => value.trim().toUpperCase();
