import { cn } from './cn';

/**
 * primary   solid ink, the one next action on a screen
 * secondary 1px ink outline (e.g. "Attach PDF")
 * ghost     plain text link styled action ("Cancel", "Open")
 * danger    brick outline, for a destructive step that opens a confirm
 * dangerSolid brick fill, only for the final destructive confirm in a dialog
 */
export type Variant = 'primary' | 'secondary' | 'ghost' | 'danger' | 'dangerSolid';
export type Size = 'md' | 'lg' | 'sm';

const variants: Record<Variant, string> = {
  primary: 'border border-brand-600 bg-brand-600 text-white shadow-sm hover:bg-brand-700 hover:border-brand-700 disabled:border-paper-deep disabled:bg-paper-deep disabled:text-faint disabled:shadow-none',
  secondary: 'border border-field bg-surface text-ink hover:border-brand-600 hover:bg-brand-50 disabled:border-field disabled:text-faint disabled:bg-transparent',
  ghost: 'border border-transparent !px-1 bg-transparent text-brand-700 underline decoration-brand-100 underline-offset-[4px] hover:decoration-brand-700 disabled:text-faint disabled:no-underline',
  danger: 'border border-problem bg-surface text-problem hover:bg-problem-bg disabled:border-field disabled:text-faint',
  dangerSolid: 'border border-problem bg-problem text-paper hover:bg-[#86271a] disabled:opacity-60',
};
// 40px tap targets on phones; 36px (32px small) on desktop.
const sizes: Record<Size, string> = {
  sm: 'h-11 px-3.5 text-[15px]',
  md: 'h-12 px-5 text-[16px]',
  lg: 'h-14 px-7 text-[17px]',
};

export function buttonClasses(variant: Variant = 'primary', size: Size = 'md', className?: string) {
  return cn('inline-flex items-center justify-center gap-2 rounded-lg font-semibold whitespace-nowrap transition-colors disabled:cursor-not-allowed', sizes[size], variants[variant], className);
}

