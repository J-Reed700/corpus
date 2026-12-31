import { useCallback, useEffect, useEffectEvent, useRef, useState } from 'react';

import { MessageSquarePlus, PanelLeft } from 'lucide-react';

import { IconButton } from '@/components/ui';
import { ArtifactPane } from '@/features/chat/components/ArtifactPane';
import { ChatPanel } from '@/features/chat/components/ChatPanel';
import { ConversationSidebar } from '@/features/chat/components/ConversationSidebar';
import { ConversationSpotlight } from '@/features/chat/components/ConversationSpotlight';
import type { CreateFlashcardsAction } from '@/features/chat/components/sidebar/ConversationList';
import { useChatDeepLinks, type NewConversationOutcome } from '@/features/chat/hooks/useChatDeepLinks';
import { useDownloadedModels } from '@/features/model';
import { useReaderRoom } from '@/features/reading';
import { ReaderPane } from '@/features/reading/viewers';
import { useStopSpeechOnChange } from '@/features/speech';
import { useConversationsStore } from '@/shared/conversations/conversationsStore';
import { useLocalStorageFlag } from '@/shared/hooks/useLocalStorageFlag';
import { NEW_ITEM_EVENT } from '@/shared/navigation/newItemEvent';
import { createDefaultConversationTitle } from '@/utils/chat/conversationTitles';

const SIDEBAR_COLLAPSED_KEY = 'chat.sidebar.collapsed';

interface ChatViewProps {
  createFlashcards: CreateFlashcardsAction;
}

export function ChatView({ createFlashcards }: ChatViewProps) {
  const loadConversations = useConversationsStore((state) => state.loadConversations);
  const loadSpaces = useConversationsStore((state) => state.loadSpaces);
  const createConversation = useConversationsStore((state) => state.createConversation);
  const activeConversationId = useConversationsStore((state) => state.activeConversationId);
  useStopSpeechOnChange(activeConversationId);
  const { fetchDownloadedModels } = useDownloadedModels();
  const [isSpotlightOpen, setIsSpotlightOpen] = useState(false);
  const [sidebarCollapsed, setSidebarCollapsed] = useLocalStorageFlag(SIDEBAR_COLLAPSED_KEY);
  const creatingRef = useRef(false);
  const rowRef = useRef<HTMLDivElement>(null);

  /**
   * How much room the chat and the docked reader have between them: the row
   * minus the conversation sidebar, which is its first child.
   */
  const row = useReaderRoom(
    rowRef,
    (element) => element.firstElementChild?.getBoundingClientRect().width ?? 0,
    [sidebarCollapsed],
  );

  const loadData = useEffectEvent(async () => {
    await Promise.all([loadSpaces(), fetchDownloadedModels()]);
    await loadConversations();
  });

  useEffect(() => {
    void loadData();
  }, []); // Load once on mount only

  const handleNewConversation = useCallback(async (): Promise<NewConversationOutcome> => {
    if (creatingRef.current) return { ok: false };
    creatingRef.current = true;
    try {
      const conversationId = await createConversation(createDefaultConversationTitle());
      return {
        ok: true,
        conversationId: typeof conversationId === 'string' && conversationId ? conversationId : undefined,
      };
    } catch {
      // Errors surface through the conversations store.
      return { ok: false };
    } finally {
      creatingRef.current = false;
    }
  }, [createConversation]);

  useChatDeepLinks({ handleNewConversation });

  // ⌘N (RootLayout) and `?new=1` deep links both start a conversation here.
  useEffect(() => {
    const onNew = () => {
      void handleNewConversation();
    };
    window.addEventListener(NEW_ITEM_EVENT, onNew);
    return () => window.removeEventListener(NEW_ITEM_EVENT, onNew);
  }, [handleNewConversation]);

  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      const mod = event.metaKey || event.ctrlKey;
      // Shift is required: plain Mod+K belongs to the global command palette.
      if (mod && event.shiftKey && event.key.toLowerCase() === 'k') {
        event.preventDefault();
        setIsSpotlightOpen((open) => !open);
        return;
      }
      if (mod && !event.shiftKey && event.key === '\\') {
        event.preventDefault();
        setSidebarCollapsed((value) => !value);
      }
    };

    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [setSidebarCollapsed]);

  return (
    <div ref={rowRef} className="flex h-full min-h-0 w-full min-w-0 overflow-hidden">
      {sidebarCollapsed ? (
        <aside className="flex h-full w-12 shrink-0 flex-col items-center gap-1 border-r border-border-subtle bg-surface-sunken/70 py-2">
          <IconButton label="Show sidebar" shortcut="⌘\" tooltipSide="right" onClick={() => setSidebarCollapsed(false)}>
            <PanelLeft />
          </IconButton>
          <IconButton label="New conversation" shortcut="⌘N" tooltipSide="right" onClick={() => void handleNewConversation()}>
            <MessageSquarePlus />
          </IconButton>
        </aside>
      ) : (
        <ConversationSidebar onCollapse={() => setSidebarCollapsed(true)} createFlashcards={createFlashcards} />
      )}
      <ChatPanel showErrorBanner={sidebarCollapsed} showHeaderTitle />
      <ReaderPane rowWidth={row.width} availableWidth={row.available} resetKey={activeConversationId} />
      <ArtifactPane rowWidth={row.width} availableWidth={row.available} resetKey={activeConversationId} />
      <ConversationSpotlight isOpen={isSpotlightOpen} onClose={() => setIsSpotlightOpen(false)} />
    </div>
  );
}
