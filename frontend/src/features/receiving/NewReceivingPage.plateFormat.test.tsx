// @vitest-environment jsdom
// Round 10 R10-1: a vehicle number not in Indian format is refused (422) with the server's
// example; only supervisors are offered the reason field that accepts an odd plate.
import { afterEach, expect, it, vi } from 'vitest';
import { cleanup, fireEvent, render, screen } from '@testing-library/react';
import { createMemoryRouter, RouterProvider } from 'react-router-dom';
import { NewReceivingPage } from './NewReceivingPage';
import { SERVER_CODE_ALIASES } from '../../api/http/httpAdapter';
import { PLATE_FORMAT_HINT, isPlateFormatRefusal, plateFormatOverridable } from '../../domain/plate';
import { ApiError } from '../../api/errors';

const auth = vi.hoisted(() => ({ roles: ['gate'] as string[] }));
const calls = vi.hoisted(() => [] as Record<string, unknown>[]);
const FIELD = 'Enter the vehicle number in Indian format: state code, 2-digit RTO number, 1-3 letters and 4 digits, for example MH20AB1234, or a BH-series number such as 22BH1234AB.';
vi.mock('../../auth/AuthContext', () => ({ useAuth: () => ({ user: { id: 'u', username: 'u', displayName: 'U', active: true, roles: auth.roles } }) }));
vi.mock('../../api', async () => {
  const errors = await vi.importActual<typeof import('../../api/errors')>('../../api/errors');
  return {
    ...errors,
    api: {
      getReferenceData: async () => ({ suppliers: ['QA-R10 supplier'], materials: ['WASTE KRAFT'] }),
      createVisit: async (values: Record<string, unknown>) => {
        calls.push(values);
        if (!values.plateFormatOverrideReason) {
          throw new errors.ApiError('VALIDATION_FAILED', FIELD, 422, { vehicleNumber: FIELD }, 'req-r10', {
            serverCode: 'VEHICLE_NUMBER_FORMAT', canOverride: auth.roles.includes('gate_doc_authority'),
          });
        }
        return { ...values, id: 'QA-R10-odd', createdAt: new Date().toISOString() };
      },
    },
  };
});
afterEach(() => { cleanup(); calls.length = 0; });

async function goToConfirm() {
  fireEvent.click(screen.getByText('Next'));
  const material = await screen.findByRole('combobox', { name: /^Material/ });
  const supplier = screen.getByRole('combobox', { name: /^Supplier/ });
  fireEvent.focus(supplier);
  fireEvent.click(await screen.findByRole('option', { name: 'QA-R10 supplier' }));
  fireEvent.focus(material);
  fireEvent.click(screen.getByRole('option', { name: 'WASTE KRAFT' }));
  fireEvent.click(screen.getByText('Next'));
  if (!(screen.getByLabelText(/Loaded truck weight/) as HTMLInputElement).value) {
    fireEvent.change(screen.getByLabelText(/Loaded truck weight/), { target: { value: '21000' } });
    fireEvent.change(screen.getByLabelText(/Reason for manual entry/), { target: { value: 'QA-R10 manual receipt' } });
  }
  fireEvent.click(screen.getByText('Next'));
  fireEvent.click(screen.getByText('Save and send to QC'));
}

async function submitOddPlate() {
  window.scrollTo = vi.fn();
  render(<RouterProvider router={createMemoryRouter([{ path: '/', element: <NewReceivingPage /> }])} />);
  expect(screen.getByText(PLATE_FORMAT_HINT)).toBeTruthy();
  fireEvent.change(screen.getByLabelText(/Gate Entry No/), { target: { value: 'QA-R10-1' } });
  fireEvent.change(screen.getByLabelText(/Vehicle No/), { target: { value: 'MH2OQA3657X' } });
  await goToConfirm();
  return screen.findByText(FIELD);
}

it('shows the format error with an example and no override to a gate operator', async () => {
  auth.roles = ['gate'];
  await submitOddPlate();
  expect(screen.getByText(/ask the Gate Operator \+ Document Authority/)).toBeTruthy();
  expect(screen.queryByLabelText(/Reason to accept this vehicle number/)).toBeNull();
  expect(calls).toHaveLength(1);
  expect(calls[0]?.plateFormatOverrideReason).toBeUndefined();
});

it('lets a supervisor accept an odd plate with a reason of at least 10 characters', async () => {
  auth.roles = ['gate_doc_authority'];
  await submitOddPlate();
  fireEvent.change(screen.getByLabelText(/Reason to accept this vehicle number/), { target: { value: 'short' } });
  await goToConfirm();
  expect(await screen.findByText(/at least 10 characters\)\./)).toBeTruthy();
  expect(calls).toHaveLength(1);
  fireEvent.change(screen.getByLabelText(/Reason to accept this vehicle number/), { target: { value: 'Army convoy truck, plate as issued' } });
  await goToConfirm();
  expect(await screen.findByText('Saved and sent to QC')).toBeTruthy();
  expect(calls[1]?.plateFormatOverrideReason).toBe('Army convoy truck, plate as issued');
  expect(calls[1]?.vehicleNumber).toBe('MH2OQA3657X');
});

it('maps the server code onto a field error and reads the override flag', () => {
  expect(SERVER_CODE_ALIASES.VEHICLE_NUMBER_FORMAT).toBe('VALIDATION_FAILED');
  const refusal = (canOverride: boolean) => new ApiError('VALIDATION_FAILED', FIELD, 422, { vehicleNumber: FIELD }, undefined, { serverCode: 'VEHICLE_NUMBER_FORMAT', canOverride });
  expect(isPlateFormatRefusal(refusal(false))).toBe(true);
  expect(plateFormatOverridable(refusal(false))).toBe(false);
  expect(plateFormatOverridable(refusal(true))).toBe(true);
  expect(isPlateFormatRefusal(new ApiError('VALIDATION_FAILED', 'x', 422))).toBe(false);
  expect(isPlateFormatRefusal(null)).toBe(false);
});
