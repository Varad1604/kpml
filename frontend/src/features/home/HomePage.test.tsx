// @vitest-environment jsdom
import { afterEach, expect, it, vi } from 'vitest';
import { cleanup, render, screen } from '@testing-library/react';
import { MemoryRouter } from 'react-router-dom';
import { user } from '../../test/fixtures081';

const mocks = vi.hoisted(() => ({ qcPage: vi.fn(), getVisitCounts: vi.fn(), listGrnQcExceptions: vi.fn() }));
const auth = vi.hoisted(() => ({ current: null as ReturnType<typeof user> | null }));
vi.mock('../../api', () => ({ api: mocks }));
vi.mock('../../auth/AuthContext', () => ({ useAuth: () => ({ user: auth.current }) }));
vi.mock('../dataman/DataManBits', () => ({ useAutoRefresh: () => undefined }));

import { HomePage } from './HomePage';

afterEach(() => {
  cleanup();
  vi.clearAllMocks();
  auth.current = null;
});

it.each([
  ['QC Reviewer / Manager', 'QC Reviewer'],
  ['Asha Reviewer', 'Asha Reviewer'],
])('shows the correct name for a reviewer whose saved name is %s', (displayName, expected) => {
  auth.current = { ...user(['qc_reviewer']), username: 'qc-reviewer', displayName };
  mocks.qcPage.mockResolvedValue({ counts: {} });
  render(<MemoryRouter><HomePage /></MemoryRouter>);
  expect(screen.getByText(new RegExp(`, ${expected}$`))).toBeTruthy();
});

it('matches the Pending tab count for QC work', async () => {
  auth.current = user(['qc']);
  mocks.qcPage.mockResolvedValue({
    data: [],
    page: 1,
    pageSize: 50,
    total: 10,
    counts: { pending: 3, in_progress: 2, returned: 5, submitted: 0 },
  });

  render(<MemoryRouter><HomePage /></MemoryRouter>);

  expect(await screen.findByText('3 waiting')).toBeTruthy();
});

it('shows the manager counts from the pending QC tab and current exception queue', async () => {
  auth.current = user(['qc_manager']);
  mocks.qcPage.mockResolvedValue({ counts: { pending: 7, submitted: 2 } });
  mocks.listGrnQcExceptions.mockResolvedValue([{}, {}, {}]);
  render(<MemoryRouter><HomePage /></MemoryRouter>);
  expect(await screen.findByText('7 waiting')).toBeTruthy();
  expect(await screen.findByText('3 current')).toBeTruthy();
  expect(mocks.listGrnQcExceptions).toHaveBeenCalledWith(false);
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
