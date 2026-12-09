// @vitest-environment jsdom
// Round 10 R9-1: official GRN over a handwritten GRN: reason, pending indicator, approve / reject.
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { RouterProvider, createMemoryRouter } from 'react-router-dom';
import type { ReceivingVisit, User } from '../../domain/types';
import { visit, user } from '../../test/fixtures081';

const auth = vi.hoisted(() => ({ current: null as User | null }));
const api = vi.hoisted(() => ({
  decideGrnReplacement: vi.fn(),
  recordGrn: vi.fn(),
  getVisit: vi.fn(),
  getQcInspection: vi.fn(async () => null),
  getTimeline: vi.fn(async () => []),
  packageAllowsHandwrittenGrn: vi.fn(async () => false),
}));
vi.mock('../../auth/AuthContext', () => ({ useAuth: () => ({ user: auth.current }) }));
vi.mock('../../api', async (importOriginal) => ({ ...(await importOriginal<typeof import('../../api')>()), api }));

import { GrnReplacementPanel } from './GrnReplacementPanel';
import { FollowUpPage } from '../followup/FollowUpPage';

const paper = (over: Partial<ReceivingVisit> = {}) => visit({
  grnStatus: 'handwritten_recorded', officialGrnRef: null, handwrittenGrnRef: 'HW-7001', handwrittenGrnDate: '2026-11-01', version: 7, ...over,
});
const pending = (requestedById: string) => paper({
  pendingGrnReplacement: { officialGrnRef: 'QA-OFF-7001', reason: 'Official GRN made in DataMan', requestedById, requestedBy: 'Gate Op', requestedAt: null },
});
const da = (id: string): User => ({ ...user(['gate_doc_authority']), id });

beforeEach(() => { vi.clearAllMocks(); });
afterEach(() => cleanup());

it('shows nothing when no official GRN is waiting', () => {
  auth.current = da('u-da');
  const { container } = render(<GrnReplacementPanel v={paper()} onDecided={vi.fn()} />);
  expect(container.textContent).toBe('');
});

it('lets another Document Authority approve, sending the version and decision', async () => {
  auth.current = da('u-da-2');
  const approved = paper({ grnStatus: 'reference_recorded', officialGrnRef: 'QA-OFF-7001', version: 8 });
  api.decideGrnReplacement.mockResolvedValue(approved);
  const onDecided = vi.fn();
  render(<GrnReplacementPanel v={pending('u-gate')} onDecided={onDecided} />);
  expect(screen.getByText('Official GRN waiting for approval')).toBeTruthy();
  expect(screen.getByText(/Official GRN made in DataMan/)).toBeTruthy();
  expect((screen.getByRole('button', { name: 'Approve official GRN' }) as HTMLButtonElement).disabled).toBe(true);
  fireEvent.change(screen.getByLabelText(/^Decision reason/), { target: { value: 'Checked against the original slip.' } });
  fireEvent.click(screen.getByRole('button', { name: 'Approve official GRN' }));
  await waitFor(() => expect(onDecided).toHaveBeenCalledWith(approved));
  expect(api.decideGrnReplacement).toHaveBeenCalledWith('v1', { decision: 'approve', note: 'Checked against the original slip.' }, expect.objectContaining({ expectedVersion: 7 }));
});

it('lets the approver reject with a note', async () => {
  auth.current = { ...user(['ho']), id: 'u-ho' };
  api.decideGrnReplacement.mockResolvedValue(paper());
  render(<GrnReplacementPanel v={pending('u-gate')} onDecided={vi.fn()} />);
  fireEvent.change(screen.getByLabelText(/^Decision reason/), { target: { value: 'Wrong challan on source slip.' } });
  fireEvent.click(screen.getByRole('button', { name: 'Reject' }));
  await waitFor(() => expect(api.decideGrnReplacement).toHaveBeenCalledWith('v1', { decision: 'reject', note: 'Wrong challan on source slip.' }, expect.anything()));
});

it('does not offer approval to the person who asked, or to the Gate', () => {
  auth.current = da('u-da');
  render(<GrnReplacementPanel v={pending('u-da')} onDecided={vi.fn()} />);
  expect(screen.getByText(/another Document Authority must approve it/)).toBeTruthy();
  expect(screen.queryByRole('button', { name: 'Approve official GRN' })).toBeNull();
  cleanup();
  auth.current = user(['gate']);
  render(<GrnReplacementPanel v={pending('u-da')} onDecided={vi.fn()} />);
  expect(screen.getByText(/A Document Authority must approve it/)).toBeTruthy();
  expect(screen.queryByRole('button', { name: 'Approve official GRN' })).toBeNull();
  expect(screen.queryByRole('button', { name: 'Reject' })).toBeNull();
});

const renderGrnJob = () => render(
  <RouterProvider router={createMemoryRouter([{ path: '/gate/follow-up/:id', element: <FollowUpPage /> }], { initialEntries: ['/gate/follow-up/v1?do=grn'] })} />,
);

it('asks for a reason before an official GRN replaces a handwritten GRN, then shows it is waiting', async () => {
  auth.current = user(['gate']);
  api.getVisit.mockResolvedValue(paper());
  api.recordGrn.mockResolvedValue(pending('u-gate'));
  renderGrnJob();
  fireEvent.change(await screen.findByLabelText(/^GRN No/), { target: { value: 'QA-OFF-7001' } });
  fireEvent.click(screen.getByText('I checked this GRN in DataMan myself.'));
  fireEvent.click(screen.getByRole('button', { name: 'Next' }));
  expect(await screen.findByText(/Give the reason for replacing the handwritten GRN/)).toBeTruthy();
  fireEvent.change(screen.getByLabelText(/Reason for replacing the handwritten GRN/), { target: { value: 'Official GRN made in DataMan' } });
  fireEvent.click(screen.getByRole('button', { name: 'Next' }));
  fireEvent.click(await screen.findByRole('button', { name: 'Send for approval' }));
  expect(await screen.findByText('Sent for approval')).toBeTruthy();
  expect(api.recordGrn).toHaveBeenCalledWith('v1', expect.objectContaining({ officialGrnRef: 'QA-OFF-7001', replacementReason: 'Official GRN made in DataMan' }), expect.anything());
});

it('shows the waiting request instead of the GRN form, and hides handwritten GRN when the policy is off', async () => {
  auth.current = user(['gate']);
  api.getVisit.mockResolvedValue(pending('u-gate'));
  renderGrnJob();
  expect(await screen.findByText('Official GRN waiting for approval')).toBeTruthy();
  expect(screen.queryByRole('button', { name: 'Send for approval' })).toBeNull();
  cleanup();
  api.getVisit.mockResolvedValue(visit({ grnStatus: 'not_recorded', officialGrnRef: null }));
  renderGrnJob();
  await screen.findByText(/Enter the GRN No/);
  await waitFor(() => expect(api.packageAllowsHandwrittenGrn).toHaveBeenCalled());
  expect(screen.queryByRole('button', { name: 'Record handwritten GRN' })).toBeNull();
});
