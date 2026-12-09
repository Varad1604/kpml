// @vitest-environment jsdom
import { afterEach, expect, it, vi } from 'vitest';
import { act, cleanup, fireEvent, render, screen } from '@testing-library/react';
import { createMemoryRouter, RouterProvider } from 'react-router-dom';
import { VisitDetailPage } from './VisitDetailPage';

const auth = vi.hoisted(() => ({ user: { id: 'gate-user', username: 'gate-user', displayName: 'Gate Operator', active: true, roles: ['gate'] } }));
const apiMocks = vi.hoisted(() => ({
  getVisit: vi.fn(),
  getQcInspection: vi.fn(),
  getTimeline: vi.fn(),
}));
vi.mock('../../auth/AuthContext', () => ({ useAuth: () => auth }));
vi.mock('../../api', async (importOriginal) => {
  const actual = await importOriginal<typeof import('../../api')>();
  return { ...actual, api: { ...actual.api, ...apiMocks } };
});

afterEach(() => { cleanup(); vi.useRealTimers(); vi.clearAllMocks(); });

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
  expect(apiMocks.getVisit).toHaveBeenCalledTimes(2);
});
