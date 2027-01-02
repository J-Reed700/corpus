import { lazy, Suspense, useEffect, useState, type ReactNode } from 'react';

import {
  Bookmark,
  BookOpenCheck,
  Brain,
  ChevronLeft,
  ChevronRight,
  CircleHelp,
  Command,
  FileCheck2,
  FilePlus2,
  FolderTree,
  Home,
  LibraryBig,
  MessageCircle,
  NotebookPen,
  PanelLeftClose,
  PanelLeftOpen,
  Search,
  Settings,
} from 'lucide-react';
import { Outlet, useLocation } from 'react-router';

import { AppMark } from '@/components/ui/display/AppMark';
import { Tooltip, TooltipContent, TooltipTrigger } from '@/components/ui/primitives/tooltip';
import { isMacOS } from '@/config/shortcuts';
import { IndexingStatusRail } from '@/features/files/shell';
import { Iris, useIrisStore } from '@/features/iris';
import { DownloadsDrawerOnDemand, HeaderDownloadsIndicator, RailEnginePill } from '@/features/model/shell';
import { useAppNavigate } from '@/hooks/app/useAppNavigate';
import { cn } from '@/lib/dom/utils';
import { preloadRoute } from '@/routePreloaders';
import { OPEN_PALETTE_EVENT } from '@/shared/commands/openPaletteEvent';
import { useLocalStorageFlag } from '@/shared/hooks/useLocalStorageFlag';
import { handleAsyncEvent } from '@/utils/ui/promiseHandlers';

import { RailSpacesSection } from './RailSpacesSection';
import { useRailHighlight } from './useRailHighlight';

const KeyboardShortcutsModal = lazy(async () => ({
  default: (await import('@/features/palette/shortcuts')).KeyboardShortcutsModal,
}));

/**
 * Layout — labeled navigation by default, or compact icon rail when collapsed.
 *
 * The rail lists the app's surfaces in the same order as their Mod-number
 * shortcuts so the two never disagree. Desktop only: the Tauri window has an
 * 800px minimum width, so there is no mobile breakpoint to serve.
 */

const COMPACT_KEY = 'layout.railCompact';

type View = 'home' | 'search' | 'files' | 'journals' | 'chat' | 'references' | 'explorer' | 'studio' | 'review' | 'memory' | 'ingest' | 'settings';

interface NavItem {
  view: View;
  label: string;
  keyCap: string;
  icon: ReactNode;
}

const ICON_CLASS = 'h-4 w-4 shrink-0';
const STROKE = 1.6;

const WORKSPACE_NAV: NavItem[] = [
  { view: 'home', label: 'Home', keyCap: '0', icon: <Home className={ICON_CLASS} strokeWidth={STROKE} /> },
  { view: 'search', label: 'Search', keyCap: '1', icon: <Search className={ICON_CLASS} strokeWidth={STROKE} /> },
  { view: 'files', label: 'Library', keyCap: '2', icon: <LibraryBig className={ICON_CLASS} strokeWidth={STROKE} /> },
  { view: 'journals', label: 'Journal', keyCap: '3', icon: <NotebookPen className={ICON_CLASS} strokeWidth={STROKE} /> },
  { view: 'chat', label: 'Chat', keyCap: '4', icon: <MessageCircle className={ICON_CLASS} strokeWidth={STROKE} /> },
];

const KNOWLEDGE_NAV: NavItem[] = [
  { view: 'references', label: 'References', keyCap: '5', icon: <Bookmark className={ICON_CLASS} strokeWidth={STROKE} /> },
  { view: 'explorer', label: 'Explorer', keyCap: '6', icon: <FolderTree className={ICON_CLASS} strokeWidth={STROKE} /> },
  { view: 'studio', label: 'Studio', keyCap: '7', icon: <BookOpenCheck className={ICON_CLASS} strokeWidth={STROKE} /> },
  { view: 'review', label: 'Review', keyCap: '8', icon: <FileCheck2 className={ICON_CLASS} strokeWidth={STROKE} /> },
  { view: 'memory', label: 'Memory', keyCap: '9', icon: <Brain className={ICON_CLASS} strokeWidth={STROKE} /> },
];

const IMPORT_NAV: NavItem = {
  view: 'ingest',
  label: 'Import',
  keyCap: 'I',
  icon: <FilePlus2 className={ICON_CLASS} strokeWidth={STROKE} />,
};

const SETTINGS_NAV: NavItem = {
  view: 'settings',
  label: 'Settings',
  keyCap: ',',
  icon: <Settings className={ICON_CLASS} strokeWidth={STROKE} />,
};

function resolveActiveView(pathname: string): View {
  const first = pathname.split('/').filter(Boolean)[0] ?? 'home';
  if (first === 'daily') return 'journals';
  return (first as View) || 'home';
}

interface NavButtonProps {
  item: NavItem;
  mod: string;
  isActive: boolean;
  onClick: () => void;
  /** Kept to the icon rail when collapsed. */
  compact: boolean;
}

function NavButton({ item, mod, isActive, onClick, compact }: NavButtonProps) {
  const shortcut = `${mod}${item.keyCap}`;
  const preload = () => preloadRoute(`/${item.view}`);
  return (
    <Tooltip delayDuration={500}>
      <TooltipTrigger asChild>
        <button
          type="button"
          onClick={onClick}
          onPointerEnter={preload}
          onFocus={preload}
          aria-label={item.label}
          aria-current={isActive ? 'page' : undefined}
          className={cn(
            'group relative flex h-8 w-full shrink-0 items-center gap-2.5 rounded-lg px-2.5 transition-colors duration-fast',
            compact ? 'justify-center' : 'justify-start',
            'focus-visible:outline-hidden focus-visible:ring-2 focus-visible:ring-ring',
            isActive ? 'text-text-primary' : 'text-text-tertiary hover:text-text-primary',
          )}
        >
          {!isActive && <span aria-hidden="true" className="row-hover absolute inset-0 rounded-lg" />}
          <span className={cn('relative flex', isActive && 'text-accent')}>{item.icon}</span>
          {!compact ? (
            <>
              <span className={cn('relative text-ui', isActive && 'font-semibold')}>{item.label}</span>
              <kbd aria-hidden="true" className="relative ml-auto font-sans text-xxs tabular-nums text-text-muted opacity-0 transition-opacity duration-fast group-hover:opacity-100 group-focus-visible:opacity-100">
                {shortcut}
              </kbd>
            </>
          ) : null}
        </button>
      </TooltipTrigger>
      {compact ? (
        <TooltipContent side="right" sideOffset={10}>
          <span className="flex items-center gap-2">
            <span>{item.label}</span>
            <kbd className="kbd">{shortcut}</kbd>
          </span>
        </TooltipContent>
      ) : null}
    </Tooltip>
  );
}

export function Layout() {
  const navigate = useAppNavigate();
  const location = useLocation();
  const activeView = resolveActiveView(location.pathname);
  const irisEnabled = useIrisStore((state) => state.enabled);

  const isMac = isMacOS();
  const mod = isMac ? '⌘' : 'Ctrl+';

  const go = (view: View) => navigate(`/${view}`);
  const [compact, setCompact] = useLocalStorageFlag(COMPACT_KEY);
  const [shortcutsOpen, setShortcutsOpen] = useState(false);
  const { navRef, scrollRef, footerRef, pill } = useRailHighlight(activeView, compact);
  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.defaultPrevented || event.metaKey || event.ctrlKey || event.altKey) return;
      if (event.key !== '?') return;
      const target = event.target;
      if (
        target instanceof Element &&
        target.closest('input, textarea, select, [contenteditable="true"], [contenteditable=""], [role="dialog"], [role="alertdialog"]')
      ) {
        return;
      }
      event.preventDefault();
      setShortcutsOpen((open) => !open);
    };
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, []);

  // On macOS, 76px clears the native traffic lights (x:18 + 52px = 70px).
  const compactWidth = isMac ? 'w-[76px]' : 'w-[60px]';

  return (
    <div data-tauri-drag-region className="rail-shell matte-grain flex h-screen min-h-0">
      {/* The rail is window chrome: dim, quiet, and draggable where it is empty. */}
      <aside
        data-tauri-drag-region
        className={cn(
          'rail-chrome flex shrink-0 flex-col pb-2.5 pt-[calc(var(--titlebar-inset)+12px)]',
          compact ? `${compactWidth} px-2` : 'w-[212px] px-2.5',
        )}
      >
        <div
          data-tauri-drag-region
          className={cn('mb-3 flex h-8 items-center gap-2', compact ? 'justify-center' : 'justify-between px-2')}
        >
          <div data-tauri-drag-region className="flex min-w-0 items-center gap-2.5" aria-label="Sourcework">
            <span className="pointer-events-none flex h-[26px] w-[26px] shrink-0 items-center justify-center rounded-[7px] bg-accent-muted shadow-control ring-1 ring-inset ring-accent/20">
              <AppMark className="h-4 w-4 text-accent" />
            </span>
            {!compact ? (
              <span className="pointer-events-none truncate font-sans text-md font-semibold tracking-[-0.025em] text-text-primary">
                Sourcework
              </span>
            ) : null}
          </div>

          {!compact ? (
            <div className="flex shrink-0 items-center gap-0.5">
              <Tooltip delayDuration={500}>
                <TooltipTrigger asChild>
                  <button
                    type="button"
                    onClick={() => navigate(-1)}
                    aria-label="Back"
                    className="inline-flex h-6 w-6 items-center justify-center rounded-md text-text-muted transition-colors duration-fast hover:bg-[hsl(var(--text-primary)/0.06)] hover:text-text-primary focus-visible:outline-hidden focus-visible:ring-2 focus-visible:ring-ring"
                  >
                    <ChevronLeft className="h-3.5 w-3.5" strokeWidth={1.75} />
                  </button>
                </TooltipTrigger>
                <TooltipContent side="bottom" sideOffset={6}>
                  <span className="flex items-center gap-1.5">
                    <span>Back</span>
                    <kbd className="kbd">{mod}[</kbd>
                  </span>
                </TooltipContent>
              </Tooltip>
              <Tooltip delayDuration={500}>
                <TooltipTrigger asChild>
                  <button
                    type="button"
                    onClick={() => navigate(1)}
                    aria-label="Forward"
                    className="inline-flex h-6 w-6 items-center justify-center rounded-md text-text-muted transition-colors duration-fast hover:bg-[hsl(var(--text-primary)/0.06)] hover:text-text-primary focus-visible:outline-hidden focus-visible:ring-2 focus-visible:ring-ring"
                  >
                    <ChevronRight className="h-3.5 w-3.5" strokeWidth={1.75} />
                  </button>
                </TooltipTrigger>
                <TooltipContent side="bottom" sideOffset={6}>
                  <span className="flex items-center gap-1.5">
                    <span>Forward</span>
                    <kbd className="kbd">{mod}]</kbd>
                  </span>
                </TooltipContent>
              </Tooltip>
            </div>
          ) : null}
        </div>

        <button
          type="button"
          onClick={() => window.dispatchEvent(new Event(OPEN_PALETTE_EVENT))}
          aria-label="Search and commands"
          className={cn(
            'pressable mb-3 flex h-8 w-full items-center gap-2 rounded-lg border border-border-subtle bg-surface px-2.5 text-text-tertiary shadow-control transition-[background-color,border-color,color,box-shadow,scale] duration-fast hover:border-border-default hover:text-text-primary focus-visible:outline-hidden focus-visible:ring-2 focus-visible:ring-ring',
            compact ? 'justify-center' : 'justify-start',
          )}
        >
          {compact ? (
            <Command className="h-3.5 w-3.5 shrink-0" strokeWidth={STROKE} />
          ) : (
            <>
              <Search className="h-3.5 w-3.5 shrink-0" strokeWidth={STROKE} />
              <span className="text-ui">Find anything</span>
              <kbd className="kbd ml-auto inline-flex">{mod}K</kbd>
            </>
          )}
        </button>

        <nav ref={navRef} aria-label="Main navigation" className="relative flex min-h-0 flex-1 flex-col">
          {/* One pill, shared by every item: it slides to the route you pick without framer-motion. */}
          <span
            aria-hidden="true"
            data-testid="rail-active-pill"
            className={cn(
              'pointer-events-none absolute left-0 top-0 z-0 rounded-lg bg-surface shadow-sm ring-1 ring-border-subtle dark:bg-surface-overlay',
              pill ? 'opacity-100' : 'opacity-0',
              pill?.animate && 'transition-[transform,height] duration-fast ease-out motion-reduce:transition-none',
            )}
            style={
              pill
                ? {
                    left: `${pill.x}px`,
                    width: `${pill.width}px`,
                    height: `${pill.height}px`,
                    transform: `translateY(${pill.y}px)`,
                  }
                : undefined
            }
          />
          <div ref={scrollRef} className="rail-scroll-mask relative z-[1] flex min-h-0 flex-1 flex-col overflow-y-auto pt-1">
            <div className="flex w-full flex-col gap-px">
              {!compact ? (
                <div
                  aria-hidden="true"
                  className="px-2.5 pb-1 text-xxs font-medium uppercase tracking-[0.07em] text-text-muted"
                >
                  Workspace
                </div>
              ) : null}
              {WORKSPACE_NAV.map((item) => (
                <NavButton key={item.view} item={item} mod={mod} isActive={activeView === item.view} onClick={handleAsyncEvent(() => go(item.view))} compact={compact} />
              ))}
            </div>

            <div className="mx-2 my-2 h-px shrink-0 bg-border-subtle" aria-hidden="true" />

            <div className="flex w-full flex-col gap-px">
              {!compact ? (
                <div
                  aria-hidden="true"
                  className="px-2.5 pb-1 text-xxs font-medium uppercase tracking-[0.07em] text-text-muted"
                >
                  Knowledge &amp; Code
                </div>
              ) : null}
              {KNOWLEDGE_NAV.map((item) => (
                <NavButton key={item.view} item={item} mod={mod} isActive={activeView === item.view} onClick={handleAsyncEvent(() => go(item.view))} compact={compact} />
              ))}
            </div>

            <div className="mx-2 my-2 h-px shrink-0 bg-border-subtle" aria-hidden="true" />

            <NavButton item={IMPORT_NAV} mod={mod} isActive={activeView === IMPORT_NAV.view} onClick={handleAsyncEvent(() => go(IMPORT_NAV.view))} compact={compact} />

            <div className="mx-2 my-2 h-px shrink-0 bg-border-subtle" aria-hidden="true" />

            <RailSpacesSection compact={compact} isOnChat={activeView === 'chat'} />

            <div data-tauri-drag-region className="min-h-4 flex-1" />
          </div>

          <div ref={footerRef} className="relative z-[1] flex w-full shrink-0 flex-col items-center gap-px border-t border-border-subtle pt-2">
            <RailEnginePill compact={compact} />
            <Iris compact={compact} />
            {/* When Iris is enabled, she consolidates indexing and download status in one place. */}
            {!irisEnabled ? (
              <>
                <IndexingStatusRail compact={compact} />
                <HeaderDownloadsIndicator compact={compact} />
              </>
            ) : null}
            <Tooltip delayDuration={500}>
              <TooltipTrigger asChild>
                <button
                  type="button"
                  onClick={() => setShortcutsOpen(true)}
                  aria-label="Keyboard shortcuts"
                  className={cn(
                    'group relative flex h-8 w-full shrink-0 items-center gap-2.5 rounded-lg px-2.5 text-text-tertiary transition-colors duration-fast hover:text-text-primary',
                    compact ? 'justify-center' : 'justify-start',
                    'focus-visible:outline-hidden focus-visible:ring-2 focus-visible:ring-ring',
                  )}
                >
                  <span aria-hidden="true" className="row-hover absolute inset-0 rounded-lg" />
                  <span className="relative flex">
                    <CircleHelp className={ICON_CLASS} strokeWidth={STROKE} />
                  </span>
                  {!compact ? (
                    <>
                      <span className="relative text-ui">Shortcuts</span>
                      <kbd
                        aria-hidden="true"
                        className="relative ml-auto font-sans text-xxs tabular-nums text-text-muted opacity-0 transition-opacity duration-fast group-hover:opacity-100 group-focus-visible:opacity-100"
                      >
                        ?
                      </kbd>
                    </>
                  ) : null}
                </button>
              </TooltipTrigger>
              {compact ? (
                <TooltipContent side="right" sideOffset={10}>
                  <span className="flex items-center gap-2">
                    <span>Keyboard shortcuts</span>
                    <kbd className="kbd">?</kbd>
                  </span>
                </TooltipContent>
              ) : null}
            </Tooltip>
            <NavButton item={SETTINGS_NAV} mod={mod} isActive={activeView === SETTINGS_NAV.view} onClick={handleAsyncEvent(() => go(SETTINGS_NAV.view))} compact={compact} />
            <Tooltip delayDuration={500}>
              <TooltipTrigger asChild>
                <button
                  type="button"
                  onClick={() => setCompact((value) => !value)}
                  aria-label={compact ? 'Expand sidebar' : 'Collapse sidebar'}
                  className={cn(
                    'group relative flex h-8 w-full items-center gap-2.5 rounded-lg px-2.5 text-text-tertiary transition-colors duration-fast hover:text-text-primary',
                    'focus-visible:outline-hidden focus-visible:ring-2 focus-visible:ring-ring',
                    compact ? 'justify-center' : 'justify-start',
                  )}
                >
                  <span aria-hidden="true" className="row-hover absolute inset-0 rounded-lg" />
                  {compact ? (
                    <PanelLeftOpen className={cn('relative', ICON_CLASS)} strokeWidth={STROKE} />
                  ) : (
                    <>
                      <PanelLeftClose className={cn('relative', ICON_CLASS)} strokeWidth={STROKE} />
                      <span className="relative text-ui">Collapse</span>
                    </>
                  )}
                </button>
              </TooltipTrigger>
              {compact ? (
                <TooltipContent side="right" sideOffset={10}>
                  Expand sidebar
                </TooltipContent>
              ) : null}
            </Tooltip>
          </div>
        </nav>
      </aside>

      {/* The page: one lit sheet set into the chrome. */}
      <div className="workspace-sheet relative my-2 mr-2 flex min-h-0 min-w-0 flex-1 flex-col overflow-hidden rounded-xl shadow-sheet">
        {/* Continuous top-edge drag strip for native titlebar dragging without covering controls. */}
        <div
          data-tauri-drag-region
          aria-hidden="true"
          className="h-2 shrink-0 select-none"
        />
        <div key={activeView} className="page-reveal flex min-h-0 min-w-0 flex-1 flex-col">
          <Outlet />
        </div>
      </div>

      {/* Downloads UI. The single IPC listener lives in App.tsx; this only reads the store. */}
      <DownloadsDrawerOnDemand />
      {shortcutsOpen && (
        <Suspense fallback={null}>
          <KeyboardShortcutsModal isOpen={shortcutsOpen} onClose={() => setShortcutsOpen(false)} />
        </Suspense>
      )}
    </div>
  );
}
