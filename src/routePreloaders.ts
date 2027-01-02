export const loadDashboard = () => import('./features/dashboard').then((m) => ({ default: m.Dashboard }));
export const loadSearchInterface = () => import('./features/search').then((m) => ({ default: m.SearchInterface }));
export const loadFileTree = () => import('./features/files/pages').then((m) => ({ default: m.FileTree }));
export const loadChatPage = () => import('./pages/ChatPage').then((m) => ({ default: m.ChatPage }));
export const loadIngestHub = () => import('./features/files/pages').then((m) => ({ default: m.IngestHub }));
export const loadJournalWorkspace = () => import('@/features/journal').then((m) => ({ default: m.JournalWorkspace }));
export const loadReferenceInbox = () => import('@/features/references').then((m) => ({ default: m.ReferenceInbox }));
export const loadExplorerPage = () => import('./features/explorer').then((m) => ({ default: m.ExplorerPage }));
export const loadLearningStudioPage = () => import('./features/learning').then((m) => ({ default: m.LearningStudioPage }));
export const loadReviewPage = () => import('./features/git-review').then((m) => ({ default: m.ReviewPage }));
export const loadMemoryWorkspace = () => import('./features/memory').then((m) => ({ default: m.MemoryWorkspace }));
export const loadComparePage = () => import('./features/compare').then((m) => ({ default: m.ComparePage }));
export const loadSettings = () => import('./features/settings').then((m) => ({ default: m.Settings }));

const ROUTE_PRELOADERS: Readonly<Record<string, () => Promise<unknown>>> = {
  home: loadDashboard,
  search: loadSearchInterface,
  files: loadFileTree,
  chat: loadChatPage,
  ingest: loadIngestHub,
  journals: loadJournalWorkspace,
  daily: loadJournalWorkspace,
  references: loadReferenceInbox,
  explorer: loadExplorerPage,
  studio: loadLearningStudioPage,
  review: loadReviewPage,
  memory: loadMemoryWorkspace,
  compare: loadComparePage,
  settings: loadSettings,
};

const preloadedRoutes = new Set<string>();

/**
 * Prefetch the lazy route chunk for `path` (e.g. `"/chat"`, `"/review?..."`).
 * Safe to call repeatedly from hover/focus handlers; each route is only
 * requested once unless a transient load failure occurs.
 */
export function preloadRoute(path: string): void {
  const segment = path.split(/[?#]/, 1)[0]?.split('/').filter(Boolean)[0] ?? 'journals';
  const key = segment === 'daily' ? 'journals' : segment;
  if (preloadedRoutes.has(key)) return;
  const loader = ROUTE_PRELOADERS[key];
  if (!loader) return;
  preloadedRoutes.add(key);
  void loader().catch(() => {
    preloadedRoutes.delete(key);
  });
}

/**
 * Prefetch the landing surface while the native bridge/shutdown handshake
 * settles so `<RouterProvider>` renders immediately instead of serializing a
 * lazy chunk download after the splash screen.
 */
export function preloadInitialRoute(): void {
  if (typeof window === 'undefined') return;
  preloadRoute(window.location.pathname);
}
