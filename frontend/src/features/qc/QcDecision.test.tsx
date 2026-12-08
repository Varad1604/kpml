// @vitest-environment jsdom
import { render, screen } from '@testing-library/react';
import { MemoryRouter } from 'react-router-dom';
import { expect, it, vi } from 'vitest';
import { visit } from '../../test/fixtures081';
import { QcDecisionCard } from './QcDecision';

vi.mock('../../auth/AuthContext', () => ({ useAuth: () => ({ user: { roles: ['qc_manager'] } }) }));

it('shows disabled acceptance and available rejection and return for above-limit manager review', () => {
  render(<MemoryRouter><QcDecisionCard visit={visit()} onDecided={vi.fn()} onReload={vi.fn()}
    inspection={{ inspectionId: 'QA-R64-qc', visitId: 'QA-R64-visit', qcStatus: 'submitted', reviews: [],
      deductionCalculation: { status: 'not_configured', value: null }, revisions: [{
        revision: 1, state: 'submitted', recordedAt: '2026-12-08T00:00:00Z', recordedBy: 'QA-R64-inspector',
        remarks: 'QA-R64 high moisture', revisionReason: null, measurements: [{code: 'moisture', value: '22', unit: 'percent'}],
      }] }} /></MemoryRouter>);
  const buttons = screen.getAllByRole<HTMLButtonElement>('button', { name: /^Accept/ });
  expect(buttons).toHaveLength(2);
  expect(buttons.every(button => button.disabled)).toBe(true);
  expect(screen.getByText('This load is above the limit. Plant Head must accept it.')).toBeTruthy();
  for (const name of [/^Reject/, /^Re-check/]) expect(screen.getByRole<HTMLButtonElement>('button', { name }).disabled).toBe(false);
});
