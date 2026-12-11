// @vitest-environment jsdom
import { afterEach, expect, it, vi } from 'vitest';
import { cleanup, render, screen } from '@testing-library/react';
import { createMemoryRouter, RouterProvider } from 'react-router-dom';
import { visit } from '../../test/fixtures081';
import { FollowUpListPage } from './FollowUpListPage';

vi.mock('../../auth/AuthContext', () => ({ useAuth: () => ({ user: {
  id: 'gate-user', username: 'gate', displayName: 'Gate Operator', active: true, roles: ['gate'],
} }) }));
vi.mock('../../api', () => ({ api: { listVisits: vi.fn(), getVisitCounts: vi.fn() } }));
afterEach(cleanup);

it('shows an accepted truck with tare in the default list even while an exit check is pending', async () => {
  const { api } = await import('../../api');
  vi.mocked(api.listVisits).mockResolvedValue({
    data: [visit({ id: 'truck-7004', vehicleNumber: 'KA562181', qcStatus: 'accepted',
      exitStatus: 'on_premises', tareWeight: { value: '10950', unit: 'kg' }, plateOverrideNeedsReview: true })],
    total: 1, page: 1, pageSize: 500,
  });
  vi.mocked(api.getVisitCounts!).mockResolvedValue({ today: 1, onPremises: 1,
    needsTare: 0, readyExit: 0, grnPending: 0, done: 0, days: 7 });
  render(<RouterProvider router={createMemoryRouter(
    [{ path: '/gate/follow-up', element: <FollowUpListPage /> }],
    { initialEntries: ['/gate/follow-up'] },
  )} />);
  expect(await screen.findByText('KA562181')).toBeTruthy();
  expect(screen.getByText('Review vehicle number')).toBeTruthy();
  expect(api.listVisits).toHaveBeenCalledWith(expect.objectContaining({ exitStatus: 'on_premises' }));
});
