import { lazy, Suspense, type ComponentType, type ReactNode } from 'react';

import { createBrowserRouter, Navigate } from 'react-router';

import { registerAppNavigator } from '@/shared/navigation/appNavigator';

import {
  ExplorerSectionErrorBoundary,
  FilesSectionErrorBoundary,
  QASectionErrorBoundary,
  ReviewSectionErrorBoundary,
  SearchSectionErrorBoundary,
  SectionErrorBoundary,
  SettingsSectionErrorBoundary,
  StudioSectionErrorBoundary,
} from './components/ErrorBoundary';
import { Layout } from './components/Layout';
import { RootLayout } from './components/Layout/RootLayout';
import {
  loadChatPage,
  loadComparePage,
  loadDashboard,
  loadExplorerPage,
  loadFileTree,
  loadIngestHub,
  loadJournalWorkspace,
  loadLearningStudioPage,
  loadMemoryWorkspace,
  loadReferenceInbox,
  loadReviewPage,
  loadSearchInterface,
  loadSettings,
} from './routePreloaders';

export { preloadInitialRoute, preloadRoute } from './routePreloaders';

// Lazy-load every surface so the boot bundle stays small.
const Dashboard = lazy(loadDashboard);
const SearchInterface = lazy(loadSearchInterface);
const FileTree = lazy(loadFileTree);
const ChatPage = lazy(loadChatPage);
const IngestHub = lazy(loadIngestHub);
const JournalWorkspace = lazy(loadJournalWorkspace);
const ReferenceInbox = lazy(loadReferenceInbox);
const ExplorerPage = lazy(loadExplorerPage);
const LearningStudioPage = lazy(loadLearningStudioPage);
const ReviewPage = lazy(loadReviewPage);
const MemoryWorkspace = lazy(loadMemoryWorkspace);
const ComparePage = lazy(loadComparePage);
const Settings = lazy(loadSettings);

const PageLoading = () => (
  // Held back 200 ms: a page's chunk is on disk and usually beats it, and a
  // word that flashes past reads as a glitch.
  <div role="status" className="flex h-full items-center justify-center">
    <p className="animate-in fade-in-0 fill-mode-backwards delay-200 duration-150 text-sm text-text-muted">Loading…</p>
  </div>
);

interface PageProps {
  id: string;
  sectionName?: string;
  boundary?: ComponentType<{ children: ReactNode }>;
  children: ReactNode;
}

function Page({ id, sectionName, boundary: Boundary, children }: PageProps) {
  const content = <Suspense fallback={<PageLoading />}>{children}</Suspense>;
  return (
    <div key={id} className="route-enter h-full min-h-0">
      {Boundary ? (
        <Boundary>{content}</Boundary>
      ) : (
        <SectionErrorBoundary sectionName={sectionName ?? id}>{content}</SectionErrorBoundary>
      )}
    </div>
  );
}

export const router = createBrowserRouter([
  {
    path: '/',
    element: <RootLayout />,
    children: [
      {
        path: '/',
        element: <Layout />,
        children: [
          // The journal is the landing surface; Home stays reachable at /home.
          { index: true, element: <Navigate to="/journals" replace /> },
          { path: 'home', element: <Page id="home" sectionName="Home"><Dashboard /></Page> },
          {
            path: 'search',
            element: <Page id="search" boundary={SearchSectionErrorBoundary}><SearchInterface /></Page>,
          },
          {
            path: 'files',
            element: <Page id="files" boundary={FilesSectionErrorBoundary}><FileTree /></Page>,
          },
          { path: 'chat', element: <Page id="chat" boundary={QASectionErrorBoundary}><ChatPage /></Page> },
          { path: 'ingest', element: <Page id="ingest" sectionName="Import"><IngestHub /></Page> },
          { path: 'journals', element: <Page id="journals" sectionName="Journal"><JournalWorkspace /></Page> },
          { path: 'daily', element: <Navigate to="/journals" replace /> },
          { path: 'references', element: <Page id="references" sectionName="References"><ReferenceInbox /></Page> },
          {
            path: 'explorer',
            element: <Page id="explorer" boundary={ExplorerSectionErrorBoundary}><ExplorerPage /></Page>,
          },
          { path: 'studio', element: <Page id="studio" boundary={StudioSectionErrorBoundary}><LearningStudioPage /></Page> },
          { path: 'review', element: <Page id="review" boundary={ReviewSectionErrorBoundary}><ReviewPage /></Page> },
          { path: 'memory', element: <Page id="memory" sectionName="Memory"><MemoryWorkspace /></Page> },
          { path: 'compare', element: <Page id="compare" sectionName="Compare"><ComparePage /></Page> },
          {
            path: 'settings',
            element: <Page id="settings" boundary={SettingsSectionErrorBoundary}><Settings /></Page>,
          },
        ],
      },
    ],
  },
]);

registerAppNavigator((to) => router.navigate(to));
