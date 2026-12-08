import { expect, it } from 'vitest';
import { renderToStaticMarkup } from 'react-dom/server';
import { TruckCard } from './components/truck/TruckCard';
import { Tabs } from './components/ui/Tabs';
import { buildCsv, formatDate, relativeAge } from './lib/format';
import { visit } from './test/fixtures081';

it('shows a calendar date for old records', () => {
  const old = '1990-01-01T00:00:00Z';
  expect(relativeAge(old)).toBe(formatDate(old));
});

it('shows thousands separators in queue badges', () => {
  const html = renderToStaticMarkup(<Tabs active="pending" items={[{key: 'pending', label: 'Pending', count: 13489}]} onSelect={() => {}} />);
  expect(html).toContain('13,489');
});

it('renders blanks and formula-like values as text on a truck card', () => {
  const html = renderToStaticMarkup(<TruckCard actors={[]} v={visit({vehicleNumber: ' ', officialGateEntryRef: '', supplierDisplayName: '=ABC'})} />);
  expect(html.match(/Not recorded/g)?.length).toBeGreaterThanOrEqual(2);
  expect(html).toContain('>=ABC<');
});

it('protects all four formula prefixes in the CSV', () => {
  expect(buildCsv(['Text'], [['=x'], ['+x'], ['-x'], ['@x']])).toBe("\uFEFFText\r\n'=x\r\n'+x\r\n'-x\r\n'@x");
});

it('shows the pending official GRN after recording a handwritten GRN', async () => {
  const { GrnTag } = await import('./components/ui/StatusTag');
  expect(renderToStaticMarkup(<GrnTag s="handwritten_recorded" />)).toContain('Handwritten GRN recorded · official GRN pending');
});
