import { useLocation } from 'react-router-dom';
import { navItems, primaryNavItems, isNavActive } from './nav';
import { cn } from '../ui/cn';

/** Render the phone/tablet tab bar from the flat nav menu. */
export function MobileNav() {
  const loc = useLocation();

  /** Max slots on the tab bar (Home is not a slot). */
  const maxSlots = 5;

  const visible = primaryNavItems(navItems, loc.pathname, maxSlots);

  return (
    <nav
      className="fixed bottom-0 left-0 right-0 bg-white border-t border-rule z-30 shadow-xl sm:hidden"
      aria-label="Primary navigation">
      <div className="max-w-[1216px] mx-auto px-2 h-14 flex items-center justify-center gap-1 sm:gap-2">
        {visible.map((item) => (
          <button
            key={item.to}
            type="button"
            className={cn(
              'flex-1 rounded-lg border border-rule border-neutral-line px-2 h-10 items-center justify-center text-[12px] font-medium text-ink hover:bg-neutral-50 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-brand-600',
              isNavActive(item, loc.pathname) && 'bg-brand-50 text-brand-700',
            )}
            aria-current={isNavActive(item, loc.pathname) ? 'page' : undefined}
            onClick={() => window.location.href = item.to}>
            {item.short ?? item.label}
          </button>
        ))}
      </div>
    </nav>
  );
}