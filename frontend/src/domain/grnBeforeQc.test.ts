import { describe, expect, it } from 'vitest';
import { isGrnBeforeQc } from './grnBeforeQc';

describe('isGrnBeforeQc (V-7)', () => {
  it('flags a GRN while QC is not final', () => {
    for (const qcStatus of ['pending', 'in_progress', 'submitted', 'returned'] as const) {
      expect(isGrnBeforeQc({ grnStatus: 'reference_recorded', qcStatus })).toBe(true);
    }
  });
  it('does not flag the normal order or a truck with no GRN', () => {
    for (const qcStatus of ['accepted', 'accepted_with_deduction', 'rejected'] as const) {
      expect(isGrnBeforeQc({ grnStatus: 'reference_recorded', qcStatus })).toBe(false);
    }
    expect(isGrnBeforeQc({ grnStatus: 'not_recorded', qcStatus: 'pending' })).toBe(false);
  });
});
