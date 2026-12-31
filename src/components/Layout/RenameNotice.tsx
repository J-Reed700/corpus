import { useState } from 'react';

import { Info } from 'lucide-react';

import { dismissRenameNotice, shouldShowRenameNotice } from './renamedFromLattice';

/** Told once to people who used the app as Lattice: what became of their library, and how to remove the old app. */
export function RenameNotice() {
  const [open, setOpen] = useState(shouldShowRenameNotice);
  if (!open) return null;

  const isWindows = document.documentElement.dataset.platform === 'windows';
  const dismiss = () => {
    dismissRenameNotice();
    setOpen(false);
  };

  return (
    <section
      aria-labelledby="rename-notice-title"
      className="fixed bottom-4 right-4 z-40 w-[360px] max-w-[calc(100vw-2rem)] rounded-xl border border-border-default bg-surface-overlay p-4 shadow-lg"
    >
      <div className="flex items-start gap-2.5">
        <Info className="mt-0.5 h-4 w-4 shrink-0 text-accent" strokeWidth={1.75} aria-hidden="true" />
        <div className="min-w-0 space-y-2 text-sm leading-snug text-text-secondary">
          <h2 id="rename-notice-title" className="font-medium text-text-primary">
            Lattice is now Sourcework
          </h2>
          <p>It’s the same app with a new name. Your library, settings and chats came with you.</p>
          <p>
            Check that everything is here, then remove the old Lattice app if you still have it.{' '}
            {isWindows ? (
              <strong className="font-medium text-text-primary">
                When you uninstall Lattice, leave “Delete the application data” unticked, or you could erase your library.
              </strong>
            ) : (
              'Remove only the app, not its data folders.'
            )}
          </p>
          <button
            type="button"
            onClick={dismiss}
            className="inline-flex h-8 items-center rounded-md border border-border-default bg-surface px-3 text-sm font-medium text-text-primary transition-colors duration-fast hover:bg-surface-raised focus-visible:outline-hidden focus-visible:ring-2 focus-visible:ring-ring"
          >
            Got it
          </button>
        </div>
      </div>
    </section>
  );
}
