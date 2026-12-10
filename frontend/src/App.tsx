import { createHashRouter, RouterProvider } from 'react-router-dom';
import { AuthProvider } from './auth/AuthContext';
import { HomeRedirect, RequireAuth, RequireCap } from './auth/guards';
import { AppShell } from './components/layout/AppShell';
import { LoginPage } from './features/auth/LoginPage';
import { GateDashboardPage } from './features/gate/GateDashboardPage';
import { ReceivingRegisterPage } from './features/receiving/ReceivingRegisterPage';
import { NewReceivingPage } from './features/receiving/NewReceivingPage';
import { VisitDetailPage } from './features/receiving/VisitDetailPage';
import { CorrectVisitPage } from './features/receiving/CorrectVisitPage';
import { QcQueuePage } from './features/qc/QcQueuePage';
import { QcInspectionPage } from './features/qc/QcInspectionPage';
import { FollowUpListPage } from './features/followup/FollowUpListPage';
import { FollowUpPage } from './features/followup/FollowUpPage';
import { OverviewPage } from './features/overview/OverviewPage';
import { MasterPage } from './features/admin/MasterPage';
import { UsersPage } from './features/admin/UsersPage';
import { ChangePasswordPage } from './features/account/ChangePasswordPage';
import { NewPackagePage, PackagePage, PackagesPage } from './features/documents/DocumentPages';
import { ErpMilestonesPage, HoInboxPage, HoReviewPage } from './features/ho/HoPages';
import { AccountingPackagePage, AccountingQueuePage } from './features/accounting/AccountingPages';
import { HomePage } from './features/home/HomePage';
import { NotFound } from './features/placeholders/NotFound';
import { GrnQcExceptionsPage } from './features/receiving/GrnQcExceptionsPage';
import { GrnApprovalsPage } from './features/approvals/GrnApprovalsPage';
import { PlateOverrideApprovalsPage } from './features/approvals/PlateOverrideApprovalsPage';

/**
 * Hash routing keeps the prototype hostable as static files without server rewrites.
 * Switch to createBrowserRouter when deployed behind a server that rewrites to index.html.
 */
export const routes = [
  { path: '/login', element: <LoginPage /> },
  {
    element: <RequireAuth />,
    children: [{
      element: <AppShell />,
      children: [
        { index: true, element: <HomeRedirect /> },
        { path: 'home', element: <HomePage /> },
        { path: 'gate', element: <RequireCap cap="receiving.create"><GateDashboardPage /></RequireCap> },
        { path: 'gate/follow-up', element: <RequireCap cap="gate.followup"><FollowUpListPage /></RequireCap> },
        { path: 'gate/follow-up/:id', element: <RequireCap cap="gate.followup"><FollowUpPage /></RequireCap> },
        { path: 'approvals/grn-replacements', element: <RequireCap cap="erp.plant_head_approval"><GrnApprovalsPage /></RequireCap> },
        { path: 'approvals/plate-overrides', element: <RequireCap cap="plate.override.view"><PlateOverrideApprovalsPage /></RequireCap> },
        { path: 'receiving/grn-qc-exceptions', element: <RequireCap cap="grn.exception.view"><GrnQcExceptionsPage /></RequireCap> },
        { path: 'receiving', element: <RequireCap cap="receiving.view"><ReceivingRegisterPage /></RequireCap> },
        { path: 'receiving/new', element: <RequireCap cap="receiving.create"><NewReceivingPage /></RequireCap> },
        { path: 'receiving/:id', element: <RequireCap cap="receiving.view"><VisitDetailPage /></RequireCap> },
        { path: 'receiving/:id/correct', element: <RequireCap cap="receiving.edit"><CorrectVisitPage /></RequireCap> },
        { path: 'qc', element: <RequireCap cap={['qc.measure', 'qc.decide']}><QcQueuePage /></RequireCap> },
        { path: 'qc/inspect/:visitId', element: <RequireCap cap={['qc.measure', 'qc.decide']}><QcInspectionPage /></RequireCap> },
        { path: 'overview', element: <RequireCap cap="overview.view"><OverviewPage /></RequireCap> },
        { path: 'reports/overview', element: <RequireCap cap="overview.view"><OverviewPage /></RequireCap> },
        { path: 'account/password', element: <ChangePasswordPage /> },
        { path: 'admin/master', element: <RequireCap cap="admin.users"><MasterPage /></RequireCap> },
        { path: 'admin/users', element: <RequireCap cap="admin.users"><UsersPage /></RequireCap> },
        { path: 'documents', element: <RequireCap cap="docs.prepare"><PackagesPage /></RequireCap> },
        { path: 'documents/new', element: <RequireCap cap="docs.prepare"><NewPackagePage /></RequireCap> },
        { path: 'documents/:id', element: <RequireCap cap="docs.prepare"><PackagePage /></RequireCap> },
        { path: 'head-office', element: <RequireCap cap="ho.inbox"><HoInboxPage /></RequireCap> },
        { path: 'head-office/:id', element: <RequireCap cap="ho.inbox"><HoReviewPage /></RequireCap> },
        { path: 'erp-milestones', element: <RequireCap cap="ho.inbox"><ErpMilestonesPage /></RequireCap> },
        { path: 'accounting', element: <RequireCap cap="accounting.inbox"><AccountingQueuePage /></RequireCap> },
        { path: 'accounting/:id', element: <RequireCap cap="accounting.inbox"><AccountingPackagePage /></RequireCap> },
        { path: '*', element: <NotFound /> },
      ],
    }],
  },
];
const router = createHashRouter(routes);

export default function App() {
  return (
    <AuthProvider>
      <RouterProvider router={router} />
    </AuthProvider>
  );
}
