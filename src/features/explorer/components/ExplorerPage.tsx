import { useCallback, useEffect, useEffectEvent, useRef, useState } from 'react';

import { surfaceHrefWithRange } from '@/components/SurfaceSwitch/SurfaceSwitch';
import { SplitHandle } from '@/components/ui/layout/SplitHandle';
import { useRequestedTangentHost, useRequestedThread } from '@/features/chat';
import { useCodeTangentSurface } from '@/features/code-tangents';
import { useExplorerStore, type ExplorerLineRange } from '@/features/explorer/stores/explorerStore';
import { useDownloadedModels } from '@/features/model';
import { ReaderPane } from '@/features/reading/viewers';
import { useAppNavigate } from '@/hooks/app/useAppNavigate';
import { useConversationsStore } from '@/shared/conversations/conversationsStore';

import { ExplorerChat } from './ExplorerChat';
import { ExplorerFileView } from './ExplorerFileView';
import { ExplorerLeaveGuard } from './ExplorerLeaveGuard';
import { ExplorerSearch } from './ExplorerSearch';
import { ExplorerStart } from './ExplorerStart';
import { ExplorerTree } from './ExplorerTree';
import { FolderSettingsDialog } from './FolderSettingsDialog';
import { QuickOpenModal } from './QuickOpenModal';
import { ScopeBar } from './ScopeBar';
import { useExplorerFolderLifecycle } from '../hooks/useExplorerFolderLifecycle';
import { useExplorerLayout } from '../hooks/useExplorerLayout';
import { useExplorerThread } from '../hooks/useExplorerThread';

import './explorer.css';

/**
 * Explorer: a folder from disk beside a chat.
 *
 * Tree | file | chat. The chat is the ordinary one, on a thread bound to the
 * folder; it can read the folder, and its line references light up the file.
 */
export function ExplorerPage() {
  const root = useExplorerStore((state) => state.root);
  const rootPath = root?.root ?? null;
  const loadSpaces = useConversationsStore((state) => state.loadSpaces);
  const { fetchDownloadedModels } = useDownloadedModels();
  const navigate = useAppNavigate();
  const [searching, setSearching] = useState(false);
  const [quickOpen, setQuickOpen] = useState(false);
  const chatRef = useRef<HTMLElement>(null);

  // ⌘P / Ctrl+P opens Quick Open anywhere inside Explorer.
  useEffect(() => {
    if (!rootPath) return;
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.defaultPrevented || event.altKey || event.shiftKey) return;
      if (!(event.metaKey || event.ctrlKey) || event.key.toLowerCase() !== 'p') return;
      event.preventDefault();
      setQuickOpen((open) => !open);
    };
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [rootPath]);

  const openInReviewer = useCallback(
    (path: string, range: ExplorerLineRange) => {
      if (!rootPath) return;
      navigate(
        surfaceHrefWithRange('reviewer', {
          root: rootPath,
          path,
          line: range.startLine,
          endLine: range.endLine,
        }),
      );
    },
    [navigate, rootPath],
  );

  const lifecycle = useExplorerFolderLifecycle(rootPath);
  const layout = useExplorerLayout(rootPath);
  const threads = useExplorerThread(rootPath, root?.name ?? '');
  const settingsTarget = lifecycle.settingsFor;

  // A tangent on this folder's code hangs from the thread the chat beside it shows.
  const activeThreadId = threads.activeId;
  useCodeTangentSurface(root ? { root: root.root, reviewId: null, threadId: () => activeThreadId } : null);
  useRequestedTangentHost({ threads });
  useRequestedThread({
    scope: rootPath,
    threads: threads.threads,
    loaded: !threads.preparing && !threads.error,
    refreshing: threads.refreshing,
    select: threads.select,
  });

  const askInChat = () => chatRef.current?.querySelector<HTMLTextAreaElement>('textarea[aria-label="Message composer"]')?.focus();

  // The chat column needs what Chat loads on mount: spaces and models.
  const loadChatColumnData = useEffectEvent(() => {
    void loadSpaces();
    void fetchDownloadedModels();
  });

  useEffect(() => {
    loadChatColumnData();
  }, []);

  return (
    <div className="flex h-full min-h-0 w-full min-w-0 bg-bg">
      {root ? (
        // The scope bar heads the folder's two columns; the chat column has
        // its own thread bar at the same height beside it.
        <div ref={layout.rowRef} className="flex min-h-0 min-w-0 flex-1 overflow-hidden">
          <ExplorerLeaveGuard root={root.root} />
          {/* Hidden, not unmounted, when chat is expanded so open files, tree and unsaved edits survive. */}
          <div className={layout.chatExpanded ? 'hidden' : 'flex min-w-0 flex-1 flex-col'}>
            <ScopeBar
              root={root}
              onClose={() => void lifecycle.closeFolder()}
              closing={lifecycle.closing}
              indexStatus={lifecycle.indexStatus}
              onRebuildIndex={() => void lifecycle.rebuildIndex(false)}
              onRetryIndex={() => void lifecycle.rebuildIndex(true)}
              onSettings={() => void lifecycle.openSettings()}
              treeHidden={layout.treeHidden}
              onToggleTree={layout.toggleTreeHidden}
            />
            <div className="flex min-h-0 flex-1">
              {/* Hidden, not unmounted, so the tree keeps its place and a search its results. */}
              <aside
                aria-label="Folder tree"
                className={layout.treeHidden ? 'hidden' : 'flex h-full shrink-0 flex-col border-r border-border-subtle bg-surface-sunken/70'}
                style={{ width: layout.tree }}
              >
                <ExplorerSearch key={root.root} root={root.root} onActiveChange={setSearching} />
                {/* Hidden, not unmounted, so what is open survives a search. */}
                <div className={searching ? 'hidden' : 'min-h-0 flex-1'}>
                  <ExplorerTree key={root.root} root={root.root} />
                </div>
              </aside>
              {!layout.treeHidden && (
                <SplitHandle
                  label="Resize folder tree"
                  width={layout.tree}
                  min={layout.treeFloor}
                  max={layout.treeMax}
                  side={1}
                  onResize={layout.setTreeWidth}
                  onReset={layout.resetTreeWidth}
                />
              )}
              <main aria-label="File" className="h-full min-w-0 flex-1">
                <ExplorerFileView root={root.root} onAskInChat={askInChat} onOpenInReviewer={openInReviewer} />
              </main>
            </div>
          </div>
          {!layout.chatExpanded && (
            <SplitHandle
              label="Resize chat"
              width={layout.chat}
              min={layout.effectiveChatMin}
              max={layout.effectiveChatMax}
              side={-1}
              onResize={layout.setChatWidth}
              onReset={layout.resetChatWidth}
            />
          )}
          <section
            ref={chatRef}
            aria-label="Chat about this folder"
            data-expanded={layout.chatExpanded || undefined}
            className={layout.chatExpanded ? 'h-full min-w-0 flex-1' : 'h-full shrink-0 border-l border-border-subtle'}
            style={layout.chatExpanded ? undefined : { width: layout.chat }}
          >
            <ExplorerChat
              threads={threads}
              expanded={layout.chatExpanded}
              onToggleExpand={layout.toggleChatExpanded}
            />
          </section>
          <ReaderPane
            rowWidth={layout.rowWidth}
            availableWidth={layout.readerAvailableWidth}
            resetKey={`${root.root}:${threads.activeId ?? ''}`}
            onFocusChange={layout.setReaderFocused}
          />
          {settingsTarget && (
            <FolderSettingsDialog
              folder={settingsTarget}
              onCancel={() => lifecycle.setSettingsFor(null)}
              onSave={(instructions, spaceId) =>
                lifecycle.saveSettings(settingsTarget, instructions, spaceId)
              }
            />
          )}
          <QuickOpenModal root={root.root} open={quickOpen} onClose={() => setQuickOpen(false)} />
        </div>
      ) : (
        <ExplorerStart
          opening={lifecycle.opening}
          onChoose={(defaultPath) => void lifecycle.chooseFolder(defaultPath)}
          onOpen={(folder) => void lifecycle.openRoot(folder.root, folder.name)}
        />
      )}
    </div>
  );
}
