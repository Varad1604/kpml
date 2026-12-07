import { forwardRef, type ButtonHTMLAttributes } from 'react';
import { useFormSubmit } from './formSubmit';
import { Link, type LinkProps } from 'react-router-dom';
import { buttonClasses, type Size, type Variant } from './buttonClasses';

export interface ButtonProps extends ButtonHTMLAttributes<HTMLButtonElement> {
  variant?: Variant;
  size?: Size;
  loading?: boolean;
}

export const Button = forwardRef<HTMLButtonElement, ButtonProps>(function Button(
  { variant = 'primary', size = 'md', loading, children, className, disabled, type = 'button', onClick, ...rest }, ref,
) {
  const submit = useFormSubmit();
  // Inside a SafeForm a submit button calls the handler itself (native submit may be sandbox-blocked).
  const viaCtx = type === 'submit' && !!submit;
  return (
    <button
      ref={ref}
      type={viaCtx ? 'button' : type}
      onClick={(e) => { onClick?.(e); if (viaCtx && !e.defaultPrevented) submit(); }}
      disabled={disabled || loading}
      aria-busy={loading || undefined}
      className={buttonClasses(variant, size, className)}
      {...rest}
    >
      {children}
    </button>
  );
});

/** Navigation styled as a button (avoids nesting <button> inside <a>). */
export function ButtonLink({ variant, size, className, children, ...rest }: LinkProps & { variant?: Variant; size?: Size }) {
  return (
    <Link className={buttonClasses(variant, size, className)} {...rest}>
      {children}
    </Link>
  );
}
