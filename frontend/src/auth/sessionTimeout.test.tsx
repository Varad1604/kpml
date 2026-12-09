// @vitest-environment jsdom
import { act, cleanup, render, screen } from '@testing-library/react';
import { MemoryRouter, Route, Routes } from 'react-router-dom';
import { afterEach, expect, it, vi } from 'vitest';
import { AuthProvider } from './AuthContext';
import { RequireAuth } from './guards';
import { LoginPage } from '../features/auth/LoginPage';
import { user } from '../test/fixtures081';
import { useAuth } from './AuthContext';
import { workflowDraftKey } from '../lib/workflowDrafts';

const authApi = vi.hoisted(() => ({ me: vi.fn(), logout: vi.fn() }));
vi.mock('../api', async load => ({...await load<typeof import('../api')>(), api: authApi}));
afterEach(() => { cleanup(); vi.useRealTimers(); localStorage.clear(); vi.clearAllMocks(); });

it('redirects a stalled session check after eight seconds and ignores a late response', async () => {
  vi.useFakeTimers();
  let finish!: (value: ReturnType<typeof user>) => void;
  authApi.me.mockReturnValue(new Promise(resolve => { finish = resolve; }));
  render(<AuthProvider><MemoryRouter initialEntries={['/home']}><Routes>
    <Route element={<RequireAuth />}><Route path="/home" element={<h1>Home</h1>} /></Route>
    <Route path="/login" element={<LoginPage />} />
  </Routes></MemoryRouter></AuthProvider>);
  await act(async () => { await vi.advanceTimersByTimeAsync(8000); });
  expect(screen.getByText(/session check timed out/i)).toBeTruthy();
  await act(async () => finish(user(['gate'])));
  expect(screen.getByRole('heading', {name: 'Sign in'})).toBeTruthy();
});

it('clears local workflow drafts and redirects after sign-out even if the request fails', async () => {
  authApi.me.mockResolvedValue(user(['gate']));
  authApi.logout.mockRejectedValue(new Error('offline'));
  localStorage.setItem(workflowDraftKey('gate-user', 'receiving'), '{"values":{}}');
  function SignOutButton() {
    const { logout } = useAuth();
    return <button onClick={() => void logout()}>Sign out</button>;
  }
  render(<AuthProvider><MemoryRouter initialEntries={['/home']}><Routes>
    <Route element={<RequireAuth />}><Route path="/home" element={<SignOutButton />} /></Route>
    <Route path="/login" element={<h1>Signed out</h1>} />
  </Routes></MemoryRouter></AuthProvider>);

  await screen.findByRole('button', { name: 'Sign out' });
  await act(async () => screen.getByRole('button', { name: 'Sign out' }).click());
  expect(await screen.findByRole('heading', { name: 'Signed out' })).toBeTruthy();
  expect(localStorage.length).toBe(0);
});
