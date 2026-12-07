import { describe, expect, it } from 'vitest';
import { financialYear, invoiceKey } from './invoiceKey';

describe('v0.8.3 invoice key (mirrors the backend)', () => {
  it('normalizes and uses the IST financial year', () => {
    expect(invoiceKey('  Supplier  A ', 'inv/0012', new Date('2026-11-04T10:00:00Z'))).toBe('supplier a|INV0012|2026-27');
    expect(invoiceKey('Supplier A', 'INV-0012', new Date('2026-11-04T10:00:00Z'))).toBe(invoiceKey('supplier a', ' inv 0012 ', new Date('2027-03-31T18:00:00Z')));
    expect(financialYear(new Date('2026-03-31T18:30:00Z'))).toBe('2026-27');
    expect(financialYear(new Date('2026-03-31T18:29:59Z'))).toBe('2025-26');
    expect(invoiceKey('Supplier A', '', new Date())).toBeNull();
  });
});
