import { expect, it } from 'vitest';
import { roleQueueLinks } from './nav';

it('offers the queues assigned to each role without duplicating combined-role links', () => {
  expect(roleQueueLinks(['qc_reviewer', 'qc_manager'])).toEqual([
    { label: 'Awaiting QC decision', to: '/qc?tab=submitted' },
  ]);
  expect(roleQueueLinks(['gate_doc_authority'])).toEqual([
    { label: 'Gate queue', to: '/gate' },
    { label: 'Document packages', to: '/documents' },
    { label: 'GRN approvals', to: '/approvals/grn-replacements' },
    { label: 'Plate override approvals', to: '/approvals/plate-overrides' },
  ]);
});
