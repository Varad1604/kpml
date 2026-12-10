// @vitest-environment jsdom
import { afterEach, expect, it, vi } from 'vitest';
import { act, cleanup, fireEvent, render, screen } from '@testing-library/react';
import { createMemoryRouter, RouterProvider } from 'react-router-dom';
import { VisitDetailPage } from './VisitDetailPage';
import { visit } from '../../test/fixtures081';
import type * as ApiModule from '../../api';

const auth = vi.hoisted(() => ({ user: { id: 'gate-user', username: 'gate-user', displayName: 'Gate Operator', active: true, roles: ['gate'] } }));
const apiMocks = vi.hoisted(() => ({
  getVisit: vi.fn(),
  getQcInspection: vi.fn(),
  getTimeline: vi.fn(),
}));
vi.mock('../../auth/AuthContext', () => ({ useAuth: () => auth }));
vi.mock('../../api', async (importOriginal) => {
  const actual = await importOriginal<typeof ApiModule>();
  return { ...actual, api: { ...actual.api, ...apiMocks } };
});

afterEach(() => { cleanup(); vi.useRealTimers(); vi.clearAllMocks(); });

it('renders the local truck within 2.5 seconds while DataMan is hanging', async () => {
  vi.useFakeTimers();
  const localVisit = visit({ id: '6954', officialGateEntryRef: 'DHOGate 2026 6954' });
  const live = new Promise<typeof localVisit>((resolve) => {
    setTimeout(() => resolve({ ...localVisit, supplierDisplayName: 'DataMan supplier' }), 10_000);
  });
  apiMocks.getVisit.mockImplementation((_id: string, options?: { local: boolean }) =>
    options?.local ? Promise.resolve(localVisit) : live);
  apiMocks.getQcInspection.mockResolvedValue(null);
  apiMocks.getTimeline.mockResolvedValue([]);
  render(<RouterProvider router={createMemoryRouter(
    [{ path: '/receiving/:id', element: <VisitDetailPage /> }],
    { initialEntries: ['/receiving/6954'] },
  )} />);

  await act(async () => { await vi.advanceTimersByTimeAsync(2_500); });
  expect(screen.getByRole('heading', { name: 'DHOGate 2026 6954' })).toBeTruthy();
  expect(screen.queryByText(/DataMan supplier/)).toBeNull();
  await act(async () => { await vi.advanceTimersByTimeAsync(7_500); });
  expect(screen.getByText('DataMan supplier')).toBeTruthy();
});

it('times out a hung truck detail read and offers retry', async () => {
  vi.useFakeTimers();
  apiMocks.getVisit.mockReturnValue(new Promise(() => undefined));
  apiMocks.getQcInspection.mockReturnValue(new Promise(() => undefined));
  apiMocks.getTimeline.mockReturnValue(new Promise(() => undefined));
  render(<RouterProvider router={createMemoryRouter(
    [{ path: '/receiving/:id', element: <VisitDetailPage /> }],
    { initialEntries: ['/receiving/stalled'] },
  )} />);

  await act(async () => { await vi.advanceTimersByTimeAsync(15_000); });

  expect(screen.getByText('The server did not answer in time. Nothing was changed. Try again.')).toBeTruthy();
  fireEvent.click(screen.getByRole('button', { name: 'Try again' }));
  expect(apiMocks.getVisit.mock.calls.filter((call) => call.length === 2)).toHaveLength(2);
});
