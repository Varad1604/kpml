// @vitest-environment jsdom
import { afterEach, expect, it, vi } from 'vitest';
import { act, cleanup, render, screen, waitFor } from '@testing-library/react';
import { createMemoryRouter, RouterProvider } from 'react-router-dom';
import { visit } from '../../test/fixtures081';
import { QcQueuePage } from './QcQueuePage';
import type * as ApiModule from '../../api';

const current = vi.hoisted(() => ({ user: { id: 'reviewer', username: 'reviewer', displayName: 'QC Reviewer', active: true, roles: ['qc_reviewer'] } }));
const qcPage = vi.hoisted(() => vi.fn());
vi.mock('../../auth/AuthContext', () => ({ useAuth: () => current }));
vi.mock('../../api', async (importOriginal) => {
  const actual = await importOriginal<typeof ApiModule>();
  return { ...actual, api: { ...actual.api, qcPage } };
});

afterEach(() => { cleanup(); vi.clearAllMocks(); });

it('keeps a truck with an early GRN in the normal QC flow', async () => {
  qcPage.mockResolvedValue({
    data: [{ visit: visit({ id: 'held-truck', vehicleNumber: 'KA562181', qcStatus: 'pending', grnQcException: 'current' }), latestRevision: null, lastReturnReason: null }],
    page: 1, pageSize: 50, total: 1, counts: { pending: 1 },
  });
  render(<RouterProvider router={createMemoryRouter([{ path: '/qc', element: <QcQueuePage /> }], { initialEntries: ['/qc'] })} />);
  expect(await screen.findByText('KA562181')).toBeTruthy();
  expect(screen.getByText('View inspection')).toBeTruthy();
  expect(screen.queryByText('Review QC hold')).toBeNull();
  expect(screen.queryByText('Take sample')).toBeNull();
});

it('replaces an out-of-range URL, preserves filters, and reloads the last page', async () => {
  qcPage.mockImplementation(({ page }: { page: number }) => Promise.resolve({
    data: page === 2 ? [{ visit: visit({ qcStatus: 'submitted', vehicleNumber: 'MH04AB1234' }), latestRevision: 1, lastReturnReason: null }] : [],
    page, pageSize: 50, total: 51, counts: { submitted: 51 },
  }));
  const router = createMemoryRouter(
    [{ path: '/qc', element: <QcQueuePage /> }, { path: '/home', element: <p>Home</p> }],
    { initialEntries: ['/home', '/qc?page=9&tab=submitted&q=MH04'] },
  );
  render(<RouterProvider router={router} />);
  await waitFor(() => expect(router.state.location.search).toBe('?page=2&tab=submitted&q=MH04'));
  expect(await screen.findByText('Page 2 of 2 · 51 total')).toBeTruthy();
  expect(await screen.findByText('MH04AB1234')).toBeTruthy();
  await act(async () => { await router.navigate(-1); });
  expect(router.state.location.pathname).toBe('/home');
});

it('does not tell a reviewer to take a sample', async () => {
  qcPage.mockResolvedValue({
    data: [{ visit: visit({ id: 'review-pending', qcStatus: 'pending', exitStatus: 'on_premises' }), latestRevision: null, lastReturnReason: null }],
    page: 1, pageSize: 50, total: 1, counts: { pending: 1 },
  });
  render(<RouterProvider router={createMemoryRouter(
    [{ path: '/qc', element: <QcQueuePage /> }],
    { initialEntries: ['/qc'] },
  )} />);

  expect(await screen.findByText('View inspection')).toBeTruthy();
  expect(screen.queryByText('Take sample')).toBeNull();
  expect(screen.queryByText(/Take samples/)).toBeNull();
});
