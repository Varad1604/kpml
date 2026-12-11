// @vitest-environment jsdom
import { afterEach, expect, it, vi } from 'vitest';
import { act, cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { createMemoryRouter, RouterProvider } from 'react-router-dom';
import { NewReceivingPage } from './NewReceivingPage';
import { user } from '../../test/fixtures081';

const auth = vi.hoisted(() => ({ current: null as { id: string } | null }));
vi.mock('../../auth/AuthContext', () => ({ useAuth: () => ({ user: auth.current }) }));
const suppliers = Array.from({ length: 610 }, (_, i) => 'QA-R63-Supplier-' + i);
vi.mock('../../api', async () => {
  const errors = await vi.importActual<typeof import('../../api/errors')>('../../api/errors');
  return { ...errors, api: {
    getReferenceData: async () => ({ suppliers, materials: ['QA-R63-Kraft', 'WASTE KRAFT PAPER', 'MAIZE STARCH'] }),
    createVisit: async (values: object) => ({ ...values, id: 'QA-R63-visit', createdAt: new Date().toISOString() }),
  } };
});
afterEach(() => { cleanup(); vi.useRealTimers(); localStorage.clear(); auth.current = null; });

async function openLoadStep() {
  window.scrollTo = vi.fn();
  render(<RouterProvider router={createMemoryRouter([{ path: '/', element: <NewReceivingPage /> }])} />);
  fireEvent.change(screen.getByLabelText(/Gate Entry No/), { target: { value: 'QA-R63-GE' } });
  fireEvent.change(screen.getByLabelText(/Vehicle No/), { target: { value: 'MH04HD8701' } });
  expect(screen.getByRole('link', { name: 'Cancel' })).toBeTruthy();
  fireEvent.click(screen.getByText('Next'));
  return screen.findByRole('combobox', { name: /^Material/ });
}

function localDateTimeInput(date: Date) {
  const pad = (value: number) => String(value).padStart(2, '0');
  return `${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(date.getDate())}T${pad(date.getHours())}:${pad(date.getMinutes())}`;
}

it('starts with an empty material when the master has no default', async () => {
  expect((await openLoadStep() as HTMLInputElement).value).toBe('');
});

it('blocks a manually typed gate entry that already exists and links to the truck', async () => {
  const { api } = await import('../../api');
  const lookup = vi.fn().mockResolvedValue({ data: [{ id: 'existing-6992' }] });
  Object.assign(api, { listVisits: lookup });
  try {
    render(<RouterProvider router={createMemoryRouter([{ path: '/', element: <NewReceivingPage /> }])} />);
    fireEvent.change(screen.getByLabelText(/Gate Entry No/), { target: { value: 'DHOGate 2026 6992' } });
    fireEvent.change(screen.getByLabelText(/Vehicle No/), { target: { value: 'MH04HD8763' } });
    fireEvent.click(screen.getByText('Next'));
    expect((await screen.findByRole('link', { name: 'Open the existing entry' })).getAttribute('href')).toBe('/receiving/existing-6992');
    expect(lookup).toHaveBeenCalledWith({ gateEntryNo: 'DHOGate 2026 6992', pageSize: 1 });
    expect(screen.queryByRole('combobox', { name: /^Material/ })).toBeNull();
  } finally {
    delete (api as Partial<typeof api>).listVisits;
  }
});

it('offers a DataMan retry and manual entry when the gate list is unavailable', async () => {
  const { api } = await import('../../api');
  let attempts = 0;
  Object.assign(api, {
    listDataManGateEntries: async () => {
      attempts += 1;
      throw new Error('DataMan unavailable');
    },
  });
  try {
    window.scrollTo = vi.fn();
    render(<RouterProvider router={createMemoryRouter([{ path: '/', element: <NewReceivingPage /> }])} />);
    expect(await screen.findByText('Could not load DataMan gate entries. Retry, or enter the gate details manually below.')).toBeTruthy();
    expect(screen.getByLabelText(/Gate Entry No/)).toBeTruthy();
    fireEvent.click(screen.getByRole('button', { name: 'Retry DataMan' }));
    await waitFor(() => {
      expect(attempts).toBe(2);
      expect(screen.getByRole('button', { name: 'Retry DataMan' })).toBeTruthy();
    });
  } finally {
    delete api.listDataManGateEntries;
  }
});

it('keeps Step 1 edits when returning from the Load step', async () => {
  window.scrollTo = vi.fn();
  render(<RouterProvider router={createMemoryRouter([{ path: '/', element: <NewReceivingPage /> }])} />);
  const gate = screen.getByLabelText(/Gate Entry No/);
  fireEvent.change(gate, { target: { value: 'QA-R64-back-gate' } });
  fireEvent.change(screen.getByLabelText(/Vehicle No/), { target: { value: 'MH04HD8702' } });
  fireEvent.click(screen.getByText('Next'));
  await screen.findByRole('combobox', { name: /^Material/ });
  fireEvent.click(screen.getByRole('button', { name: /^Back$/ }));

  expect((screen.getByLabelText(/Gate Entry No/) as HTMLInputElement).value).toBe('QA-R64-back-gate');
  expect((screen.getByLabelText(/Vehicle No/) as HTMLInputElement).value).toBe('MH04HD8702');
});

it('offers a user-scoped receiving draft after the page is reopened', async () => {
  auth.current = user(['gate']);
  window.scrollTo = vi.fn();
  const router = () => createMemoryRouter([{ path: '/', element: <NewReceivingPage /> }]);
  const first = router();
  render(<RouterProvider router={first} />);
  fireEvent.change(screen.getByLabelText(/Gate Entry No/), { target: { value: 'QA-R64-draft-gate' } });
  fireEvent.change(screen.getByLabelText(/Vehicle No/), { target: { value: 'MH04HD8703' } });
  fireEvent.click(screen.getByText('Next'));
  const supplier = await screen.findByRole('combobox', { name: /^Supplier/ });
  fireEvent.change(supplier, { target: { value: 'QA-R63-Supplier-0' } });
  fireEvent.focus(supplier);
  fireEvent.click(await screen.findByRole('option', { name: 'QA-R63-Supplier-0' }));
  const material = screen.getByRole('combobox', { name: /^Material/ });
  fireEvent.focus(material);
  fireEvent.click(screen.getByRole('option', { name: 'QA-R63-Kraft' }));
  await waitFor(() => expect(localStorage.length).toBeGreaterThan(0));
  cleanup();

  render(<RouterProvider router={router()} />);
  fireEvent.click(await screen.findByRole('button', { name: 'Restore draft' }));
  expect((await screen.findByRole('combobox', { name: /^Supplier/ }) as HTMLInputElement).value).toBe('QA-R63-Supplier-0');
  expect((screen.getByRole('combobox', { name: /^Material/ }) as HTMLInputElement).value).toBe('QA-R63-Kraft');
  fireEvent.click(screen.getByText('Next'));
  fireEvent.change(screen.getByLabelText(/Loaded truck weight/), { target: { value: '12000' } });
  fireEvent.change(screen.getByLabelText(/Reason for manual entry/), { target: { value: 'QA receiving reason.' } });
  fireEvent.click(screen.getByText('Next'));
  fireEvent.click(screen.getByText('Save and send to QC'));
  expect(await screen.findByText('Saved and sent to QC')).toBeTruthy();
  expect(localStorage.length).toBe(0);
});

it('allows arrival times within 10 minutes of the current time', async () => {
  window.scrollTo = vi.fn();
  render(<RouterProvider router={createMemoryRouter([{ path: '/', element: <NewReceivingPage /> }])} />);
  fireEvent.change(screen.getByLabelText(/Gate Entry No/), { target: { value: 'QA-R64-arrival-skew-ok' } });
  fireEvent.change(screen.getByLabelText(/Vehicle No/), { target: { value: 'MH04HD8704' } });
  fireEvent.change(screen.getByLabelText(/Arrival time/), {
    target: { value: localDateTimeInput(new Date(Date.now() + 9 * 60_000)) },
  });
  fireEvent.click(screen.getByText('Next'));

  expect(await screen.findByLabelText(/^Material/)).toBeTruthy();
});

it('rejects arrival times more than 10 minutes in the future', async () => {
  window.scrollTo = vi.fn();
  render(<RouterProvider router={createMemoryRouter([{ path: '/', element: <NewReceivingPage /> }])} />);
  fireEvent.change(screen.getByLabelText(/Gate Entry No/), { target: { value: 'QA-R64-arrival-skew-over' } });
  fireEvent.change(screen.getByLabelText(/Vehicle No/), { target: { value: 'MH04HD8704' } });
  fireEvent.change(screen.getByLabelText(/Arrival time/), {
    target: { value: localDateTimeInput(new Date(Date.now() + 11 * 60_000)) },
  });
  fireEvent.click(screen.getByText('Next'));

  expect(screen.getByText('Arrival time cannot be more than 10 minutes in the future.')).toBeTruthy();
});

it('selects from a large approved master and completes every wizard step', async () => {
  const material = await openLoadStep();
  expect(screen.getByRole('link', { name: 'Cancel' })).toBeTruthy();
  const supplier = screen.getByRole('combobox', { name: /^Supplier/ });
  fireEvent.focus(supplier);
  expect(await screen.findByRole('option', { name: suppliers[0] })).toBeTruthy();
  fireEvent.change(supplier, { target: { value: '609' } });
  fireEvent.click(screen.getByRole('option', { name: suppliers[609] }));
  fireEvent.focus(material);
  fireEvent.click(screen.getByRole('option', { name: 'QA-R63-Kraft' }));
  fireEvent.click(screen.getByText('Next'));
  expect(screen.getByRole('link', { name: 'Cancel' })).toBeTruthy();
  fireEvent.change(screen.getByLabelText(/Loaded truck weight/), { target: { value: '123' } });
  fireEvent.change(screen.getByLabelText(/Reason for manual entry/), { target: { value: 'QA-R63-manual receipt' } });
  fireEvent.click(screen.getByText('Next'));
  expect(screen.getByRole('link', { name: 'Cancel' })).toBeTruthy();
  fireEvent.click(screen.getByText('Save and send to QC'));
  expect(await screen.findByText('Saved and sent to QC')).toBeTruthy();
});

it('informs the gate and still saves a confirmed DataMan truck with an unapproved load', async () => {
  const { api } = await import('../../api');
  const entry = { docId: 'QA-R64-confirmed', vehicle: 'MH04HD8704', supplier: suppliers[0], material: 'OCC', gateConfirmed: false };
  Object.assign(api, {
    listDataManGateEntries: async () => [entry],
    getGatePrefill: async () => ({ entry, material: 'QA-R64-unreviewed', weighment: { gross: '12000' } }),
  });
  try {
    window.scrollTo = vi.fn();
    render(<RouterProvider router={createMemoryRouter([{ path: '/', element: <NewReceivingPage /> }])} />);
    fireEvent.click(await screen.findByRole('button', { name: /QA-R64-confirmed/ }));
    await screen.findByDisplayValue(entry.vehicle);
    fireEvent.click(screen.getByText('Next'));
    expect(await screen.findByLabelText(/^Material/)).toBeTruthy();
    expect(screen.queryByText(/Not on the approved list yet/)).toBeNull();
    fireEvent.click(screen.getByText('Next'));
    fireEvent.click(screen.getByText('Next'));
    fireEvent.click(screen.getByText('Save and send to QC'));
    expect(await screen.findByText('Saved and sent to QC')).toBeTruthy();
  } finally {
    delete api.listDataManGateEntries;
    delete api.getGatePrefill;
  }
});

it('allows a reasoned approved-supplier correction without writing back to DataMan', async () => {
  const { api } = await import('../../api');
  const entry = { docId: 'QA-R64-supplier-override', vehicle: 'MH20AB1234', partyCode: 'P1', supplier: 'QA-R64-unapproved', material: 'OCC', gateConfirmed: false };
  const createVisit = vi.fn(async (values: object) => ({ ...values, id: 'QA-R64-override-visit', createdAt: new Date().toISOString() }));
  Object.assign(api, {
    createVisit,
    listDataManGateEntries: async () => [entry],
    getGatePrefill: async () => ({ entry, material: 'QA-R64-Kraft', weighment: { gross: '12000' } }),
  });
  try {
    window.scrollTo = vi.fn();
    render(<RouterProvider router={createMemoryRouter([{ path: '/', element: <NewReceivingPage /> }])} />);
    fireEvent.click(await screen.findByRole('button', { name: /QA-R64-supplier-override/ }));
    await screen.findByDisplayValue(entry.vehicle);
    fireEvent.click(screen.getByText('Next'));
    fireEvent.click(await screen.findByRole('button', { name: /Correct supplier/ }));

    const supplier = screen.getByLabelText(/^Supplier/);
    expect((supplier as HTMLInputElement).readOnly).toBe(false);
    fireEvent.change(supplier, { target: { value: suppliers[0] } });
    fireEvent.click(screen.getByRole('button', { name: 'Driver documents differ from DataMan.' }));
    fireEvent.click(screen.getByText('Next'));
    fireEvent.click(screen.getByText('Next'));
    fireEvent.click(screen.getByText('Save and send to QC'));

    await screen.findByText('Saved and sent to QC');
    expect(createVisit).toHaveBeenCalledWith(
      expect.objectContaining({ supplierDisplayName: suppliers[0], supplierOverrideReason: 'Driver documents differ from DataMan.' }),
      expect.anything(),
    );
  } finally {
    delete api.listDataManGateEntries;
    delete api.getGatePrefill;
  }
});

it('sends a truck to QC when DataMan recorded its GRN earlier', async () => {
  const { api } = await import('../../api');
  const previousCreate = api.createVisit;
  const entry = { docId: 'QA-QC-hold', vehicle: 'KA562181', supplier: suppliers[0], material: 'OCC', gateConfirmed: false };
  Object.assign(api, {
    listDataManGateEntries: async () => [entry],
    getGatePrefill: async () => ({ entry: { ...entry, arrivedAt: new Date().toISOString() }, material: 'WASTE KRAFT PAPER', weighment: { gross: '24000' } }),
    createVisit: async (values: object) => ({ ...values, id: 'held-visit', createdAt: new Date().toISOString(), grnQcException: 'current' }),
  });
  try {
    window.scrollTo = vi.fn();
    render(<RouterProvider router={createMemoryRouter([{ path: '/', element: <NewReceivingPage /> }])} />);
    fireEvent.click(await screen.findByRole('button', { name: /QA-QC-hold/ }));
    await waitFor(() => expect((screen.getByLabelText(/Vehicle No/) as HTMLInputElement).value).toBe(entry.vehicle));
    fireEvent.click(screen.getByText('Next'));
    fireEvent.click(screen.getByText('Next'));
    fireEvent.click(screen.getByText('Next'));
    fireEvent.click(screen.getByText('Save and send to QC'));
    expect(await screen.findByText('Saved and sent to QC')).toBeTruthy();
    expect(screen.queryByText('Saved — GRN review needed before QC')).toBeNull();
  } finally {
    api.createVisit = previousCreate;
    delete api.listDataManGateEntries;
    delete api.getGatePrefill;
  }
});

it('shows an invalid DataMan weight error instead of the waiting-for-weight message', async () => {
  const { api } = await import('../../api');
  const entry = { docId: 'QA-R64-invalid-weight', vehicle: 'MH20AB1234', partyCode: 'P1', supplier: suppliers[0], material: 'OCC', gateConfirmed: false };
  Object.assign(api, {
    listDataManGateEntries: async () => [entry],
    getGatePrefill: async () => ({ entry, material: 'QA-R64-Kraft', weighment: { gross: '0' } }),
  });
  try {
    window.scrollTo = vi.fn();
    render(<RouterProvider router={createMemoryRouter([{ path: '/', element: <NewReceivingPage /> }])} />);
    fireEvent.click(await screen.findByRole('button', { name: /QA-R64-invalid-weight/ }));
    await screen.findByDisplayValue(entry.vehicle);
    fireEvent.click(screen.getByText('Next'));
    fireEvent.click(screen.getByText('Next'));
    expect((screen.getByLabelText(/Loaded truck weight/) as HTMLInputElement).value).toBe('0');
    fireEvent.click(screen.getByText('Next'));

    expect(await screen.findByText('Loaded truck weight must be greater than zero.')).toBeTruthy();
    expect(screen.queryByText(/DataMan has no loaded weight yet/)).toBeNull();
  } finally {
    delete api.listDataManGateEntries;
    delete api.getGatePrefill;
  }
});

it('shows already synced trucks in the normal New Truck flow', async () => {
  const { api } = await import('../../api');
  Object.assign(api, {
    listDataManGateEntries: async () => [
      { docId: 'QA-R64-open', gateNo: 'QA-R64-open', vehicle: 'MH20AB1234', partyCode: 'P1', arrivedAt: null, exited: false, visitId: null, material: 'OCC', gateConfirmed: false },
      { docId: 'QA-R64-existing', gateNo: 'QA-R64-existing', vehicle: 'MH20AB1235', partyCode: 'P1', arrivedAt: '2026-12-11T04:00:00Z', exited: false, visitId: 'existing-visit', material: ' waste  kraft paper ', gateConfirmed: false },
      { docId: 'QA-R64-confirmed', gateNo: 'QA-R64-confirmed', vehicle: 'MH20AB1236', partyCode: 'P1', arrivedAt: '2026-12-11T04:00:00Z', exited: false, visitId: 'confirmed-visit', material: 'OCCC', gateConfirmed: true },
      { docId: 'QA-older-import', vehicle: 'mh20 ab 1235', arrivedAt: '2026-12-06T04:00:00Z', exited: false, visitId: 'older-visit', material: 'OCC', gateConfirmed: false },
      { docId: 'QA-before-confirmed', vehicle: 'MH20AB1236', arrivedAt: '2026-12-06T04:00:00Z', exited: false, visitId: 'older-confirmed-vehicle', material: 'OCC', gateConfirmed: false },
      { docId: 'QA-completed-source', vehicle: 'MH20AB1237', arrivedAt: '2026-12-11T04:00:00Z', exited: true, visitId: 'completed-source-visit', material: 'OCC', gateConfirmed: false },
      { docId: 'QA-store', gateNo: 'QA-store', vehicle: 'MH16DP3770', material: '60 W MULTY LED FLOOD LIGHT', exited: false, gateConfirmed: false },
      { docId: 'QA-starch', gateNo: 'QA-starch', vehicle: 'MH20AB1234', material: 'MAIZE STARCH', exited: false, gateConfirmed: false },
    ],
    getGatePrefill: vi.fn(async () => ({
      entry: { docId: 'QA-R64-existing', vehicle: 'MH20AB1235', supplier: suppliers[0], arrivedAt: new Date().toISOString() },
      material: 'OCC', weighment: { gross: '24000' },
    })),
  });
  try {
    render(<RouterProvider router={createMemoryRouter([
      { path: '/', element: <NewReceivingPage /> },
      { path: '/receiving/existing-visit', element: <h1>Existing truck details</h1> },
    ])} />);
    expect(await screen.findByRole('button', { name: /QA-R64-open/ })).toBeTruthy();
    expect(screen.getByRole('button', { name: /QA-R64-existing/ })).toBeTruthy();
    expect(screen.queryByText('QA-R64-confirmed')).toBeNull();
    expect(screen.queryByText('QA-store')).toBeNull();
    expect(screen.queryByText('QA-starch')).toBeNull();
    expect(screen.queryByText('QA-older-import')).toBeNull();
    expect(screen.queryByText('QA-before-confirmed')).toBeNull();
    expect(screen.getByRole('button', { name: /QA-completed-source/ })).toBeTruthy();
    fireEvent.click(screen.getByText('QA-R64-existing'));
    await waitFor(() => expect((screen.getByLabelText(/Vehicle No/) as HTMLInputElement).value).toBe('MH20AB1235'));
    expect(screen.queryByRole('heading', { name: 'Existing truck details' })).toBeNull();
    expect(api.getGatePrefill).toHaveBeenCalledWith('QA-R64-existing');
  } finally {
    delete api.listDataManGateEntries;
    delete api.getGatePrefill;
  }
});

it('times out a stuck DataMan prefill and offers manual entry without an unload prompt', async () => {
  const { api } = await import('../../api');
  const entry = { docId: 'QA-R64-timeout', gateNo: 'QA-R64-timeout', vehicle: '', partyCode: 'P1', arrivedAt: null, exited: false, visitId: null, material: 'OCC', gateConfirmed: false };
  Object.assign(api, {
    listDataManGateEntries: async () => [entry],
    getGatePrefill: () => new Promise(() => {}),
  });
  vi.useFakeTimers();
  render(<RouterProvider router={createMemoryRouter([{ path: '/', element: <NewReceivingPage /> }])} />);
  await act(async () => { await Promise.resolve(); });
  fireEvent.click(screen.getByRole('button', { name: /QA-R64-timeout/ }));

  const beforeUnload = new Event('beforeunload', { cancelable: true });
  window.dispatchEvent(beforeUnload);
  expect(beforeUnload.defaultPrevented).toBe(false);
  await act(async () => { await vi.advanceTimersByTimeAsync(12_000); });

  expect(screen.getByText(/DataMan did not respond within 12 seconds/)).toBeTruthy();
  fireEvent.click(screen.getByRole('button', { name: 'Continue with manual entry' }));
  const gateEntry = screen.getByLabelText(/Gate Entry No/);
  expect((gateEntry as HTMLInputElement).value).toBe(entry.docId);
  fireEvent.change(gateEntry, { target: { value: 'QA-R64-manual' } });
  expect((gateEntry as HTMLInputElement).value).toBe('QA-R64-manual');
});

it('retries a timed-out DataMan prefill', async () => {
  const { api } = await import('../../api');
  const entry = { docId: 'QA-R64-retry', gateNo: 'QA-R64-retry', vehicle: '', partyCode: 'P1', arrivedAt: null, exited: false, visitId: null, material: 'OCC', gateConfirmed: false };
  let attempts = 0;
  Object.assign(api, {
    listDataManGateEntries: async () => [entry],
    getGatePrefill: () => {
      attempts += 1;
      if (attempts === 1) return new Promise(() => {});
      return Promise.resolve({
        entry: { ...entry, vehicle: 'MH20AB1234', supplier: 'QA supplier', remark: null, exitedAt: null },
        material: 'WASTE KRAFT', purchaseOrder: null, weighment: null, weighmentCount: 0,
        challan: null, challanCount: 0, grn: null, grnDate: null, grnImpurity: null,
        grnImpurityUnit: null, labRecords: [],
      });
    },
  });
  vi.useFakeTimers();
  render(<RouterProvider router={createMemoryRouter([{ path: '/', element: <NewReceivingPage /> }])} />);
  await act(async () => { await Promise.resolve(); });
  fireEvent.click(screen.getByRole('button', { name: /QA-R64-retry/ }));
  await act(async () => { await vi.advanceTimersByTimeAsync(12_000); });
  fireEvent.click(screen.getByRole('button', { name: 'Retry' }));
  await act(async () => { await Promise.resolve(); });

  expect(attempts).toBe(2);
  expect(screen.getByDisplayValue('MH20AB1234')).toBeTruthy();
});
