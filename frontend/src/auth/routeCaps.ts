import type { Capability } from './permissions';

/**
 * F-08 (v0.8.4): the capability each card's page needs — the same RequireCap as the route in
 * App.tsx. A card is shown only when the user holds it, so no card bounces back to Home.
 */
export function cardCapability(to: string): Capability {
  const path = to.split('?')[0]!;
  const rules: [RegExp, Capability][] = [
    [/^\/receiving\/new$/, 'receiving.create'], [/^\/gate\/follow-up/, 'gate.followup'], [/^\/gate$/, 'receiving.create'],
    [/^\/receiving/, 'receiving.view'], [/^\/qc/, 'qc.queue.view'], [/^\/overview/, 'overview.view'], [/^\/admin\/users/, 'admin.users'],
    [/^\/documents/, 'docs.prepare'], [/^\/head-office/, 'ho.inbox'], [/^\/erp-milestones/, 'ho.inbox'], [/^\/accounting/, 'accounting.inbox'],
  ];
  return rules.find(([pattern]) => pattern.test(path))?.[1] ?? 'receiving.view';
}

