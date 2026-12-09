import { describe, expect, it } from 'vitest';
import { isGrnBeforeQc } from './grnBeforeQc';
import { hasRecordedGrn } from './status';
import { visit } from '../test/fixtures081';

describe('isGrnBeforeQc (V-7)', () => {
  it('does not count a pre-QC DataMan reference as a recorded GRN', () => {
    const preQc = visit({ qcStatus: 'pending', grnStatus: 'reference_recorded', officialGrnRef: 'QA-GRN-BEFORE-QC' });
    expect(hasRecordedGrn(preQc)).toBe(false);
    expect(isGrnBeforeQc(preQc)).toBe(true);
  });

  it('flags a DataMan source GRN that is not yet a recorded GRN', () => {
    const visit = { grnStatus: 'not_recorded' as const, qcStatus: 'pending' as const, officialGrnRef: 'QA-GRN-BEFORE-QC' };
    expect(isGrnBeforeQc(visit)).toBe(true);
  });

  it('flags a GRN while QC is not final', () => {
    for (const qcStatus of ['pending', 'in_progress', 'submitted', 'returned', 'rejected'] as const) {
      expect(isGrnBeforeQc({ officialGrnRef: 'QA-GRN-BEFORE-QC', qcStatus })).toBe(true);
    }
  });
  it('does not flag an accepted load or a truck with no source GRN', () => {
    for (const qcStatus of ['accepted', 'accepted_with_deduction'] as const) {
      expect(isGrnBeforeQc({ officialGrnRef: 'QA-GRN-AFTER-QC', qcStatus })).toBe(false);
    }
    expect(isGrnBeforeQc({ officialGrnRef: null, qcStatus: 'pending' })).toBe(false);
  });
});
