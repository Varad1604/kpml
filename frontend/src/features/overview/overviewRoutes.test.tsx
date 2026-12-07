// @vitest-environment jsdom
import { cleanup, render, screen } from '@testing-library/react';
import { afterEach, expect, it, vi } from 'vitest';
import { matchRoutes, MemoryRouter } from 'react-router-dom';
import { routes } from '../../App';
import matrix from '../../auth/role-matrix.json';
import { user } from '../../test/fixtures081';
import type { RoleCode } from '../../domain/types';

let current = user(['gate']);
const getOverview = vi.hoisted(() => vi.fn(() => new Promise(() => {})));
vi.mock('../../api', async (load) => ({
  ...await load<typeof import('../../api')>(), api: { getOverview },
}));
vi.mock('../../auth/AuthContext', () => ({ useAuth: () => ({ user: current }) }));
afterEach(() => { cleanup(); getOverview.mockClear(); });

function checkRoute(path: string, allowed: boolean) {
  const route = matchRoutes(routes, path)?.at(-1)?.route;
  render(<MemoryRouter initialEntries={[path]}>{route?.element}</MemoryRouter>);
  expect(screen.getByRole('heading', { name: allowed ? 'Operations Overview' : "You don't have access" })).toBeTruthy();
  expect(getOverview).toHaveBeenCalledTimes(allowed ? 1 : 0);
}

for (const role of Object.keys(matrix.roles) as RoleCode[]) {
  it.each(['/overview', '/reports/overview'])(role + ' visiting %s', path => {
    const allowed = !['gate', 'qc', 'gate_doc'].includes(role);
    current = { ...user([role]), overviewAllowed: allowed };
    checkRoute(path, allowed);
  });
}

it('honors an overview grant returned at login for QC', () => {
  current = { ...user(['qc']), overviewAllowed: true };
  checkRoute('/reports/overview', true);
});

it('honors a removed management grant without requesting the report', () => {
  current = { ...user(['ho']), overviewAllowed: false };
  checkRoute('/overview', false);
});
