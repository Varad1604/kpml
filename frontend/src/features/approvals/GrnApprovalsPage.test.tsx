// @vitest-environment jsdom
import { cleanup, render, screen } from '@testing-library/react';
import { afterEach, expect, it, vi } from 'vitest';
import { MemoryRouter, Route, Routes, matchRoutes } from 'react-router-dom';
import { routes } from '../../App';
import { navItems } from '../../components/layout/nav';
import { user } from '../../test/fixtures081';

let current = user(['gate']);
const listGrnReplacementApprovals = vi.hoisted(() => vi.fn(async () => []));
vi.mock('../../auth/AuthContext', () => ({ useAuth: () => ({ user: current }) }));
vi.mock('../../api', async (load) => ({
  ...await load<typeof import('../../api')>(),
  api: { listGrnReplacementApprovals },
}));
afterEach(() => { cleanup(); listGrnReplacementApprovals.mockClear(); });

function renderRoute(role: 'gate' | 'gate_doc_authority' | 'ho') {
  current = user([role]);
  const route = matchRoutes(routes, '/approvals/grn-replacements')?.at(-1)?.route;
  render(<MemoryRouter initialEntries={['/approvals/grn-replacements']}>
    <Routes>
      <Route path="/approvals/grn-replacements" element={route?.element} />
      <Route path="/home" element={<h1>Home</h1>} />
    </Routes>
  </MemoryRouter>);
}

it.each(['gate_doc_authority', 'ho'] as const)('%s can open the GRN approvals queue', async (role) => {
  renderRoute(role);
  expect(await screen.findByText('No GRN replacement decisions pending.')).toBeTruthy();
  expect(listGrnReplacementApprovals).toHaveBeenCalledTimes(1);
});

it('keeps the GRN approvals route and navigation hidden from roles without the decision capability', async () => {
  renderRoute('gate');
  expect(await screen.findByRole('heading', { name: "You don't have access" })).toBeTruthy();
  expect(listGrnReplacementApprovals).not.toHaveBeenCalled();
  expect(navItems.find((item) => item.to === '/approvals/grn-replacements')?.caps).toEqual(['erp.plant_head_approval']);
});
