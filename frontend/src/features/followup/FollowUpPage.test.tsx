// @vitest-environment jsdom
import { afterEach, expect, it, vi } from 'vitest';
import { cleanup, fireEvent, render, screen } from '@testing-library/react';
import { createMemoryRouter, RouterProvider } from 'react-router-dom';
import { visit } from '../../test/fixtures081';
import { FollowUpPage } from './FollowUpPage';

vi.mock('../../auth/AuthContext', () => ({
  useAuth: () => ({ user: { id: 'gate-user', username: 'gate-user', displayName: 'Gate Operator', active: true, roles: ['gate'] } }),
}));
vi.mock('../../api', () => ({ api: {
  getVisit: vi.fn(),
  getQcInspection: vi.fn(),
  getTimeline: vi.fn(),
  recordTare: vi.fn(),
} }));
afterEach(cleanup);

it('lets a Gate Operator open tare without QC review access and rejects overweight entries', async () => {
  const { api } = await import('../../api');
  vi.mocked(api.getVisit).mockResolvedValue(visit({
    id: 'tare-limit', grossWeight: { value: '100000', unit: 'kg' }, tareWeight: null,
    qcStatus: 'pending', exitStatus: 'on_premises',
  }));
  vi.mocked(api.getQcInspection).mockRejectedValue({ status: 403, code: 'FORBIDDEN' });
  vi.mocked(api.getTimeline).mockResolvedValue([]);
  render(<RouterProvider router={createMemoryRouter(
    [{ path: '/gate/follow-up/:id', element: <FollowUpPage /> }],
    { initialEntries: ['/gate/follow-up/tare-limit?do=tare'] },
  )} />);

  fireEvent.change(await screen.findByRole('textbox', { name: /Empty truck weight/ }), { target: { value: '100001' } });
  expect(api.getQcInspection).not.toHaveBeenCalled();
  fireEvent.click(screen.getByText('Next'));

  expect(screen.getByText(/cannot be more than 100000/i)).toBeTruthy();
});
