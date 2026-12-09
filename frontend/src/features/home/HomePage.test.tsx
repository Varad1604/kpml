// @vitest-environment jsdom
import { afterEach, expect, it, vi } from 'vitest';
import { cleanup, render, screen } from '@testing-library/react';
import { MemoryRouter } from 'react-router-dom';
import { user } from '../../test/fixtures081';

const mocks = vi.hoisted(() => ({ qcPage: vi.fn(), getVisitCounts: vi.fn() }));
const auth = vi.hoisted(() => ({ current: null as ReturnType<typeof user> | null }));
vi.mock('../../api', () => ({ api: { qcPage: mocks.qcPage, getVisitCounts: mocks.getVisitCounts } }));
vi.mock('../../auth/AuthContext', () => ({ useAuth: () => ({ user: auth.current }) }));
vi.mock('../dataman/DataManBits', () => ({ useAutoRefresh: () => undefined }));

import { HomePage } from './HomePage';

afterEach(() => {
  cleanup();
  vi.clearAllMocks();
  auth.current = null;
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

it('reserves visible count badges on the first Home render while counts load', () => {
  auth.current = user(['gate']);
  mocks.getVisitCounts.mockReturnValue(new Promise(() => undefined));
  render(<MemoryRouter><HomePage /></MemoryRouter>);

  expect(screen.getAllByLabelText('Loading count').length).toBeGreaterThan(0);
});

it('replaces loading count placeholders when the count request fails', async () => {
  auth.current = user(['gate']);
  mocks.getVisitCounts.mockRejectedValue(new Error('Counts unavailable'));
  render(<MemoryRouter><HomePage /></MemoryRouter>);

  expect(await screen.findAllByLabelText('Count unavailable')).not.toHaveLength(0);
  expect(screen.queryByLabelText('Loading count')).toBeNull();
});
