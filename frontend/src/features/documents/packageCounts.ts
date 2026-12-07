import type { DocumentPackageView } from '../../domain/types';

/** Checklist rows still missing a clean file (F-30: outside the component file). */
export function missingCount(p: DocumentPackageView) {
  return p.items.filter((i) => i.state === 'missing').length;
}
