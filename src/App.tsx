import { type ReactNode, useEffect } from 'react';

import { RouterProvider } from 'react-router/dom';

import { useIndexingProgressListener, useLibraryRefreshDuringImports } from '@/features/files/shell';
import { useCourseTurnEndListener } from '@/features/learning/shell';
import {
  FirstRunGate,
  useDownloadedModelsListener,
  useDownloadsListener,
  useModelWarmupListener,
} from '@/features/model/shell';

import { ToastContainer } from './components/Toast';
import { AppMark } from './components/ui/display/AppMark';
import { TooltipProvider } from './components/ui/primitives/tooltip';
import { useVaultConflictListener } from './features/vault/hooks/useVaultConflictListener';
import { useVaultFocusRescan } from './features/vault/hooks/useVaultFocusRescan';
import { useVaultImportListener } from './features/vault/hooks/useVaultImportListener';
import { useVaultWriteErrorListener } from './features/vault/hooks/useVaultWriteErrorListener';
import { useAppInitialization } from './hooks/app/useAppInitialization';
import { useApplyTheme } from './hooks/app/useApplyTheme';
import { useNativeShutdown } from './hooks/app/useNativeShutdown';
import { preloadInitialRoute, router } from './routes';
import { requestWindowReload } from './shared/runtime/reloadGuard';

/** Isolated leaf so theme/settings updates never re-render the App root. */
function AppThemeSync() {
  useApplyTheme();
  return null;
}

/**
 * Single-mount IPC listeners. Isolated in a leaf component so model/query
 * subscriptions never re-render the App root, and mounted exactly once so
 * every event is applied once.
 */
function AppEventListeners() {
  useDownloadsListener();
  useModelWarmupListener();
  useVaultWriteErrorListener();
  useVaultImportListener();
  useVaultConflictListener();
  useVaultFocusRescan();
  useDownloadedModelsListener();
  useCourseTurnEndListener();
  useIndexingProgressListener();
  useLibraryRefreshDuringImports();
  return null;
}

function App() {
  const initialization = useAppInitialization();
  const shutdown = useNativeShutdown();

  useEffect(() => {
    preloadInitialRoute?.();
  }, []);

  const startupError = initialization.status === 'error'
    ? initialization.error
    : (!shutdown.ready ? shutdown.error : null);

  let body: ReactNode;
  if (startupError === null && (initialization.status === 'pending' || !shutdown.ready)) {
    body = (
      <div className="matte-grain flex h-screen items-center justify-center bg-bg">
        <div className="flex items-center gap-2.5 text-text-tertiary">
          <span className="flex h-7 w-7 items-center justify-center rounded-lg bg-accent-muted ring-1 ring-inset ring-accent/20">
            <AppMark className="h-4 w-4 text-accent" />
          </span>
          <span className="editorial-display font-serif text-lg font-medium tracking-[-0.015em]">Sourcework</span>
        </div>
      </div>
    );
  } else if (startupError !== null) {
    body = (
      <div className="flex h-screen items-center justify-center bg-bg">
        <div className="max-w-sm px-6 text-center">
          <p className="font-serif text-lg font-semibold text-text-primary">Sourcework couldn't start.</p>
          <p className="mt-2 text-sm text-text-secondary">{startupError}</p>
          <button
            type="button"
            onClick={() => void requestWindowReload()}
            className="mt-5 inline-flex h-8 items-center rounded-md border border-border-default bg-surface px-3 text-sm font-medium text-text-primary transition-colors duration-fast hover:bg-surface-raised"
          >
            Try again
          </button>
        </div>
      </div>
    );
  } else {
    body = (
      <TooltipProvider delayDuration={300} skipDelayDuration={300}>
        <div inert={shutdown.isQuitting || undefined}>
          <AppContent />
        </div>
        {shutdown.isQuitting && (
          <div role="status" className="fixed inset-0 z-[var(--z-system)] flex flex-col items-center justify-center gap-4 bg-bg/90 text-text-primary">
            <span>Saving your work before quitting…</span>
            {shutdown.canCancelQuit && <button type="button" onClick={() => void shutdown.cancelQuit()} className="rounded-md border border-border-default bg-surface px-4 py-2 text-sm focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-ring">
              Keep working
            </button>}
          </div>
        )}
        {shutdown.error && (
          <div role="alert" className="fixed bottom-4 left-1/2 z-[var(--z-system)] max-w-lg -translate-x-1/2 rounded-lg border border-border-default bg-surface px-5 py-4 text-sm text-text-primary shadow-lg">
            {shutdown.error}
          </div>
        )}
        {/* Mounted after initialization, so the first-run check still runs
            once the database bridge has answered. */}
        <FirstRunGate />
      </TooltipProvider>
    );
  }

  return (
    <>
      <AppThemeSync />
      <AppEventListeners />
      {body}
    </>
  );
}

function AppContent() {
  return (
    <>
      <RouterProvider router={router} />
      <ToastContainer />
    </>
  );
}

export default App;
