import { expect, it } from 'vitest';
import { visit } from '../test/fixtures081';
import { dataQualityWarnings, displayValue } from './dataQuality';

it('flags malformed DataMan visit values without changing the source record', () => {
  const source = visit({
    createdBy: 'erp_automation',
    supplierDisplayName: 'HO4231',
    materialDisplayName: 'WASTE PAPER`',
    vehicleNumber: 'BY HAND',
    arrivedAt: null,
    grossWeight: null,
  });

  expect(dataQualityWarnings(source)).toEqual([
    'Supplier code is missing material or loaded weight.',
    'Material has trailing characters.',
    'Vehicle is recorded as BY HAND.',
    'Arrival time is missing.',
  ]);
  expect(source.materialDisplayName).toBe('WASTE PAPER`');
});

it('does not flag staff-entered records and trims display placeholders', () => {
  expect(dataQualityWarnings(visit({ createdBy: 'gate-user', vehicleNumber: 'BY HAND' }))).toEqual([]);
  expect(displayValue('  Supplier A  ')).toBe('Supplier A');
  expect(displayValue('  ')).toBe('Not recorded');
});
