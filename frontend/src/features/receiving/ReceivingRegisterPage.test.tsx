// @vitest-environment jsdom
import { afterEach, expect, it, vi } from 'vitest';
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { createMemoryRouter, RouterProvider } from 'react-router-dom';
import { user } from '../../test/fixtures081';

const mocks = vi.hoisted(() => ({ listVisits: vi.fn() }));
const auth = vi.hoisted(() => ({ current: null as ReturnType<typeof user> | null }));
vi.mock('../../api', async (importOriginal) => {
  const actual = await importOriginal<typeof import('../../api')>();
  return { ...actual, api: { ...actual.api, listVisits: mocks.listVisits } };
});
vi.mock('../../auth/AuthContext', () => ({ useAuth: () => ({ user: auth.current }) }));

import { ReceivingRegisterPage } from './ReceivingRegisterPage';

function openRegister(search: string) {
  const router = createMemoryRouter([{ path: '/receiving', element: <ReceivingRegisterPage /> }], {
    initialEntries: [`/receiving${search}`],
  });
  render(<RouterProvider router={router} />);
  return router;
}

afterEach(() => {
  cleanup();
  vi.clearAllMocks();
});

it('clamps an out-of-range page and keeps filters in the URL', async () => {
  auth.current = user(['gate']);
  mocks.listVisits.mockImplementation(async ({ page = 1 }) => ({ data: [], page, pageSize: 50, total: 3 }));
  const router = openRegister('?view=awaiting_qc&days=30&sort=oldest&q=MH20&page=9');

  await waitFor(() => expect(new URLSearchParams(router.state.location.search).has('page')).toBe(false));
  const params = new URLSearchParams(router.state.location.search);
  expect(params.get('view')).toBe('awaiting_qc');
  expect(params.get('days')).toBe('30');
  expect(params.get('sort')).toBe('oldest');
  expect(params.get('q')).toBe('MH20');
  await waitFor(() => expect(mocks.listVisits).toHaveBeenCalledWith(expect.objectContaining({ page: 1 })));
});

it.each(['0', '-2', 'abc', '100001'])('rewrites an invalid page parameter (%s)', async (page) => {
  auth.current = user(['gate']);
  mocks.listVisits.mockImplementation(async ({ page: requestedPage = 1 }) => ({ data: [], page: requestedPage, pageSize: 50, total: 3 }));
  const router = openRegister(`?page=${encodeURIComponent(page)}`);

  await waitFor(() => expect(new URLSearchParams(router.state.location.search).has('page')).toBe(false));
  expect(mocks.listVisits).toHaveBeenCalledWith(expect.objectContaining({ page: 1 }));
});

it('pushes status filters so browser Back restores the previous list', async () => {
  auth.current = user(['gate']);
  mocks.listVisits.mockImplementation(async ({ page = 1 }) => ({ data: [], page, pageSize: 50, total: 3 }));
  const router = openRegister('?view=all&days=7&sort=oldest&q=QA');

  fireEvent.click(await screen.findByRole('tab', { name: /Waiting for QC/ }));
  await waitFor(() => expect(new URLSearchParams(router.state.location.search).get('view')).toBe('awaiting_qc'));
  await router.navigate(-1);
  await waitFor(() => expect(new URLSearchParams(router.state.location.search).get('view')).toBe('all'));
  expect(new URLSearchParams(router.state.location.search).get('days')).toBe('7');
  expect(new URLSearchParams(router.state.location.search).get('sort')).toBe('oldest');
  expect(new URLSearchParams(router.state.location.search).get('q')).toBe('QA');
});

it('replaces count placeholders with a retryable error when tab totals fail', async () => {
  auth.current = user(['gate']);
  mocks.listVisits.mockImplementation(async ({ pageSize }) => {
    if (pageSize === 1) throw new Error('count request failed');
    return { data: [], page: 1, pageSize: 50, total: 0 };
  });
  openRegister('?view=all');

  expect(await screen.findByText('Could not load this.')).toBeTruthy();
  expect(screen.queryByText('…')).toBeNull();
  expect(screen.getByRole('button', { name: 'Try again' })).toBeTruthy();
});

it('uses singular truck wording for a one-row register total', async () => {
  auth.current = user(['gate']);
  mocks.listVisits.mockImplementation(async ({ pageSize }) => ({
    data: [], page: 1, pageSize: pageSize ?? 50, total: 1,
  }));
  openRegister('?view=all');

  expect(await screen.findByText((_, element) => element?.textContent?.trim() === '1 truck')).toBeTruthy();
  expect(screen.queryByText((_, element) => element?.textContent?.trim() === '1 trucks')).toBeNull();
});
