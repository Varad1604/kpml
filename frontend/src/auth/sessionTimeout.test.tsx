// @vitest-environment jsdom
import { act, cleanup, render, screen } from '@testing-library/react';
import { MemoryRouter, Route, Routes } from 'react-router-dom';
import { afterEach, expect, it, vi } from 'vitest';
import { AuthProvider } from './AuthContext';
import { RequireAuth } from './guards';
import { LoginPage } from '../features/auth/LoginPage';
import { user } from '../test/fixtures081';

const me = vi.hoisted(() => vi.fn());
vi.mock('../api', async load => ({...await load<typeof import('../api')>(), api: { me }}));
afterEach(() => { cleanup(); vi.useRealTimers(); });

it('redirects a stalled session check after eight seconds and ignores a late response', async () => {
  vi.useFakeTimers();
  let finish!: (value: ReturnType<typeof user>) => void;
  me.mockReturnValue(new Promise(resolve => { finish = resolve; }));
  render(<AuthProvider><MemoryRouter initialEntries={['/home']}><Routes>
    <Route element={<RequireAuth />}><Route path="/home" element={<h1>Home</h1>} /></Route>
    <Route path="/login" element={<LoginPage />} />
  </Routes></MemoryRouter></AuthProvider>);
  await act(async () => { await vi.advanceTimersByTimeAsync(8000); });
  expect(screen.getByText(/session check timed out/i)).toBeTruthy();
  await act(async () => finish(user(['gate'])));
  expect(screen.getByRole('heading', {name: 'Sign in'})).toBeTruthy();
});
