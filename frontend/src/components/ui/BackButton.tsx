import type { MouseEvent } from 'react';
import { Link, useLocation, useNavigate } from 'react-router-dom';
import { useAuth } from '../../auth/AuthContext';
import { L, biText } from '../../lib/i18n';
import { backTarget, hasInAppHistory } from './backTarget';
import { cn } from './cn';

/**
 * The one shared "← Back" control (v0.8.1). Steps back in the app history so the list keeps
 * its tab, filter and search (they live in the URL); with no history it goes to `fallback`,
 * or to the signed-in role's list page. Rendered by PageHeader, top-left next to the title.
 */
export function BackButton({ fallback, className }: { fallback?: string; className?: string }) {
  const { user } = useAuth();
  const location = useLocation();
  const navigate = useNavigate();
  const target = backTarget({ hasHistory: hasInAppHistory(location.key), fallback, user, pathname: location.pathname });
  const href = target === -1 ? (fallback ?? '/home') : target;
  const onClick = (e: MouseEvent<HTMLAnchorElement>) => {
    if (e.defaultPrevented || e.button !== 0 || e.metaKey || e.ctrlKey || e.shiftKey || e.altKey) return;
    // Re-check at click time: history may have changed since render.
    const now = backTarget({ hasHistory: hasInAppHistory(location.key), fallback, user, pathname: location.pathname });
    e.preventDefault();
    if (now === -1) navigate(-1); else navigate(now);
  };
  return (
    <Link to={href} onClick={onClick} aria-label={biText(L.back)} data-testid="back-button"
      className={cn('act inline-flex min-h-10 shrink-0 items-center whitespace-nowrap text-[15px] sm:min-h-0', className)}>
      <span aria-hidden className="mr-1">←</span>{L.back.en}<span lang="mr" className="ml-1.5 font-normal text-muted">/ {L.back.mr}</span>
    </Link>
  );
}
