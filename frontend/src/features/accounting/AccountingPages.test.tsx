import { describe, expect, it, vi } from 'vitest';
import { renderToStaticMarkup } from 'react-dom/server';
import { MemoryRouter } from 'react-router-dom';
import type { User } from '../../domain/types';
import { pkg, user } from '../../test/fixtures081';

let current: User | null = null;
vi.mock('../../auth/AuthContext', () => ({ useAuth: () => ({ user: current }) }));
const { AccountingCase } = await import('./AccountingPages');

const render = () => renderToStaticMarkup(<MemoryRouter><AccountingCase p={pkg()} onChanged={() => undefined} /></MemoryRouter>);
const pos = (html: string, needle: string) => { const i = html.indexOf(needle); expect(i, needle).toBeGreaterThan(-1); return i; };

describe('accounting case page order (v0.8.1)', () => {
  it('renders case header, Documents, Verification, DataMan milestones, then the tracker', () => {
    current = user(['accountant']);
    const html = render();
    const header = pos(html, 'data-testid="case-header"');
    const docs = pos(html, '>Documents<');
    const verification = pos(html, '>Verification<');
    const tracker = pos(html, 'data-testid="truck-tracker"');
    expect(header).toBeLessThan(docs);
    expect(docs).toBeLessThan(verification);
    expect(verification).toBeLessThan(tracker);
    expect(pos(html, 'invoice.pdf')).toBeLessThan(verification); // package PDFs listed in Documents
    expect(html).toContain('0008-HO'); // GRN No. in the header
  });

  it('accountant gets Mark checked / Note issue on each of the three checks', () => {
    current = user(['accountant']);
    const html = render();
    expect(html.match(/data-testid="mark-checked-/g)).toHaveLength(3);
    expect(html.match(/data-testid="note-issue-/g)).toHaveLength(3);
  });

  it('head accountant sees the checks read-only plus the Approve / Return section', () => {
    current = user(['head_accountant']);
    const html = renderToStaticMarkup(<MemoryRouter><AccountingCase p={pkg({ status: 'with_head_accountant', accounting: { ...pkg().accounting!, stage: 'with_head_accountant', submittedAt: '2026-11-01T15:00:00.000Z', submittedBy: 'Accountant' } })} onChanged={() => undefined} /></MemoryRouter>);
    expect(html).not.toContain('data-testid="mark-checked-');
    expect(html).not.toContain('data-testid="note-issue-');
    expect(html).toContain('data-testid="approve-return"');
    expect(pos(html, '>Documents<')).toBeLessThan(pos(html, '>Verification<'));
    // Read-only even while the package is still with the Accountant.
    const early = render();
    expect(early).not.toContain('data-testid="mark-checked-');
  });
});
