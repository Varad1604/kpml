// @vitest-environment jsdom
import { expect, it } from 'vitest';
import { render, screen } from '@testing-library/react';
import { visit } from '../../test/fixtures081';
import { TruckCard } from './TruckCard';

it('trims display text and does not present created time as a missing arrival time', () => {
  const truck = visit({
    officialGateEntryRef: '  GE-QA-TRIM  ',
    vehicleNumber: '  MH20AB1234  ',
    supplierDisplayName: '  Supplier QA  ',
    materialDisplayName: '  Kraft  ',
    arrivedAt: null,
    createdAt: '2026-12-09T01:00:00.000Z',
  });
  render(<TruckCard v={truck} actors={[]} />);

  expect(screen.getByText('GE-QA-TRIM')).toBeTruthy();
  expect(screen.getByText('Supplier QA')).toBeTruthy();
  expect(screen.getByText('Kraft')).toBeTruthy();
  expect(screen.getByText('Arrival not recorded')).toBeTruthy();
});

it('shows QC pending alongside the tare action for a truck awaiting its QC decision', () => {
  const truck = visit({ qcStatus: 'submitted', exitStatus: 'on_premises', tareWeight: null });
  const { getByText } = render(<TruckCard v={truck} actors={[]} action="Weigh empty truck" />);
  expect(getByText('QC pending')).toBeTruthy();
  expect(getByText(/Weigh empty truck/)).toBeTruthy();
});
