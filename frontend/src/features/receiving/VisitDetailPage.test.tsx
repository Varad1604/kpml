// @vitest-environment jsdom
import { expect, it, vi } from 'vitest';
import { cleanup, render, screen } from '@testing-library/react';
import { MemoryRouter } from 'react-router-dom';
import { VisitDetailPage } from './VisitDetailPage';
import { visit, user } from '../../test/fixtures081';

const session = vi.hoisted((): { role: 'gate' | 'gate_doc' } => ({ role: 'gate' }));
vi.mock('../../auth/AuthContext', () => ({ useAuth: () => ({user: user([session.role])}) }));
vi.mock('../../api', () => ({ api: {
  getVisit: () => Promise.resolve({ ...visit({ qcStatus: 'submitted' }), latestQcRevision: { revision: 2, state: 'submitted' } }),
  getQcInspection: () => Promise.reject(new Error('Forbidden')),
  getTimeline: () => Promise.resolve([]),
} }));

it('shows the submitted revision when detailed readings are unavailable', async () => {
  render(<MemoryRouter><VisitDetailPage /></MemoryRouter>);
  await screen.findByText('Where it stands');
  expect(screen.queryByText('No readings submitted')).toBeNull();
  expect(screen.queryByText('No QC readings yet.')).toBeNull();
  expect(screen.getByText(/Latest submitted/).textContent).toContain('2');
});

it('shows the document operator the disabled GRN action and its QC reason', async () => {
  cleanup();
  session.role = 'gate_doc';
  try {
    render(<MemoryRouter><VisitDetailPage /></MemoryRouter>);
    const action = await screen.findByRole<HTMLButtonElement>('button', { name: 'Record GRN' });
    expect(action.disabled).toBe(true);
    expect(screen.getByText('GRN can be recorded only after QC accepts the load.')).toBeTruthy();
  } finally {
    cleanup();
    session.role = 'gate';
  }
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
