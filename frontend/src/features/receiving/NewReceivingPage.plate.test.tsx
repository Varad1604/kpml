// @vitest-environment jsdom
// Round 9 S7-1: "vehicle already inside" (409) is shown, and only supervisors are offered the override.
import { afterEach, expect, it, vi } from 'vitest';
import { cleanup, fireEvent, render, screen } from '@testing-library/react';
import { createMemoryRouter, RouterProvider } from 'react-router-dom';
import { NewReceivingPage } from './NewReceivingPage';
import { canOverrideOpenPlate, PLATE_OVERRIDE_ROLES } from '../../auth/permissions';
import type { User } from '../../domain/types';

const auth = vi.hoisted(() => ({ roles: ['gate'] as string[] }));
const calls = vi.hoisted(() => [] as Record<string, unknown>[]);
vi.mock('../../auth/AuthContext', () => ({ useAuth: () => ({ user: { id: 'u', username: 'u', displayName: 'U', active: true, roles: auth.roles } }) }));
vi.mock('../../api', async () => {
  const errors = await vi.importActual<typeof import('../../api/errors')>('../../api/errors');
  const inside = {
    code: 'VEHICLE_ALREADY_INSIDE', status: 409, fields: {},
    message: 'Vehicle MH20QA9101 is already inside the plant (Gate Entry No. QA-R9-1).',
    meta: { existingId: 'QA-R9-first', canOverride: auth.roles.includes('gate_doc_authority') },
  };
  return {
    ...errors,
    toApiError: (e: unknown) => e,
    api: {
      getReferenceData: async () => ({ suppliers: ['QA-R9 supplier'], materials: ['WASTE KRAFT'] }),
      createVisit: async (values: Record<string, unknown>) => {
        calls.push(values);
        if (!values.duplicateOverrideReason) throw { ...inside, meta: { ...inside.meta, canOverride: auth.roles.includes('gate_doc_authority') } };
        return { ...values, id: 'QA-R9-second', createdAt: new Date().toISOString() };
      },
    },
  };
});
afterEach(() => { cleanup(); calls.length = 0; });

async function submitDuplicate() {
  window.scrollTo = vi.fn();
  render(<RouterProvider router={createMemoryRouter([{ path: '/', element: <NewReceivingPage /> }])} />);
  fireEvent.change(screen.getByLabelText(/Gate Entry No/), { target: { value: 'QA-R9-2' } });
  fireEvent.change(screen.getByLabelText(/Vehicle No/), { target: { value: 'MH2O QA 9101' } });
  fireEvent.click(screen.getByText('Next'));
  const material = await screen.findByRole('combobox', { name: /^Material/ });
  const supplier = screen.getByRole('combobox', { name: /^Supplier/ });
  fireEvent.focus(supplier);
  fireEvent.click(await screen.findByRole('option', { name: 'QA-R9 supplier' }));
  fireEvent.focus(material);
  fireEvent.click(screen.getByRole('option', { name: 'WASTE KRAFT' }));
  fireEvent.click(screen.getByText('Next'));
  fireEvent.change(screen.getByLabelText(/Loaded truck weight/), { target: { value: '21000' } });
  fireEvent.change(screen.getByLabelText(/Reason for manual entry/), { target: { value: 'QA-R9 manual receipt' } });
  fireEvent.click(screen.getByText('Next'));
  fireEvent.click(screen.getByText('Save and send to QC'));
  return screen.findByText('Vehicle already inside');
}

it('shows the 409 message to a gate operator without an override', async () => {
  auth.roles = ['gate'];
  await submitDuplicate();
  expect(screen.getByText(/is already inside the plant/)).toBeTruthy();
  expect(screen.getByRole('link', { name: /Open the entry already inside/ }).getAttribute('href')).toBe('/receiving/QA-R9-first');
  expect(screen.queryByLabelText(/Reason to allow a second entry/)).toBeNull();
});

it('lets a supervisor save a second entry with a reason', async () => {
  auth.roles = ['gate_doc_authority'];
  await submitDuplicate();
  const reason = screen.getByLabelText(/Reason to allow a second entry/);
  fireEvent.change(reason, { target: { value: 'short' } });
  fireEvent.click(screen.getByText('Save and send to QC'));
  expect(calls).toHaveLength(1);
  fireEvent.change(screen.getByLabelText(/Reason to allow a second entry/), { target: { value: 'Second trip, exit not keyed yet' } });
  fireEvent.click(screen.getByText('Save and send to QC'));
  expect(await screen.findByText('Saved and sent to QC')).toBeTruthy();
  expect(calls[1]?.duplicateOverrideReason).toBe('Second trip, exit not keyed yet');
  expect(calls[1]?.vehicleNumber).toBe('MH2O QA 9101');
});

it('limits the override to supervisor roles', () => {
  const user = (roles: string[]) => ({ id: 'u', username: 'u', displayName: 'U', active: true, roles }) as unknown as User;
  expect(PLATE_OVERRIDE_ROLES).toEqual(['gate_doc_authority', 'admin']);
  expect(canOverrideOpenPlate(user(['gate_doc_authority']))).toBe(true);
  for (const role of ['gate', 'gate_doc', 'qc', 'ho']) expect(canOverrideOpenPlate(user([role]))).toBe(false);
  expect(canOverrideOpenPlate(null)).toBe(false);
});
