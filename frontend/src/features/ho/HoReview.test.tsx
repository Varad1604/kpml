import { describe, expect, it, vi } from 'vitest';
import { renderToStaticMarkup } from 'react-dom/server';
import { MemoryRouter, Route, Routes } from 'react-router-dom';
import type { DocumentPackageView, User } from '../../domain/types';
import { pkg, user } from '../../test/fixtures081';

/** v0.8.3 (F-02/F-03): no dead header link; "Request correction" only where the backend allows it. */
let current: User | null = null;
let data: DocumentPackageView = pkg();
vi.mock('../../auth/AuthContext', () => ({ useAuth: () => ({ user: current }) }));
vi.mock('../../hooks/useAsync', () => ({ useAsync: () => ({ state: { status: 'success', data }, reload: () => undefined, setData: () => undefined }) }));
const { HoReviewPage } = await import('./HoPages');

const render = (p: DocumentPackageView) => {
  data = p;
  return renderToStaticMarkup(<MemoryRouter initialEntries={['/head-office/p1']}><Routes><Route path="/head-office/:id" element={<HoReviewPage />} /></Routes></MemoryRouter>);
};

describe('HO review actions (v0.8.3)', () => {
  it('before Start review: no link to /head-office/:id/correct and no correction button, a hint instead', () => {
    current = user(['ho']);
    for (const status of ['submitted_to_ho', 'resubmitted'] as const) {
      const html = render(pkg({ status, accounting: null }));
      expect(html).not.toContain('/correct"');
      expect(html).not.toContain('Correction requested</a>');
      expect(html).not.toContain('Request correction from Gate');
      expect(html).toContain('data-testid="ho-start-review-first"');
      expect(html).toContain('Start review');
    }
  });

  it('under review and after a Head Accountant return: Request correction is offered', () => {
    current = user(['ho']);
    for (const status of ['under_ho_review', 'returned_to_ho'] as const) {
      const html = render(pkg({ status }));
      expect(html).toContain('data-testid="ho-request-correction"');
      expect(html).not.toContain('data-testid="ho-start-review-first"');
    }
  });
});
