// @vitest-environment jsdom
import { expect, it, vi } from 'vitest';
import { render, screen } from '@testing-library/react';
import { MemoryRouter } from 'react-router-dom';
import { VisitDetailPage } from './VisitDetailPage';
import { visit, user } from '../../test/fixtures081';

vi.mock('../../auth/AuthContext', () => ({ useAuth: () => ({user: user(['gate'])}) }));
vi.mock('../../api', () => ({ api: {
  getVisit: async () => ({ ...visit({ qcStatus: 'submitted' }), latestQcRevision: { revision: 2, state: 'submitted' } }),
  getQcInspection: async () => { throw new Error('Forbidden'); },
  getTimeline: async () => [],
} }));

it('shows the submitted revision when detailed readings are unavailable', async () => {
  render(<MemoryRouter><VisitDetailPage /></MemoryRouter>);
  await screen.findByText('Where it stands');
  expect(screen.queryByText('No readings submitted')).toBeNull();
  expect(screen.queryByText('No QC readings yet.')).toBeNull();
  expect(screen.getByText(/Latest submitted/).textContent).toContain('2');
});

it('refreshes a mounted visit when QC is saved in the same or another tab', async () => {
  const { renderHook, cleanup } = await import('@testing-library/react');
  const { notifyQcChange, useQcRefresh } = await import('../qc/qcRefresh');
  cleanup();
  const reload = vi.fn();
  const hook = renderHook(() => useQcRefresh(reload));
  notifyQcChange();
  window.dispatchEvent(new StorageEvent('storage', { key: 'kpmpl-qc-updated', newValue: 'QA-R63-change' }));
  expect(reload).toHaveBeenCalledTimes(2);
  hook.unmount();
  notifyQcChange();
  expect(reload).toHaveBeenCalledTimes(2);
});
