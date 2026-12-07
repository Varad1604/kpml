/// <reference types="node" />
// @vitest-environment jsdom
import { expect, it } from 'vitest';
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
