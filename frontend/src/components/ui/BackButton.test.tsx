import { describe, expect, it, vi } from 'vitest';
import { renderToStaticMarkup } from 'react-dom/server';
import { MemoryRouter } from 'react-router-dom';
import type { User } from '../../domain/types';
import { user } from '../../test/fixtures081';

let current: User | null = null;
vi.mock('../../auth/AuthContext', () => ({ useAuth: () => ({ user: current }) }));

const { BackButton } = await import('./BackButton');
const { backTarget, hasInAppHistory, roleListPath } = await import('./backTarget');

const render = (path: string, fallback?: string) =>
  renderToStaticMarkup(<MemoryRouter initialEntries={[path]}><BackButton fallback={fallback} /></MemoryRouter>);

describe('BackButton (v0.8.1)', () => {
  it('maps every role to its list page', () => {
    expect(roleListPath(user(['accountant']))).toBe('/accounting');
    expect(roleListPath(user(['head_accountant']))).toBe('/accounting?tab=head');
    expect(roleListPath(user(['ho']))).toBe('/head-office');
    expect(roleListPath(user(['gate_doc']))).toBe('/documents');
    expect(roleListPath(user(['qc']))).toBe('/qc');
    expect(roleListPath(user(['gate']))).toBe('/gate'); // F-24 (v0.8.5)
    expect(roleListPath(user(['admin']))).toBe('/admin/users'); // F-24 (v0.8.5)
    expect(roleListPath(user([]))).toBe('/home');
  });

  it('steps back when there is in-app history, else uses the fallback', () => {
    expect(hasInAppHistory('default', null)).toBe(false);
    expect(hasInAppHistory('abc123', null)).toBe(true);
    expect(hasInAppHistory('abc123', { idx: 0 })).toBe(false);
    expect(hasInAppHistory('default', { idx: 2 })).toBe(true);
    expect(backTarget({ hasHistory: true, user: user(['accountant']), pathname: '/accounting/p1' })).toBe(-1);
    expect(backTarget({ hasHistory: false, user: user(['accountant']), pathname: '/accounting/p1' })).toBe('/accounting');
    expect(backTarget({ hasHistory: false, fallback: '/head-office', user: user(['admin']), pathname: '/head-office/p1' })).toBe('/head-office');
    // Never "back" to the page you are on.
    expect(backTarget({ hasHistory: false, user: user(['ho']), pathname: '/head-office' })).toBe('/home');
  });

  it('with no history (direct link) links to the role list page', () => {
    current = user(['accountant']);
    const html = render('/accounting/p1');
    expect(html).toContain('href="/accounting"');
    expect(html).toContain('Back');
    expect(html).toContain('मागे');
    current = user(['head_accountant']);
    expect(render('/accounting/p1')).toContain('href="/accounting?tab=head"');
    current = user(['gate']);
    expect(render('/receiving/v1', '/home')).toContain('href="/home"');
  });
});
