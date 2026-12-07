import { describe, expect, it } from 'vitest';
import { renderToStaticMarkup } from 'react-dom/server';
import { TruckTracker } from './TruckTracker';
import { buildTracker, journeyFromPackage } from '../../domain/journey';
import { pkg, visit } from '../../test/fixtures081';

describe('<TruckTracker> (v0.8.1)', () => {
  it('renders 9 stages, the current one marked, Returned tag, running time and a collapsed history link', () => {
    const p = pkg({ history: [
      { id: 'h1', at: '2026-11-01T12:00:00.000Z', actor: 'HO Staff', action: 'Documents verified by Head Office', source: 'app', code: 'verify' },
      { id: 'h2', at: '2026-11-01T15:00:00.000Z', actor: 'Head Acc', action: 'Returned to Accountant', detail: 'TDS rate wrong', source: 'app', code: 'return_to_accountant' },
    ] });
    const html = renderToStaticMarkup(<TruckTracker tracker={buildTracker([visit()], journeyFromPackage(p), Date.parse('2026-11-01T16:30:00.000Z'))} history={<p>FULL-HISTORY</p>} />);
    expect(html.match(/data-stage=/g)).toHaveLength(9);
    expect(html.match(/data-state="done"/g)).toHaveLength(6);
    expect(html.match(/data-state="current"/g)).toHaveLength(1);
    expect(html).toContain('data-stage="accountant" data-state="current" aria-current="step"');
    expect(html).toContain('data-testid="returned-accountant"');
    expect(html).toContain('TDS rate wrong');
    expect(html).toContain('लेखापाल तपासणी पूर्ण');
    expect(html).toContain('12h 0m');
    expect(html).toContain('Show full history');
    expect(html).not.toContain('FULL-HISTORY');
  });
});
