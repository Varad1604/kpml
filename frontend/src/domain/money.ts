/**
 * v0.8.4 (B-11): rupee amounts as decimal strings (same rule as the backend moneySchema).
 * Net payable = invoice value (before GST) + GST − TDS, computed in paise (no float error).
 */
export const MONEY = /^\d{1,12}(\.\d{1,2})?$/;
export function netPayable(invoice: string, gst: string, tds: string): string | null {
  const paise = (value: string) => { const [whole, fraction = ''] = value.trim().split('.'); return BigInt(whole || '0') * 100n + BigInt((fraction + '00').slice(0, 2)); };
  if (![invoice, gst, tds].every((v) => MONEY.test(v.trim()))) return null;
  const net = paise(invoice) + paise(gst) - paise(tds);
  if (net < 0n) return null;
  return `${net / 100n}.${String(net % 100n).padStart(2, '0')}`;
}
/** ₹1,17,000.00 (Indian grouping), or an em dash for null. */
export function formatRupees(value: string | null | undefined): string {
  if (value === null || value === undefined) return '—';
  const [whole, fraction = '00'] = value.split('.');
  const w = whole ?? '0';
  const last3 = w.slice(-3); const rest = w.slice(0, -3);
  const grouped = rest ? `${rest.replace(/\B(?=(\d{2})+(?!\d))/g, ',')},${last3}` : last3;
  return `₹${grouped}.${(fraction + '00').slice(0, 2)}`;
}
