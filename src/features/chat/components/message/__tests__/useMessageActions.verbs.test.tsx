import { act } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import { useMessageActions } from '@/features/chat/components/message/useMessageActions';
import { VaultAPI } from '@/lib/api/api';
import { renderHook } from '@/tests/helpers/renderWithQueryClient';
import type { ChatImage, DisplayMessage, ToolPreferences } from '@/types/domain/conversation';

const h = vi.hoisted(() => ({
  state: {} as Record<string, any>,
  toast: { success: vi.fn(), error: vi.fn(), info: vi.fn() },
}));

vi.mock('@/shared/conversations/conversationsStore', () => ({
  useConversationsStore: (selector: (state: unknown) => unknown) => selector(h.state),
}));
vi.mock('@/shared/settings/useSettingsQuery', () => ({ useSettingsQuery: () => ({ data: undefined }) }));
vi.mock('@/features/model/hooks/useActiveModels', () => ({ useActiveModels: () => ({ activeModels: null }) }));
vi.mock('@/features/model/hooks/useDownloadedModels', () => ({ useDownloadedModels: () => ({ downloadedModels: [] }) }));
vi.mock('@/stores/toastStore', () => ({ toast: h.toast }));
vi.mock('@/utils/chat/conversationTitles', () => ({ createDefaultConversationTitle: () => 'New chat' }));

const answer = { id: 'm2', conversationId: 'c1', role: 'assistant', content: 'The   Silk Road\nlinked Chang’an and Rome.' } as DisplayMessage;

type Options = Partial<Parameters<typeof useMessageActions>[0]>;
const render = (options: Options = {}) => renderHook(() => useMessageActions({
  message: answer,
  messageId: 'm2',
  conversationId: 'c1',
  conversationSpaceId: 's-hist',
  previousMessageId: 'm1',
  activeConversationId: 'c1',
  isMessageBookmarked: false,
  normalizedMarkdownContent: 'The Silk Road linked Chang’an and Rome.',
  ...options,
})).result;

describe('useMessageActions verbs', () => {
  beforeEach(() => {
    vi.clearAllMocks();
    h.state = {
      conversations: [],
      bookmarkMessage: vi.fn().mockResolvedValue(true),
      unbookmarkMessage: vi.fn().mockResolvedValue(true),
      deleteMessage: vi.fn().mockResolvedValue(undefined),
      regenerateResponse: vi.fn().mockResolvedValue('answered'),
      truncateAfter: vi.fn().mockResolvedValue(true),
      forkConversation: vi.fn().mockResolvedValue('b1'),
      sendMessage: vi.fn().mockResolvedValue('answered'),
      createConversation: vi.fn().mockResolvedValue('n1'),
      setConversationModelChoice: vi.fn(),
    };
  });

  afterEach(() => {
    vi.restoreAllMocks();
  });

  it('copies the answer as markdown', async () => {
    const writeText = vi.fn().mockResolvedValue(undefined);
    Object.defineProperty(navigator, 'clipboard', { configurable: true, value: { writeText } });
    const result = render();
    await act(() => result.current.handleCopy());
    expect(writeText).toHaveBeenCalledWith('The Silk Road linked Chang’an and Rome.');
    expect(result.current.modelChoice).toEqual({ kind: 'default' });
  });

  describe('references', () => {
    it('saves a message titled by its compacted text, and says what that does', async () => {
      const result = render();
      await act(() => result.current.handleBookmarkToggle());
      expect(h.state.bookmarkMessage).toHaveBeenCalledWith('c1', 'm2', 'The Silk Road linked Chang’an and Rome.', null);
      expect(h.toast.success).toHaveBeenCalledWith('Saved', { message: 'Sourcework will use this in future answers.' });
    });

    it('cuts a long title and stays quiet when the save fails', async () => {
      h.state.bookmarkMessage.mockResolvedValueOnce(false);
      const result = render({ message: { ...answer, content: 'x'.repeat(100) } as DisplayMessage });
      await act(() => result.current.handleBookmarkToggle());
      expect(h.state.bookmarkMessage).toHaveBeenCalledWith('c1', 'm2', `${'x'.repeat(80)}...`, null);
      expect(h.toast.success).not.toHaveBeenCalled();
    });

    it('saves a blank message with no title', async () => {
      const result = render({ message: { ...answer, content: '   ' } as DisplayMessage });
      await act(() => result.current.handleBookmarkToggle());
      expect(h.state.bookmarkMessage).toHaveBeenCalledWith('c1', 'm2', null, null);
    });

    it('removes a saved reference', async () => {
      const result = render({ isMessageBookmarked: true });
      await act(() => result.current.handleBookmarkToggle());
      expect(h.state.unbookmarkMessage).toHaveBeenCalledWith('c1', 'm2');
      expect(h.state.bookmarkMessage).not.toHaveBeenCalled();
    });

    it('does nothing without an open conversation or a saved message', async () => {
      const r1 = render({ activeConversationId: null });
      await act(() => r1.current.handleBookmarkToggle());
      const r2 = render({ messageId: undefined });
      await act(() => r2.current.handleBookmarkToggle());
      expect(h.state.bookmarkMessage).not.toHaveBeenCalled();
    });
  });

  describe('regenerate', () => {
    it.each([['answered'], ['cancelled']])('says nothing when it %s', async (outcome) => {
      h.state.regenerateResponse.mockResolvedValueOnce(outcome);
      const r3 = render();
      await act(() => r3.current.handleRegenerate());
      expect(h.toast.error).not.toHaveBeenCalled();
    });

    it.each([
      ['busy', 'This conversation is still answering.'],
      ['failed', 'Your question is back in the composer.'],
    ])('explains a %s regenerate', async (outcome, message) => {
      h.state.regenerateResponse.mockResolvedValueOnce(outcome);
      const r4 = render();
      await act(() => r4.current.handleRegenerate());
      expect(h.toast.error).toHaveBeenCalledWith("Couldn't regenerate", { message });
    });

    it('does nothing without a conversation', async () => {
      const r5 = render({ conversationId: undefined });
      await act(() => r5.current.handleRegenerate());
      const r6 = render({ conversationId: undefined });
      await act(() => r6.current.handleTryWithModel('m', 'Model'));
      expect(h.state.regenerateResponse).not.toHaveBeenCalled();
    });
  });

  describe('branching and editing', () => {
    it('branches at this message and says so', async () => {
      const result = render();
      await act(() => result.current.handleBranch());
      expect(h.state.forkConversation).toHaveBeenCalledWith('c1', 'm2');
      expect(h.toast.success).toHaveBeenCalledWith('Branched', { message: "You're in the new conversation." });
    });

    it('stays quiet when branching fails or cannot start', async () => {
      h.state.forkConversation.mockResolvedValueOnce(null);
      const r7 = render();
      await act(() => r7.current.handleBranch());
      const r8 = render({ messageId: undefined });
      await act(() => r8.current.handleBranch());
      expect(h.toast.success).not.toHaveBeenCalled();
      expect(h.state.forkConversation).toHaveBeenCalledTimes(1);
    });

    it('sends an edit in place, replacing later turns', async () => {
      const result = render();
      act(() => result.current.setIsEditing(true));
      await act(() => result.current.handleEditSend('When did the Silk Road decline?'));
      expect(result.current.isEditing).toBe(false);
      expect(h.state.truncateAfter).toHaveBeenCalledWith('c1', 'm2', true);
      expect(h.state.sendMessage).toHaveBeenCalledWith('When did the Silk Road decline?', 'c1', undefined, undefined, undefined, undefined);
    });

    it('sends nothing when the truncate fails or there is nothing to edit', async () => {
      h.state.truncateAfter.mockResolvedValueOnce(false);
      const r9 = render();
      await act(() => r9.current.handleEditSend('x'));
      const r10 = render({ messageId: undefined });
      await act(() => r10.current.handleEditSend('x'));
      expect(h.state.sendMessage).not.toHaveBeenCalled();
    });

    it('sends an edit as a branch from the previous turn', async () => {
      const r11 = render();
      await act(() => r11.current.handleEditSendAsBranch('Who used it most?'));
      expect(h.state.forkConversation).toHaveBeenCalledWith('c1', 'm1');
      expect(h.state.sendMessage).toHaveBeenCalledWith('Who used it most?', 'b1', undefined, undefined, undefined, undefined);
      expect(h.toast.success).toHaveBeenCalledWith('Branched', expect.anything());
    });

    it('starts a new chat in the same space when the first turn is edited as a branch', async () => {
      const r12 = render({ previousMessageId: undefined });
      await act(() => r12.current.handleEditSendAsBranch('Who used it most?'));
      expect(h.state.createConversation).toHaveBeenCalledWith('New chat', 's-hist');
      expect(h.state.sendMessage).toHaveBeenCalledWith('Who used it most?', 'n1', undefined, undefined, undefined, undefined);
    });

    it('stops when no branch could be made', async () => {
      h.state.forkConversation.mockResolvedValueOnce(null);
      const r13 = render();
      await act(() => r13.current.handleEditSendAsBranch('x'));
      const r14 = render({ conversationId: undefined });
      await act(() => r14.current.handleEditSendAsBranch('x'));
      expect(h.state.sendMessage).not.toHaveBeenCalled();
    });

    it('preserves attached files, restages pictures before truncating, and forwards tool preferences on edit', async () => {
      const originalPic: ChatImage = {
        id: '1'.repeat(32),
        ref: 'att-1',
        fileName: `${'1'.repeat(32)}.png`,
        mime: 'image/png',
        width: 800,
        height: 600,
        byteSize: 1200,
        caption: 'diagram.png',
        sourceUrl: null,
        sourceTitle: null,
        origin: 'attachment',
        license: null,
        attribution: null,
        originalName: 'diagram.png',
      };
      const restagedPic = {
        ...originalPic,
        id: '2'.repeat(32),
        fileName: `${'2'.repeat(32)}.png`,
        originalName: originalPic.originalName ?? null,
      };
      const callOrder: string[] = [];
      const restageSpy = vi
        .spyOn(VaultAPI, 'restageMessageImage')
        .mockImplementation(async () => {
          callOrder.push('restage');
          return { ok: true, data: restagedPic };
        });
      h.state.truncateAfter.mockImplementation(async () => {
        callOrder.push('truncate');
        return true;
      });
      const prefs: ToolPreferences = { knowledgeBase: true, webSearch: true, turnMode: 'query' };
      const editedMessage = {
        id: 'm2',
        conversationId: 'c1',
        role: 'user',
        content: 'Original question',
        metadata: JSON.stringify({
          attachments: ['notes.pdf'],
          attachmentDocumentIds: ['doc-notes'],
          images: [originalPic],
        }),
      } as DisplayMessage;

      const result = render({
        message: editedMessage,
        resolveEffectiveToolPreferences: () => prefs,
      });
      await act(() => result.current.handleEditSend('Updated question'));

      expect(callOrder).toEqual(['restage', 'truncate']);
      expect(restageSpy).toHaveBeenCalledWith('c1', originalPic.id);
      expect(h.state.sendMessage).toHaveBeenCalledWith(
        'Updated question',
        'c1',
        prefs,
        ['notes.pdf'],
        ['doc-notes'],
        [restagedPic],
      );
    });

    it('still sends the edit, and says so, when a picture could not be kept', async () => {
      vi.spyOn(VaultAPI, 'restageMessageImage').mockResolvedValueOnce({ ok: false, error: 'gone' });
      const picture = {
        id: '7'.repeat(32), ref: 'att-1', fileName: `${'7'.repeat(32)}.png`, mime: 'image/png',
        width: 10, height: 10, byteSize: 10, caption: 'gone.png', sourceUrl: null, sourceTitle: null,
        origin: 'attachment', license: null, attribution: null, originalName: 'gone.png',
      };
      const result = render({
        message: { ...answer, role: 'user', metadata: JSON.stringify({ images: [picture] }) } as DisplayMessage,
      });
      await act(() => result.current.handleEditSend('Updated question'));

      expect(h.toast.error).toHaveBeenCalledWith("Couldn't keep a picture", expect.anything());
      expect(h.state.sendMessage).toHaveBeenCalledWith('Updated question', 'c1', undefined, undefined, undefined, undefined);
    });

    it('releases restaged pictures when truncateAfter fails during in-place edit', async () => {
      const originalPic: ChatImage = {
        id: '3'.repeat(32),
        ref: 'att-1',
        fileName: `${'3'.repeat(32)}.jpg`,
        mime: 'image/jpeg',
        width: 400,
        height: 300,
        byteSize: 800,
        caption: 'photo.jpg',
        sourceUrl: null,
        sourceTitle: null,
        origin: 'attachment',
        license: null,
        attribution: null,
        originalName: 'photo.jpg',
      };
      const restagedPic = {
        ...originalPic,
        id: '4'.repeat(32),
        fileName: `${'4'.repeat(32)}.jpg`,
        originalName: originalPic.originalName ?? null,
      };
      vi.spyOn(VaultAPI, 'restageMessageImage').mockResolvedValueOnce({ ok: true, data: restagedPic });
      const releaseSpy = vi
        .spyOn(VaultAPI, 'releaseMessageImages')
        .mockResolvedValueOnce({ ok: true, data: undefined as never });
      h.state.truncateAfter.mockResolvedValueOnce(false);
      const editedMessage = {
        id: 'm2',
        conversationId: 'c1',
        role: 'user',
        content: 'Original question',
        metadata: JSON.stringify({ images: [originalPic] }),
      } as DisplayMessage;

      const result = render({ message: editedMessage });
      await act(() => result.current.handleEditSend('Updated question'));

      expect(releaseSpy).toHaveBeenCalledWith('c1', [restagedPic.id]);
      expect(h.state.sendMessage).not.toHaveBeenCalled();
    });

    it('preserves attached files, restaged pictures, and tool preferences when editing as a branch', async () => {
      const originalPic: ChatImage = {
        id: '5'.repeat(32),
        ref: 'att-1',
        fileName: `${'5'.repeat(32)}.png`,
        mime: 'image/png',
        width: 640,
        height: 480,
        byteSize: 900,
        caption: 'chart.png',
        sourceUrl: null,
        sourceTitle: null,
        origin: 'attachment',
        license: null,
        attribution: null,
        originalName: 'chart.png',
      };
      const restagedPic = {
        ...originalPic,
        id: '6'.repeat(32),
        fileName: `${'6'.repeat(32)}.png`,
        originalName: originalPic.originalName ?? null,
      };
      const restageSpy = vi
        .spyOn(VaultAPI, 'restageMessageImage')
        .mockResolvedValueOnce({ ok: true, data: restagedPic });
      const prefs: ToolPreferences = { knowledgeBase: false, webSearch: true, turnMode: 'auto' };
      const editedMessage = {
        id: 'm2',
        conversationId: 'c1',
        role: 'user',
        content: 'Original',
        metadata: JSON.stringify({
          attachments: ['paper.pdf'],
          attachmentDocumentIds: ['doc-paper'],
          images: [originalPic],
        }),
      } as DisplayMessage;

      const result = render({
        message: editedMessage,
        resolveEffectiveToolPreferences: () => prefs,
      });
      await act(() => result.current.handleEditSendAsBranch('Branched question'));

      expect(h.state.forkConversation).toHaveBeenCalledWith('c1', 'm1');
      expect(restageSpy).toHaveBeenCalledWith('b1', originalPic.id);
      expect(h.state.sendMessage).toHaveBeenCalledWith(
        'Branched question',
        'b1',
        prefs,
        ['paper.pdf'],
        ['doc-paper'],
        [restagedPic],
      );
    });
  });

  describe('delete', () => {
    it('opens confirmation before deleting and deletes only when confirmed', async () => {
      const nativeConfirm = vi.spyOn(window, 'confirm');
      const result = render();
      expect(result.current.isDeleteDialogOpen).toBe(false);

      act(() => result.current.requestDeleteMessage());
      expect(result.current.isDeleteDialogOpen).toBe(true);
      expect(nativeConfirm).not.toHaveBeenCalled();
      expect(h.state.deleteMessage).not.toHaveBeenCalled();

      act(() => result.current.cancelDeleteMessage());
      expect(result.current.isDeleteDialogOpen).toBe(false);
      expect(h.state.deleteMessage).not.toHaveBeenCalled();

      act(() => result.current.requestDeleteMessage());
      await act(() => result.current.confirmDeleteMessage());
      expect(nativeConfirm).not.toHaveBeenCalled();
      expect(h.state.deleteMessage).toHaveBeenCalledWith('c1', 'm2');
    });

    it('cannot delete a message that is not saved yet', async () => {
      const r15 = render({ messageId: undefined });
      act(() => r15.current.requestDeleteMessage());
      await act(() => r15.current.confirmDeleteMessage());
      expect(r15.current.isDeleteDialogOpen).toBe(false);

      const r16 = render({ message: { tempId: 't', role: 'user', content: 'x' } as unknown as DisplayMessage });
      act(() => r16.current.requestDeleteMessage());
      await act(() => r16.current.confirmDeleteMessage());
      expect(r16.current.isDeleteDialogOpen).toBe(false);
      expect(h.state.deleteMessage).not.toHaveBeenCalled();
    });
  });
});
