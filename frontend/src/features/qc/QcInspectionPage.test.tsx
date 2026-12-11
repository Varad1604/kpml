// @vitest-environment jsdom
import { afterEach, expect, it, vi } from 'vitest';
import { cleanup, fireEvent, render, screen } from '@testing-library/react';
import { createMemoryRouter, RouterProvider } from 'react-router-dom';
import { visit } from '../../test/fixtures081';
import { ApiError } from '../../api/errors';
import { QcInspectionPage } from './QcInspectionPage';

const user = vi.hoisted(() => ({ id: 'qc-user', username: 'qc-user', displayName: 'QC Operator', active: true, roles: ['qc'] }));
vi.mock('../../auth/AuthContext', () => ({
  useAuth: () => ({ user }),
}));
vi.mock('../../api', async () => ({
  ...await vi.importActual<typeof import('../../api')>('../../api'),
  api: {
    getVisit: vi.fn(),
    getQcInspection: vi.fn(),
    submitQc: vi.fn(),
  },
}));
afterEach(() => { cleanup(); user.roles = ['qc']; localStorage.clear(); vi.clearAllMocks(); });

it('uses local truck details and lets QC type while DataMan is unavailable', async () => {
  const { api } = await import('../../api');
  vi.mocked(api.getVisit).mockImplementation(async (_id, options) => {
    if (!options?.local) throw new Error('Live DataMan timed out');
    return visit({ id: 'qc-local', qcStatus: 'pending', dataMan: { status: 'unavailable', data: null } });
  });
  vi.mocked(api.getQcInspection).mockResolvedValue(null);
  render(<RouterProvider router={createMemoryRouter(
    [{ path: '/qc/inspect/:visitId', element: <QcInspectionPage /> }],
    { initialEntries: ['/qc/inspect/qc-local'] },
  )} />);
  const moisture = await screen.findByRole('textbox', { name: /Moisture/ }) as HTMLInputElement;
  const impurity = screen.getByRole('textbox', { name: /Impurity/ }) as HTMLInputElement;
  expect(moisture.readOnly).toBe(false);
  expect(impurity.readOnly).toBe(false);
  fireEvent.change(moisture, { target: { value: '8.25' } });
  fireEvent.change(impurity, { target: { value: '1.50' } });
  expect(moisture.value).toBe('8.25');
  expect(impurity.value).toBe('1.50');
  expect(api.getVisit).toHaveBeenCalledTimes(1);
  expect(api.getVisit).toHaveBeenCalledWith('qc-local', { local: true });
  expect(screen.queryByText('DataMan did not answer in time')).toBeNull();
  expect(screen.queryByText('Nothing to type.')).toBeNull();
  expect(screen.queryByRole('button', { name: 'Read DataMan again' })).toBeNull();
});

it('allows QC readings when DataMan recorded its GRN earlier', async () => {
  const { api } = await import('../../api');
  vi.mocked(api.getVisit).mockResolvedValue(visit({ id: 'qc-held', qcStatus: 'pending', grnQcException: 'current' }));
  vi.mocked(api.getQcInspection).mockResolvedValue(null);
  render(<RouterProvider router={createMemoryRouter(
    [{ path: '/qc/inspect/:visitId', element: <QcInspectionPage /> }],
    { initialEntries: ['/qc/inspect/qc-held'] },
  )} />);
  expect(await screen.findByRole('textbox', { name: /Moisture/ })).toBeTruthy();
  expect(screen.queryByText('Open GRN review')).toBeNull();
});

it('does not claim a QC decision was recorded while the visit is still pending', async () => {
  const { api } = await import('../../api');
  user.roles = ['qc_reviewer'];
  vi.mocked(api.getVisit).mockResolvedValue(visit({ id: 'qc-pending', qcStatus: 'pending', exitStatus: 'on_premises' }));
  vi.mocked(api.getQcInspection).mockResolvedValue(null);
  render(<RouterProvider router={createMemoryRouter(
    [{ path: '/qc/inspect/:visitId', element: <QcInspectionPage /> }],
    { initialEntries: ['/qc/inspect/qc-pending'] },
  )} />);

  expect(await screen.findByText('QC readings not submitted')).toBeTruthy();
  expect(screen.queryByText('QC decision recorded')).toBeNull();
  user.roles = ['qc'];
});

it('shows a not-found state for an unknown inspection id', async () => {
  const { api } = await import('../../api');
  vi.mocked(api.getVisit).mockRejectedValue(new ApiError('NOT_FOUND', 'Missing visit.', 404));
  vi.mocked(api.getQcInspection).mockResolvedValue(null);
  render(<RouterProvider router={createMemoryRouter(
    [{ path: '/qc/inspect/:visitId', element: <QcInspectionPage /> }],
    { initialEntries: ['/qc/inspect/missing-visit'] },
  )} />);

  expect(await screen.findByText('QC inspection not found')).toBeTruthy();
});

it('blocks QC readings whose moisture and impurity sum exceeds 100%', async () => {
  const { api } = await import('../../api');
  vi.mocked(api.getVisit).mockResolvedValue(visit({ id: 'qc-combined', qcStatus: 'pending', exitStatus: 'on_premises' }));
  vi.mocked(api.getQcInspection).mockResolvedValue(null);
  render(<RouterProvider router={createMemoryRouter(
    [{ path: '/qc/inspect/:visitId', element: <QcInspectionPage /> }],
    { initialEntries: ['/qc/inspect/qc-combined'] },
  )} />);

  fireEvent.change(await screen.findByRole('textbox', { name: /Moisture/ }), { target: { value: '60.01' } });
  fireEvent.change(screen.getByRole('textbox', { name: /Impurity/ }), { target: { value: '40.00' } });
  fireEvent.click(screen.getByText('Next'));

  expect(screen.getByText('Moisture plus impurity must not exceed 100%.')).toBeTruthy();
  expect(screen.getByText('Sample readings')).toBeTruthy();
});

it('offers the user and visit scoped QC draft after reopening the inspection', async () => {
  const { api } = await import('../../api');
  vi.mocked(api.getVisit).mockResolvedValue(visit({ id: 'qc-draft', qcStatus: 'pending', exitStatus: 'on_premises' }));
  vi.mocked(api.getQcInspection).mockResolvedValue(null);
  const open = () => createMemoryRouter(
    [{ path: '/qc/inspect/:visitId', element: <QcInspectionPage /> }],
    { initialEntries: ['/qc/inspect/qc-draft'] },
  );
  render(<RouterProvider router={open()} />);
  fireEvent.change(await screen.findByRole('textbox', { name: /Moisture/ }), { target: { value: '12.34' } });
  fireEvent.change(screen.getByRole('textbox', { name: /Impurity/ }), { target: { value: '20.00' } });
  fireEvent.click(screen.getByText('Next'));
  fireEvent.change(screen.getByRole('textbox', { name: /^Remarks/ }), { target: { value: 'QA sample note.' } });
  await vi.waitFor(() => expect(localStorage.length).toBeGreaterThan(0));
  cleanup();

  render(<RouterProvider router={open()} />);
  fireEvent.click(await screen.findByRole('button', { name: 'Restore draft' }));
  expect(screen.getByText('Anything to note?')).toBeTruthy();
  expect((screen.getByRole('textbox', { name: /^Remarks/ }) as HTMLTextAreaElement).value).toBe('QA sample note.');
  fireEvent.click(screen.getByRole('button', { name: /^Back$/ }));
  expect((screen.getByRole('textbox', { name: /Moisture/ }) as HTMLInputElement).value).toBe('12.34');
  expect((screen.getByRole('textbox', { name: /Impurity/ }) as HTMLInputElement).value).toBe('20.00');
});
