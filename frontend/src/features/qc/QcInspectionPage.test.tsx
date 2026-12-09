// @vitest-environment jsdom
import { afterEach, expect, it, vi } from 'vitest';
import { cleanup, fireEvent, render, screen } from '@testing-library/react';
import { createMemoryRouter, RouterProvider } from 'react-router-dom';
import { visit } from '../../test/fixtures081';
import { QcInspectionPage } from './QcInspectionPage';

vi.mock('../../auth/AuthContext', () => ({
  useAuth: () => ({ user: { id: 'qc-user', username: 'qc-user', displayName: 'QC Operator', active: true, roles: ['qc'] } }),
}));
vi.mock('../../api', () => ({ api: {
  getVisit: vi.fn(),
  getQcInspection: vi.fn(),
  submitQc: vi.fn(),
} }));
afterEach(cleanup);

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
