import { Navigate, Outlet, useLocation } from 'react-router-dom';
import { useAuth } from './AuthContext';
import { can, landingPath, type Capability } from './permissions';
import { LoadingState } from '../components/ui/States';

export const CHANGE_PASSWORD_PATH = '/account/password';

/** Where the login page sends the user back to after a session ends. */
export interface LoginRedirectState {
  from?: string;
}
export function RequireAuth() {
  const { user, ready } = useAuth();
  const loc = useLocation();
  if (!ready) return <LoadingState label="Checking your session…" className="min-h-dvh" />;
  if (!user) return <Navigate to="/login" replace state={{ from: loc.pathname + loc.search } satisfies LoginRedirectState} />;
  // Server flag after an admin creates the account or resets the password (brief §5.6).
  if (user.mustChangePassword && loc.pathname !== CHANGE_PASSWORD_PATH) return <Navigate to={CHANGE_PASSWORD_PATH} replace />;
  return <Outlet />;
}
export function RequireCap({ cap, children }: { cap: Capability | Capability[]; children: React.ReactNode }) {
  const { user } = useAuth();
  const caps = Array.isArray(cap) ? cap : [cap];
  if (!caps.some(c => can(user, c))) {
    return <div role="alert" className="rounded-xl border border-rule bg-surface p-6">
      <h1 className="text-xl font-semibold text-ink">You don't have access</h1>
      <p className="mt-2 text-muted">Your role does not have permission to open this page.</p>
    </div>;
  }
  return <>{children}</>;
}
export function HomeRedirect() {
  const { user } = useAuth();
  return <Navigate to={user ? landingPath(user) : '/login'} replace />;
}
