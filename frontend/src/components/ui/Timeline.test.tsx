/// <reference types="node" />
// @vitest-environment jsdom
import { MemoryRouter } from 'react-router-dom';
import { fireEvent, within } from '@testing-library/react';
import { VisitDetailPage } from '../../features/receiving/VisitDetailPage';
import { api } from '../../api';
import { visit } from '../../test/fixtures081';
import { expect, it, vi } from 'vitest';
import { render } from '@testing-library/react';
import { readFileSync } from 'node:fs';
import { Timeline } from './Timeline';
import type { TimelineEvent } from '../../domain/types';

it('renders backend action and source codes without internal labels or identifiers', () => {
  const sources = ['handlers.rs', 'erp_automation.rs'].map(file =>
    readFileSync('../backend/crates/kpmpl-api/src/' + file, 'utf8')).join(' ');
  const codes = new Set([...sources.matchAll(/["']([a-z]+(?:_[a-z]+)*)["']/g)].map(match => match[1]!));
  codes.add('future_unknown_action');
  const result = render(<Timeline events={[...codes].map(code => ({
    id: code, at: '2026-12-07T00:00:00Z', action: code, actor: 'erp_automation',
    detail: 'Auto-populated doc_id=QA-R63-001 user_id=hidden', source: code as TimelineEvent['source'],
  }))} />);
  const visible = result.container.textContent;
  expect(visible).not.toMatch(/[a-z]+_[a-z_]+|\w+_id=/);
  expect(visible).toContain('Not applicable approved');
  expect(visible).toContain('DataMan sync');
  expect(visible).not.toContain('hidden');
});

vi.mock('../../auth/AuthContext', () => ({ useAuth: () => ({ user: null }) }));

it('renders mapped actors throughout the visit journey and expanded timeline history', async () => {
  vi.spyOn(api, 'getVisit').mockResolvedValue(visit({ createdBy: 'erp_automation', officialGateEntryRef: 'QA-R64-journey' }));
  vi.spyOn(api, 'getQcInspection').mockResolvedValue(null);
  vi.spyOn(api, 'getTimeline').mockResolvedValue([{
    id: 'QA-R64-event', at: '2026-12-07T00:00:00Z', action: 'gate_confirmed', actor: 'erp_automation',
    detail: 'user_id=hidden', source: 'app',
  }]);
  try {
    const view = render(<MemoryRouter><VisitDetailPage /></MemoryRouter>);
    const page = within(view.container);
    fireEvent.click(await page.findByRole('button', { name: /show full history/i }));
    expect(page.getByText('Gate entry confirmed')).toBeTruthy();
    expect(view.container.textContent).not.toMatch(/erp_automation|gate_confirmed|user_id=hidden/);
    expect(page.getAllByText(/DataMan sync/).length).toBeGreaterThanOrEqual(3);
  } finally { vi.restoreAllMocks(); }
});
