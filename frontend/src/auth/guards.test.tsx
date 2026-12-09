// @vitest-environment jsdom
import { afterEach, expect, it, vi } from 'vitest';
import { cleanup, render, screen } from '@testing-library/react';
import { MemoryRouter } from 'react-router-dom';
import { user } from '../test/fixtures081';

const auth = vi.hoisted(() => ({ current: null as { id: string } | null }));
vi.mock('./AuthContext', () => ({ useAuth: () => ({ user: auth.current }) }));

import { RequireCap } from './guards';

afterEach(() => {
  cleanup();
  vi.clearAllMocks();
});

it('shows a consistent access-denied message instead of redirecting', () => {
  auth.current = user(['gate']);
  render(<MemoryRouter><RequireCap cap="docs.prepare"><p>Protected content</p></RequireCap></MemoryRouter>);

  expect(screen.getByRole('alert').textContent).toContain("You don't have access");
  expect(screen.queryByText('Protected content')).toBeNull();
});
