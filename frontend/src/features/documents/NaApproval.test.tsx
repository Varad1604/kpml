// @vitest-environment jsdom
// Round 9 R9-2: approving a "not applicable" mark needs a 10-300 character note (server rule).
// The SPA offers the reason chips, keeps Approve disabled until the note is long enough, and sends it.
import { afterEach, beforeAll, expect, it, vi } from 'vitest';
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { MemoryRouter } from 'react-router-dom';
import { pkg, user } from '../../test/fixtures081';
import type { DocumentPackageView } from '../../domain/types';

const calls = vi.hoisted(() => [] as unknown[][]);
vi.mock('../../auth/AuthContext', () => ({ useAuth: () => ({ user: user(['gate_doc_authority']) }) }));
vi.mock('../../api', async () => {
  const errors = await vi.importActual<typeof import('../../api/errors')>('../../api/errors');
  return {
    ...errors,
    toApiError: (e: unknown) => e,
    api: {
      decideNotApplicable: async (...args: unknown[]) => { calls.push(args); return draft; },
    },
  };
});
const { Checklist, NA_REASON_CHIPS, naApprovalNoteOk } = await import('./shared');

const draft: DocumentPackageView = pkg({
  status: 'draft', version: 3,
  items: [{ category: 'eway_bill', state: 'not_applicable', files: [], notApplicableReason: 'n/a', naApproval: 'pending_approval', hoCheck: 'unchecked', hoNote: null }],
} as Partial<DocumentPackageView>);

beforeAll(() => {
  HTMLDialogElement.prototype.showModal = function () { this.setAttribute('open', ''); };
  HTMLDialogElement.prototype.close = function () { this.removeAttribute('open'); };
});
afterEach(() => { cleanup(); calls.length = 0; });

it('note rule matches the server (10-300 characters, trimmed)', () => {
  expect(naApprovalNoteOk('')).toBe(false);
  expect(naApprovalNoteOk('  short   ')).toBe(false);
  expect(naApprovalNoteOk('a'.repeat(10))).toBe(true);
  expect(naApprovalNoteOk('a'.repeat(300))).toBe(true);
  expect(naApprovalNoteOk('a'.repeat(301))).toBe(false);
  for (const chip of NA_REASON_CHIPS) expect(naApprovalNoteOk(chip)).toBe(true);
});

it('Approve stays disabled until a note is given, then sends the note', async () => {
  const onChanged = vi.fn();
  render(<MemoryRouter><Checklist p={draft} mode="gate" editable onChanged={onChanged} /></MemoryRouter>);
  fireEvent.click(screen.getByRole('button', { name: 'Approve N/A' }));
  const dialog = await screen.findByRole('dialog', { name: 'Approve not applicable?' });
  const approve = Array.from(dialog.querySelectorAll('button')).find((b) => b.textContent === 'Approve N/A')!;
  // The gate's reason "n/a" is prefilled but too short.
  expect(approve.disabled).toBe(true);
  fireEvent.submit(dialog.querySelector('form')!);
  expect(calls).toHaveLength(0);
  fireEvent.click(screen.getByRole('button', { name: NA_REASON_CHIPS[1] }));
  expect(approve.disabled).toBe(false);
  fireEvent.click(approve);
  await waitFor(() => expect(calls).toHaveLength(1));
  const [id, category, decision, note] = calls[0]!;
  expect([id, category, decision, note]).toEqual(['p1', 'eway_bill', 'approve', NA_REASON_CHIPS[1]]);
  await waitFor(() => expect(onChanged).toHaveBeenCalled());
});
