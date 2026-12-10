// @vitest-environment jsdom
// Round 10 R10-1: a vehicle number not in Indian format is refused (422) with the server's
// example; only supervisors are offered the reason field that accepts an odd plate.
import { afterEach, expect, it, vi } from 'vitest';
import { cleanup, fireEvent, render, screen } from '@testing-library/react';
import { createMemoryRouter, RouterProvider } from 'react-router-dom';
import { NewReceivingPage } from './NewReceivingPage';
import { SERVER_CODE_ALIASES } from '../../api/http/httpAdapter';
import { PLATE_FORMAT_HINT, isIndianPlate, normalizePlate, isPlateFormatRefusal, plateFormatOverridable } from '../../domain/plate';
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

function openTruck(plate: string) {
  window.scrollTo = vi.fn();
  render(<RouterProvider router={createMemoryRouter([{ path: '/', element: <NewReceivingPage /> }])} />);
  expect(screen.getByText(PLATE_FORMAT_HINT)).toBeTruthy();
  fireEvent.change(screen.getByLabelText(/Gate Entry No/), { target: { value: 'QA-R11-3' } });
  fireEvent.change(screen.getByLabelText(/Vehicle No/), { target: { value: plate } });
}

it.each(['abc12', '', '123', 'MH04'])('blocks %j on the Truck step', (plate) => {
  auth.roles = ['gate'];
  openTruck(plate);
  fireEvent.click(screen.getByText('Next'));
  expect(screen.queryByRole('combobox', { name: /^Material/ })).toBeNull();
  expect(calls).toHaveLength(0);
});

it('normalizes Indian and BH plates', () => {
  expect(normalizePlate('mh-04-hd-8763')).toBe('MH04HD8763');
  expect(isIndianPlate('MH04HD8763')).toBe(true);
  expect(isIndianPlate('22BH1234AA')).toBe(true);
});

it.each(['gate', 'gate_doc_authority'])('requires an explicit override and a reason for %s', async (role) => {
  auth.roles = [role];
  openTruck('ARMY 42');
  fireEvent.click(screen.getByText('Next'));
  expect(calls).toHaveLength(0);
  fireEvent.click(screen.getByText('Plate wrong / non-standard'));
  fireEvent.change(screen.getByLabelText(/Reason for plate override/), { target: { value: 'short' } });
  fireEvent.click(screen.getByText('Next'));
  expect(screen.getByText('Enter a reason of 10 to 300 characters.')).toBeTruthy();
  fireEvent.change(screen.getByLabelText(/Reason for plate override/), { target: { value: 'Army convoy truck, plate as issued' } });
  await goToConfirm();
  expect(await screen.findByText('Saved and sent to QC')).toBeTruthy();
  expect(calls[0]?.plateFormatOverrideReason).toBe('Army convoy truck, plate as issued');
  expect(calls[0]?.vehicleNumber).toBe('ARMY42');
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
