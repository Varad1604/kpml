import { Link } from 'react-router-dom';
import { useAutoRefresh } from '../dataman/DataManBits';
import { api } from '../../api';
import { listRecentVisits, WORK_WINDOW_DAYS } from '../../api/listAll';
import { useAsync } from '../../hooks/useAsync';
import { useAuth } from '../../auth/AuthContext';
import { accountDisplayName, can, roleLabel } from '../../auth/permissions';
import type { User, VisitCounts } from '../../domain/types';
import { isToday } from '../../lib/format';
import { cn } from '../../components/ui/cn';
import { followUpTests } from '../followup/FollowUpListPage';
import { homeCardsFor, waiting, type CountKey } from './homeCards';

async function loadCounts(user: User, need: Set<CountKey>): Promise<Partial<Record<CountKey, number>>> {
  const out: Partial<Record<CountKey, number>> = {};
  const jobs: Promise<void>[] = [];
  if (['today', 'needsTare', 'readyExit', 'grnPending', 'onPremises'].some((k) => need.has(k as CountKey)) && can(user, 'receiving.view')) {
    // Counted by the server over the trucks of the last few days — the same window as the
    // work lists. All of DataMan's history showed as thousands "waiting".
    const keep = (c: Pick<VisitCounts, 'today' | 'needsTare' | 'readyExit' | 'grnPending' | 'onPremises'>) => {
      out.today = c.today; out.needsTare = c.needsTare; out.readyExit = c.readyExit; out.grnPending = c.grnPending; out.onPremises = c.onPremises;
    };
    jobs.push((api.getVisitCounts ? api.getVisitCounts(WORK_WINDOW_DAYS) : listRecentVisits(api).then((r) => {
      const vs = r.data;
      return { today: vs.filter((v) => isToday(v.arrivedAt ?? v.createdAt)).length, needsTare: vs.filter(followUpTests.needs_tare).length,
        readyExit: vs.filter(followUpTests.ready_exit).length, grnPending: vs.filter(followUpTests.grn_pending).length, onPremises: vs.filter((v) => v.exitStatus === 'on_premises').length };
    })).then(keep));
  }
  if ((need.has('qcWaiting') || need.has('qcDecide')) && can(user, 'qc.queue.view')) {
    jobs.push(api.qcPage({page: 1, status: 'pending', sort: 'oldest'}).then(({counts}) => {
      out.qcWaiting = counts.pending ?? 0;
      out.qcDecide = counts.submitted ?? 0;
    }));
  }
  if (need.has('grnExceptions') && can(user, 'grn.exception.view') && api.listGrnQcExceptions) {
    jobs.push(api.listGrnQcExceptions(false).then((rows) => { out.grnExceptions = rows.length; }));
  }
  if (['docsPrep', 'docsSend', 'docsFix'].some((k) => need.has(k as CountKey)) && can(user, 'docs.prepare')) {
    jobs.push(api.listPackages('gate').then((ps) => {
      out.docsPrep = ps.filter((p) => p.status === 'draft').length; // F-28: same set as the card's tab
      out.docsSend = ps.filter((p) => p.status === 'ready_for_gate_check').length;
      out.docsFix = ps.filter((p) => p.status === 'correction_requested').length;
    }));
  }
  if ((need.has('hoCases') || need.has('erpPending')) && can(user, 'ho.inbox')) {
    jobs.push(api.listPackages('ho').then((ps) => {
      out.hoCases = ps.filter((p) => ['submitted_to_ho', 'resubmitted', 'under_ho_review', 'returned_to_ho'].includes(p.status)).length;
      out.erpPending = ps.filter((p) => p.erp.some((m) => m.status === 'pending')).length;
    }));
  }
  if (['acctNew', 'acctMine', 'acctHead', 'acctPost'].some((k) => need.has(k as CountKey)) && can(user, 'accounting.inbox')) {
    jobs.push(api.listPackages('accounting').then((ps) => {
      out.acctNew = ps.filter((p) => p.status === 'verified').length;
      out.acctMine = ps.filter((p) => p.status === 'with_accounting').length;
      out.acctHead = ps.filter((p) => p.status === 'with_head_accountant').length;
      out.acctPost = ps.filter((p) => p.status === 'accounting_approved').length;
    }));
  }
  if (need.has('activeUsers') && can(user, 'admin.users')) {
    jobs.push(api.listUsers().then((us) => { out.activeUsers = us.filter((u) => u.active).length; }));
  }
  // One failing source must not blank the whole screen: missing counts just show no badge.
  await Promise.allSettled(jobs);
  return out;
}

const hello = () => {
  const h = Number(new Intl.DateTimeFormat('en-GB', { timeZone: 'Asia/Kolkata', hour: 'numeric', hour12: false }).format(new Date()));
  return h < 12 ? 'Good morning' : h < 17 ? 'Good afternoon' : 'Good evening';
};

/** Role home: the jobs this person does, as large cards with live counts. */
export function HomePage() {
  const { user } = useAuth();
  const cards = user ? homeCardsFor(user) : { main: [], more: [] };
  const need = new Set(cards.main.map((c) => c.count).filter(Boolean) as CountKey[]);
  const counts = useAsync(() => (user ? loadCounts(user, need) : Promise.resolve({})), [user?.id]);
  useAutoRefresh(counts.reload);
  const c: Partial<Record<CountKey, number>> = counts.state.data ?? {};
  if (!user) return null;

  return (
    <div className="mx-auto max-w-5xl">
      <header className="mb-8">
        <p className="text-[17px] text-muted">{hello()}, {accountDisplayName(user)}</p>
        <h1 className="mt-1 text-[30px] font-semibold leading-tight tracking-[-0.01em] text-ink">What do you want to do?</h1>
        <p className="mt-1 text-[16px] text-muted">{user.roles.map((r) => roleLabel[r]).join(' · ')}</p>
      </header>

      <ul className={cn('grid gap-4', cards.main.length > 2 ? 'sm:grid-cols-2' : 'sm:grid-cols-2')}>
        {cards.main.map((card) => {
          const n = card.count ? c[card.count] : undefined;
          const Icon = card.icon;
          const hot = n !== undefined && n > 0 && card.countText === waiting;
          return (
            <li key={card.id}>
              <Link to={card.to} className="group flex h-full min-h-[132px] items-start gap-4 rounded-2xl border border-rule bg-surface p-5 shadow-sm transition hover:border-brand-600 hover:shadow-md focus-visible:outline-3 focus-visible:outline-offset-2 sm:p-6">
                <span className="flex size-14 shrink-0 items-center justify-center rounded-xl bg-brand-50 text-brand-700 group-hover:bg-brand-600 group-hover:text-white">
                  <Icon aria-hidden size={28} strokeWidth={1.75} />
                </span>
                <span className="flex min-w-0 flex-1 flex-col gap-1">
                  <span className="flex flex-wrap items-center justify-between gap-2">
                    <span className="text-[20px] font-semibold leading-snug text-ink">{card.title}</span>
                    {card.countText && (
                      <span aria-label={n === undefined ? (counts.state.status === 'loading' ? 'Loading count' : 'Count unavailable') : undefined}
                        className={cn('min-w-20 rounded-full px-3 py-1 text-center text-[15px] font-semibold tabular',
                          hot ? 'bg-brand-600 text-white' : 'bg-paper-deep text-ink-soft')}>
                        {n === undefined ? (counts.state.status === 'loading' ? '…' : '—') : card.countText(n)}
                      </span>
                    )}
                  </span>
                  <span className="text-[16px] text-muted">{card.desc}</span>
                </span>
              </Link>
            </li>
          );
        })}
      </ul>

      {cards.more.length > 0 && (
        <nav aria-label="More" className="mt-8 flex flex-wrap gap-3">
          {cards.more.map((m) => {
            const Icon = m.icon;
            return (
              <Link key={m.id} to={m.to} className="inline-flex min-h-12 items-center gap-2 rounded-lg border border-rule bg-surface px-4 text-[16px] font-medium text-ink hover:border-brand-600 hover:text-brand-700">
                <Icon aria-hidden size={20} strokeWidth={1.75} />{m.title}
              </Link>
            );
          })}
        </nav>
      )}
    </div>
  );
}
