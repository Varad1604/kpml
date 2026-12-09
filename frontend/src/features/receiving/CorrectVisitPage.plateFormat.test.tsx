// @vitest-environment jsdom
// Round 10 R10-1: a corrected vehicle number not in Indian format is refused; a supervisor
// (canOverride from the server) gets a reason field and the reason is sent with the correction.
import { afterEach, expect, it, vi } from 'vitest';
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { createMemoryRouter, RouterProvider } from 'react-router-dom';
import { CorrectVisitPage } from './CorrectVisitPage';

const flags = vi.hoisted(() => ({ canOverride: false }));
const calls = vi.hoisted(() => [] as Record<string, unknown>[]);
vi.mock('../../auth/AuthContext', () => ({ useAuth: () => ({ user: { id: 'u', username: 'u', displayName: 'U', active: true, roles: ['gate_doc_authority'] } }) }));
const FIELD = 'Enter the vehicle number in Indian format: state code, 2-digit RTO number, 1-3 letters and 4 digits, for example MH20AB1234, or a BH-series number such as 22BH1234AB.';
vi.mock('../../api', async () => {
  const errors = await vi.importActual<typeof import('../../api/errors')>('../../api/errors');
  const visit = {
    id: 'v1', officialGateEntryRef: 'QA-R10-G1', vehicleNumber: 'MH20AB5555', supplierDisplayName: 'QA-R10 supplier',
    materialDisplayName: 'WASTE KRAFT', grossWeight: { value: '21000', unit: 'kg' }, exitStatus: 'on_premises', version: 3,
  };
  return {
    ...errors,
    api: {
      getVisit: async () => visit,
      getReferenceData: async () => ({ suppliers: ['QA-R10 supplier'], materials: ['WASTE KRAFT'] }),
      correctVisit: async (_id: string, input: Record<string, unknown>) => {
        calls.push(input);
        if (!input.plateFormatOverrideReason) {
          throw new errors.ApiError('VALIDATION_FAILED', FIELD, 422, { vehicleNumber: FIELD }, 'req', { serverCode: 'VEHICLE_NUMBER_FORMAT', canOverride: flags.canOverride });
        }
        return { ...visit, ...input, version: 4 };
      },
    },
  };
});
afterEach(() => { cleanup(); calls.length = 0; });

async function submitOdd() {
  render(<RouterProvider router={createMemoryRouter([
    { path: '/receiving/:id/correct', element: <CorrectVisitPage /> },
    { path: '/receiving/:id', element: <p>Visit page</p> },
  ], { initialEntries: ['/receiving/v1/correct'] })} />);
  const plate = await screen.findByLabelText(/Vehicle No/);
  fireEvent.change(plate, { target: { value: 'QA ODD 9' } });
  fireEvent.change(screen.getByLabelText(/Reason for correction/), { target: { value: 'Temporary registration plate' } });
  fireEvent.click(screen.getByText('Save correction'));
  await waitFor(() => expect(calls).toHaveLength(1));
}

it('shows the refusal and no override field without the supervisor right', async () => {
  flags.canOverride = false;
  await submitOdd();
  expect((await screen.findAllByText(FIELD)).length).toBeGreaterThan(0);
  expect(screen.getByText(/ask the Gate Operator \+ Document Authority/)).toBeTruthy();
  expect(screen.queryByLabelText(/Reason to accept this vehicle number/)).toBeNull();
});

it('sends the supervisor reason with the corrected plate', async () => {
  flags.canOverride = true;
  await submitOdd();
  const reason = await screen.findByLabelText(/Reason to accept this vehicle number/);
  fireEvent.change(reason, { target: { value: 'short' } });
  fireEvent.click(screen.getByText('Save correction'));
  expect(await screen.findByText(/at least 10 characters\)\./)).toBeTruthy();
  expect(calls).toHaveLength(1);
  fireEvent.change(screen.getByLabelText(/Reason to accept this vehicle number/), { target: { value: 'Temporary registration on the truck' } });
  fireEvent.click(screen.getByText('Save correction'));
  await waitFor(() => expect(calls).toHaveLength(2));
  expect(calls[1]?.plateFormatOverrideReason).toBe('Temporary registration on the truck');
  expect(calls[1]?.vehicleNumber).toBe('QA ODD 9');
});
