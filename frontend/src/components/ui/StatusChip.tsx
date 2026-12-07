import type { ReactNode } from 'react';
import { cn } from './cn';
import { toneClasses, type UiTone } from './tone';

export type { UiTone } from './tone';

export function StatusChip({ tone, children, className, size = 'md' }: { tone: UiTone; children: ReactNode; className?: string; size?: 'sm' | 'md' }) {
  const t = toneClasses[tone];
  return (
    <span className={cn('inline-flex items-center gap-1.5 whitespace-nowrap rounded-full border font-semibold',
      size === 'sm' ? 'px-2.5 py-0.5 text-[14px]' : 'px-3 py-1 text-[15px]', t.chip, className)}>
      <span aria-hidden className={cn('size-2 shrink-0 rounded-full', t.dot)} />
      {children}
    </span>
  );
}
