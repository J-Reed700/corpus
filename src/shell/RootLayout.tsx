import { lazy, Suspense, useCallback, useEffect, useMemo, useRef, useState } from 'react';

import { Pencil, PenLine } from 'lucide-react';
import { Outlet, useLocation } from 'react-router';

import { isMacOS } from '@/config/shortcuts';
import { useDeepResearchJobs } from '@/features/chat/shell';
import { useJournalSyntheses, useSynthesisPanel } from '@/features/journal/shell';
import { CommandPalette } from '@/features/palette';
import { useStopSpeechOnChange } from '@/features/speech';
import { useAppNavigate } from '@/hooks/app/useAppNavigate';
import { useKeyboardShortcuts } from '@/hooks/ui/useKeyboardShortcuts';
import type { PaletteCommand } from '@/shared/commands/paletteCommandsStore';
import { useRegisterPaletteCommands } from '@/shared/commands/useRegisterPaletteCommands';
import { useEditMode } from '@/shared/edits/editMode';
import { EditModeBar } from '@/shared/edits/EditModeBar';
import { useEditorStore } from '@/shared/edits/editorStore';
import { NEW_ITEM_EVENT } from '@/shared/navigation/newItemEvent';
import { useRestoreLockoutStore } from '@/shared/stores/restoreLockoutStore';
import { readClipboardText } from '@/utils/ui/clipboard';

import { RenameNotice } from './RenameNotice';

const ContentEditor = lazy(async () => ({
  default: (await import('@/shared/edits/ContentEditor')).ContentEditor,
}));

// Import leaf modules directly rather than the `file-edit` barrel so CodeMirror
// (`editingExtension`) never enters the cold-boot bundle.
const FileEditDialogs = lazy(async () => ({
  default: (await import('@/features/file-edit/components/FileEditDialogs')).FileEditDialogs,
}));
const WindowCloseGuard = lazy(async () => ({
  default: (await import('@/features/file-edit/components/WindowCloseGuard')).WindowCloseGuard,
}));

const QuickCaptureDialog = lazy(async () => ({
  default: (await import('@/features/journal/components/QuickCaptureDialog')).QuickCaptureDialog,
}));

const SynthesisProgress = lazy(async () => ({
  default: (await import('@/features/journal/synthesis/SynthesisProgress')).SynthesisProgress,
}));

/**
 * RootLayout — wraps every route. Owns the command palette, the quick-capture
 * sheet and the global keyboard shortcuts. The ⌘-number order here matches the
 * left rail.
 */
export function RootLayout() {
  const navigate = useAppNavigate();
  const location = useLocation();
  const toggleEditMode = useEditMode((state) => state.toggle);
  const editorOpen = useEditorStore((state) => state.current !== null);
  const [editorMounted, setEditorMounted] = useState(editorOpen);
  useEffect(() => {
    if (editorOpen) setEditorMounted(true);
  }, [editorOpen]);
  useStopSpeechOnChange(location.pathname);
  // Syntheses are jobs: one that finished while the app was closed shows too.
  const syntheses = useJournalSyntheses();
  const savedSynthesis = useSynthesisPanel(state => state.saved !== null);
  const hasSynthesis = savedSynthesis || (syntheses.data?.length ?? 0) > 0;
  const isDatabaseRestoredRestartRequired = useRestoreLockoutStore(
    (state) => state.isDatabaseRestoredRestartRequired,
  );
  const restoreFailed = useRestoreLockoutStore((state) => state.restoreFailed);
  const vaultError = useRestoreLockoutStore((state) => state.vaultError);
  const lockoutRef = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (!isDatabaseRestoredRestartRequired) return;

    lockoutRef.current?.focus();

    // Mark every sibling portal root on document.body (e.g. Radix Dialog/Popover
    // portals) inert so portaled UI outside <Outlet> cannot stay interactive.
    const modified = new Set<Element>();
    const markBodyChildrenInert = () => {
      for (const child of Array.from(document.body.children)) {
        if (lockoutRef.current && child.contains(lockoutRef.current)) continue;
        if (!child.hasAttribute('inert')) {
          child.setAttribute('inert', '');
          modified.add(child);
        }
      }
    };
    markBodyChildrenInert();

    const observer =
      typeof MutationObserver !== 'undefined'
        ? new MutationObserver(markBodyChildrenInert)
        : null;
    observer?.observe(document.body, { childList: true });

    // Capture-phase window listeners intercept before any window/document
    // keydown/keyup handlers (e.g. FlashcardSession, palette, reader Esc).
    const blockKeyEvent = (event: KeyboardEvent) => {
      if (event.key === 'Tab' || event.key === 'Escape') {
        event.preventDefault();
      }
      event.stopImmediatePropagation();
    };
    const keepFocusInLockout = (event: FocusEvent) => {
      const target = event.target;
      if (
        lockoutRef.current &&
        target instanceof Node &&
        !lockoutRef.current.contains(target)
      ) {
        lockoutRef.current.focus();
      }
    };

    window.addEventListener('keydown', blockKeyEvent, true);
    window.addEventListener('keyup', blockKeyEvent, true);
    document.addEventListener('focusin', keepFocusInLockout, true);

    return () => {
      observer?.disconnect();
      for (const child of modified) {
        child.removeAttribute('inert');
      }
      window.removeEventListener('keydown', blockKeyEvent, true);
      window.removeEventListener('keyup', blockKeyEvent, true);
      document.removeEventListener('focusin', keepFocusInLockout, true);
    };
  }, [isDatabaseRestoredRestartRequired]);
  useDeepResearchJobs();
  const [capture, setCapture] = useState<{ open: boolean; clipboard: string | null }>({
    open: false,
    clipboard: null,
  });

  const openCapture = useCallback(() => {
    setCapture({ open: true, clipboard: null });
    // The promise is created inside the key handler so the read still counts
    // as a user gesture; the hint fills in when it resolves.
    void readClipboardText().then((clipboard) =>
      setCapture((prev) => (prev.open ? { open: true, clipboard } : prev)),
    );
  }, []);

  const closeCapture = useCallback(() => setCapture({ open: false, clipboard: null }), []);

  const globalShortcuts = useMemo(
    () => [
      {
        id: 'global.new',
        keys: 'Mod+N',
        description: 'New conversation or entry',
        category: 'global' as const,
        handler: () => {
          const here = location.pathname;
          if (here.startsWith('/chat') || here.startsWith('/journals') || here.startsWith('/memory')) {
            window.dispatchEvent(new CustomEvent(NEW_ITEM_EVENT, { detail: { pathname: here } }));
            return;
          }
          if (here.startsWith('/studio')) {
            navigate('/studio?new=1');
            return;
          }
          if (here.startsWith('/files')) {
            navigate('/ingest?tab=files');
            return;
          }
          navigate('/chat?new=1');
        },
        global: true,
      },
      {
        id: 'navigation.back',
        keys: 'Mod+[',
        description: 'Back',
        category: 'navigation' as const,
        handler: (event?: KeyboardEvent) => {
          if (event?.defaultPrevented || location.pathname.startsWith('/explorer')) return;
          navigate(-1);
        },
      },
      {
        id: 'navigation.forward',
        keys: 'Mod+]',
        description: 'Forward',
        category: 'navigation' as const,
        handler: (event?: KeyboardEvent) => {
          if (event?.defaultPrevented || location.pathname.startsWith('/explorer')) return;
          navigate(1);
        },
      },
      { id: 'global.quickCapture', keys: 'Mod+Shift+N', description: 'Quick capture', category: 'global' as const, handler: openCapture, global: true },
      { id: 'global.settings', keys: 'Mod+,', description: 'Settings', category: 'global' as const, handler: () => navigate('/settings'), global: true },
      { id: 'navigation.home', keys: 'Mod+0', description: 'Home', category: 'navigation' as const, handler: () => navigate('/home'), global: true },
      { id: 'navigation.search', keys: 'Mod+1', description: 'Search', category: 'navigation' as const, handler: () => navigate('/search'), global: true },
      { id: 'navigation.library', keys: 'Mod+2', description: 'Library', category: 'navigation' as const, handler: () => navigate('/files'), global: true },
      { id: 'navigation.journal', keys: 'Mod+3', description: 'Journal', category: 'navigation' as const, handler: () => navigate('/journals'), global: true },
      { id: 'navigation.chat', keys: 'Mod+4', description: 'Chat', category: 'navigation' as const, handler: () => navigate('/chat'), global: true },
      { id: 'navigation.references', keys: 'Mod+5', description: 'References', category: 'navigation' as const, handler: () => navigate('/references'), global: true },
      { id: 'navigation.explorer', keys: 'Mod+6', description: 'Explorer', category: 'navigation' as const, handler: () => navigate('/explorer'), global: true },
      { id: 'navigation.studio', keys: 'Mod+7', description: 'Studio', category: 'navigation' as const, handler: () => navigate('/studio'), global: true },
      { id: 'navigation.review', keys: 'Mod+8', description: 'Review', category: 'navigation' as const, handler: () => navigate('/review'), global: true },
      { id: 'navigation.memory', keys: 'Mod+9', description: 'Memory', category: 'navigation' as const, handler: () => navigate('/memory'), global: true },
      { id: 'global.editMode', keys: 'Mod+Shift+E', description: 'Edit mode', category: 'global' as const, handler: toggleEditMode, global: true },
      { id: 'navigation.import', keys: 'Mod+I', description: 'Import', category: 'navigation' as const, handler: () => navigate('/ingest'), global: true },
    ],
    [location.pathname, navigate, openCapture, toggleEditMode],
  );

  useKeyboardShortcuts(globalShortcuts, { enabled: !isDatabaseRestoredRestartRequired });

  const modShift = isMacOS() ? '⌘⇧' : 'Ctrl+Shift+';
  const paletteCommands = useMemo<PaletteCommand[]>(
    () => [
      {
        id: 'vault.quickCapture',
        label: 'Quick capture',
        group: 'Vault',
        icon: PenLine,
        shortcut: `${modShift}N`,
        run: openCapture,
      },
      {
        id: 'learning.editMode',
        label: 'Edit mode',
        group: 'Learning',
        icon: Pencil,
        shortcut: `${modShift}E`,
        run: toggleEditMode,
      },
    ],
    [modShift, openCapture, toggleEditMode],
  );
  useRegisterPaletteCommands(paletteCommands);

  return (
    <>
      <div className="contents" inert={isDatabaseRestoredRestartRequired || undefined}>
        <Outlet />
        <EditModeBar />
        <RenameNotice />
        {(editorOpen || editorMounted) && (
          <Suspense fallback={null}>
            <ContentEditor />
          </Suspense>
        )}
        {hasSynthesis && (
          <Suspense fallback={null}>
            <SynthesisProgress />
          </Suspense>
        )}
      </div>
      {!isDatabaseRestoredRestartRequired && <CommandPalette />}
      {/* The file editor's questions (a file changed on disk, work about to be lost) are asked from anywhere, answered here;
          the window closing is one of them, so the guard goes where its question can be answered. */}
      {!isDatabaseRestoredRestartRequired && (
        <Suspense fallback={null}>
          <FileEditDialogs />
          <WindowCloseGuard />
        </Suspense>
      )}
      {capture.open && !isDatabaseRestoredRestartRequired && (
        <Suspense fallback={null}>
          <QuickCaptureDialog
            open={capture.open}
            clipboard={capture.clipboard}
            onClose={closeCapture}
            onOpenPage={(noteId) =>
              navigate(`/journals?${new URLSearchParams({ noteId }).toString()}`)
            }
          />
        </Suspense>
      )}
      {isDatabaseRestoredRestartRequired && (
        <div
          ref={lockoutRef}
          role="alertdialog"
          aria-modal="true"
          aria-labelledby="restore-lockout-title"
          aria-describedby="restore-lockout-desc"
          tabIndex={-1}
          onKeyDown={(e) => {
            if (e.key === 'Tab' || e.key === 'Escape') {
              e.preventDefault();
            }
          }}
          className="fixed inset-0 z-[var(--z-system,100)] flex items-center justify-center bg-overlay p-6 focus:outline-hidden"
        >
          <div className="w-full max-w-sm rounded-2xl border border-border-default bg-surface-overlay p-6 shadow-lg">
            <h2 id="restore-lockout-title" className="text-base font-medium text-text-primary">
              Restart required
            </h2>
            <p id="restore-lockout-desc" className="mt-2 text-sm text-text-secondary">
              {restoreFailed
                ? 'Restore failed after closing the library connection. Quit Sourcework and open it again to reconnect.'
                : vaultError
                  ? `The database was restored, but the vault folder was not. ${vaultError} Quit Sourcework and open it again to use the restored library.`
                  : 'Backup restored. Quit Sourcework and open it again to use the restored library.'}
            </p>
          </div>
        </div>
      )}
    </>
  );
}
