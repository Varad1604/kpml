import { cn } from './cn';

/** F-30 (v0.8.5): shared input classes, outside the component file (fast refresh). */
export const inputCls = (invalid: boolean, extra?: string) =>
  cn(
    'h-12 w-full rounded-lg border bg-white px-3.5 text-[17px] text-ink',
    'focus:outline-3 focus:outline-offset-0 focus:outline-brand-600 focus-visible:outline-offset-0',
    'read-only:bg-paper-deep disabled:bg-paper-deep disabled:text-muted',
    invalid ? 'border-problem' : 'border-field',
    extra,
  );
