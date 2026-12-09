// @vitest-environment jsdom
import { afterEach, expect, it, vi } from 'vitest';
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { createMemoryRouter, RouterProvider } from 'react-router-dom';
import { PackagesPage } from './DocumentPages';

const packagePage = vi.hoisted(() => vi.fn());
const auth = vi.hoisted(() => ({ user: { id: 'docs-user', username: 'docs-user', displayName: 'Docs Authority', active: true, roles: ['gate_doc_authority'] } }));
vi.mock('../../api', async (importOriginal) => {
  const actual = await importOriginal<typeof import('../../api')>();
  return { ...actual, api: { ...actual.api, packagePage } };
});
vi.mock('../../auth/AuthContext', () => ({ useAuth: () => auth }));
vi.mock('./GateArrivals', () => ({ GateArrivals: () => null }));

afterEach(() => { cleanup(); vi.clearAllMocks(); });

it('sends package search and date filters to the list API and preserves them in the URL', async () => {
  packagePage.mockResolvedValue({ data: [], page: 1, pageSize: 50, total: 0, counts: {} });
  const router = createMemoryRouter(
    [{ path: '/documents', element: <PackagesPage /> }],
    { initialEntries: ['/documents?tab=prep'] },
  );
  render(<RouterProvider router={router} />);

  const search = screen.getByRole('searchbox', { name: 'Search package, invoice or supplier' });
  fireEvent.change(search, { target: { value: 'INV-QA' } });
  await waitFor(() => expect(packagePage).toHaveBeenLastCalledWith(expect.objectContaining({ search: 'INV-QA' })));
  fireEvent.change(screen.getByRole('combobox', { name: 'Packages created in' }), { target: { value: '30' } });
  await waitFor(() => expect(packagePage).toHaveBeenLastCalledWith(expect.objectContaining({ search: 'INV-QA', sinceDays: 30 })));

  const params = new URLSearchParams(router.state.location.search);
  expect(params.get('q')).toBe('INV-QA');
  expect(params.get('days')).toBe('30');
  expect(params.get('tab')).toBe('prep');
});
