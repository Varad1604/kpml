// @vitest-environment jsdom
import { afterEach, expect, it, vi } from 'vitest';
import { cleanup, render, screen } from '@testing-library/react';
import { createMemoryRouter, RouterProvider } from 'react-router-dom';
import { visit } from '../../test/fixtures081';
import { QcQueuePage } from './QcQueuePage';

const current = vi.hoisted(() => ({ user: { id: 'reviewer', username: 'reviewer', displayName: 'QC Reviewer', active: true, roles: ['qc_reviewer'] } }));
const qcPage = vi.hoisted(() => vi.fn());
vi.mock('../../auth/AuthContext', () => ({ useAuth: () => current }));
vi.mock('../../api', async (importOriginal) => {
  const actual = await importOriginal<typeof import('../../api')>();
  return { ...actual, api: { ...actual.api, qcPage } };
});

afterEach(() => { cleanup(); vi.clearAllMocks(); });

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
