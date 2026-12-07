import type { BiLabel } from '../../lib/i18n';
import { cn } from './cn';

/** English label followed by its Marathi text in muted ink (v0.8.1 bilingual labels). */
export function Bi({ l, className, mrClassName }: { l: BiLabel; className?: string; mrClassName?: string }) {
  return (
    <span className={className}>
      {l.en}
      {/* U1: Marathi as a smaller sub-label, with a real space so text never runs together. */}
      {l.mr !== l.en && <span lang="mr" className={cn('ml-1.5 text-[0.85em] font-normal text-muted', mrClassName)}>{' '}{l.mr}</span>}
    </span>
  );
}
