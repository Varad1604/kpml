// @vitest-environment jsdom
import { afterEach, expect, it, vi } from 'vitest';
import { cleanup, render, screen } from '@testing-library/react';
import { MemoryRouter } from 'react-router-dom';
import { user } from '../../test/fixtures081';

const mocks = vi.hoisted(() => ({ qcPage: vi.fn() }));
const auth = vi.hoisted(() => ({ current: null as ReturnType<typeof user> | null }));
vi.mock('../../api', () => ({ api: { qcPage: mocks.qcPage } }));
vi.mock('../../auth/AuthContext', () => ({ useAuth: () => ({ user: auth.current }) }));
vi.mock('../dataman/DataManBits', () => ({ useAutoRefresh: () => undefined }));

import { HomePage } from './HomePage';

afterEach(() => {
  cleanup();
  vi.clearAllMocks();
});

it('counts only pending and in-progress inspections as waiting for QC', async () => {
  auth.current = user(['qc']);
  mocks.qcPage.mockResolvedValue({
    data: [],
    page: 1,
    pageSize: 50,
    total: 10,
    counts: { pending: 3, in_progress: 2, returned: 5, submitted: 0 },
  });

  render(<MemoryRouter><HomePage /></MemoryRouter>);

  expect(await screen.findByText('5 waiting')).toBeTruthy();
});
