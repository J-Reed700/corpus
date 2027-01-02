import { useEffect, useEffectEvent, useRef, useState } from 'react';

import { useQueryClient } from '@tanstack/react-query';
import { useSearchParams } from 'react-router';

import { useApi } from '@/contexts/ApiContext';
import { conversationUiStore } from '@/features/chat';
import {
  explorerFoldersQueryOptions,
  resolveExplorerRoot,
  useExplorerFolderMutations,
  useExplorerIndexCommands,
  useExplorerIndexStatus,
  useExplorerIndexStatusEvents,
} from '@/features/explorer/api/queries';
import type { FolderSettingsTarget } from '@/features/explorer/components/FolderSettingsDialog';
import { flushPendingEdit, useExplorerStore } from '@/features/explorer/stores/explorerStore';
import { confirmLeaving, dirtyPaths, registerEditorFlush } from '@/features/file-edit';
import { toast } from '@/stores/toastStore';

/**
 * Owns Explorer folder opening/closing, index lifecycle, folder settings
 * queries/mutations, unsaved-edit flush registration, and `?root=&path=&line=`
 * deep-link consumption.
 */
export function useExplorerFolderLifecycle(rootPath: string | null) {
  const api = useApi();
  const switchRoot = useExplorerStore((state) => state.switchRoot);
  const queryClient = useQueryClient();
  const index = useExplorerIndexCommands();
  const { setSettings } = useExplorerFolderMutations();

  /** The folder being resolved before it opens. */
  const [opening, setOpening] = useState<string | null>(null);
  const [closing, setClosing] = useState(false);
  const [settingsFor, setSettingsFor] = useState<FolderSettingsTarget | null>(null);

  // Whenever a folder is open (the persisted one on launch included), its
  // index is opened too: started, resumed, or simply reported.
  useEffect(() => {
    if (!rootPath) return;
    let current = true;
    void index.open(rootPath, () => current);
    return () => {
      current = false;
    };
  }, [index, rootPath]);

  // Progress arrives as events, for the scope bar, the chat and the folders list.
  useExplorerIndexStatusEvents();
  const indexStatus = useExplorerIndexStatus(rootPath);

  // The window closing asks about unsaved work for the whole app, and first
  // takes what the open editor has not handed over.
  useEffect(() => registerEditorFlush(flushPendingEdit), []);

  /** Opens `path` and says whether it opened; a folder from the list keeps the name it was given there. */
  const tryOpenRoot = async (path: string, name?: string): Promise<boolean> => {
    setOpening(path);
    try {
      const result = await resolveExplorerRoot(path, api);
      if (!result.ok) {
        toast.error("Couldn't open that folder", { message: result.error });
        return false;
      }
      // The folder is open once the person has said what becomes of unsaved edits in the one it replaces.
      return await switchRoot({ ...result.data, name: name ?? result.data.name });
    } finally {
      setOpening(null);
    }
  };

  const openRoot = async (path: string, name?: string) => {
    await tryOpenRoot(path, name);
  };

  const chooseFolder = async (defaultPath?: string) => {
    setOpening(defaultPath ?? 'folder');
    try {
      const result = await api.explorerPickFolder(defaultPath ?? null);
      if (!result.ok) {
        toast.error("Couldn't open that folder", { message: result.error });
        return;
      }
      if (result.data) {
        await switchRoot(result.data);
      }
    } finally {
      setOpening(null);
    }
  };

  // Another page links here with `?root=`, maybe `?path=` and `?line=`
  // (Reviewer's switch, Review's "Open in Explorer"): the folder opens, or
  // stays open as it is, with that file showing, at that line when there is
  // one. The link leaves the address once read, so Back or a reload does not
  // follow it again.
  const [searchParams, setSearchParams] = useSearchParams();
  const linkedRoot = searchParams.get('root');
  const linkedPath = searchParams.get('path');
  const linkedLine = searchParams.get('line');
  const linkedEndLine = searchParams.get('endLine');
  const followedLink = useRef<string | null>(null);

  const followLink = useEffectEvent(
    async (target: string, path: string | null, line: number | null, endLine: number | null) => {
      setSearchParams(
        (params) => {
          params.delete('root');
          params.delete('path');
          params.delete('line');
          params.delete('endLine');
          return params;
        },
        { replace: true },
      );
      const opened = useExplorerStore.getState().root?.root === target || (await tryOpenRoot(target));
      // Its folder is not opening, so a chat or tangent asked for there must not pop up later.
      if (!opened) {
        conversationUiStore.setState((state) => {
          if (state.requestedThread?.scope !== target) return state;
          return {
            requestedThread: null,
            ...(state.requestedTangent?.parentId === state.requestedThread.id ? { requestedTangent: null } : {}),
          };
        });
      }
      if (!opened || !path) return;
      // Lights up the full line range and scrolls to it, preserving multi-line hand-offs from Reviewer.
      if (line) {
        const range = { startLine: line, endLine: endLine && endLine >= line ? endLine : line };
        useExplorerStore.getState().reveal(path, range);
        if (range.endLine > range.startLine) {
          useExplorerStore.getState().setSelection(range);
        }
      } else {
        useExplorerStore.getState().showFile(path);
      }
    },
  );

  useEffect(() => {
    if (!linkedRoot) {
      followedLink.current = null;
      return;
    }
    const link = `${linkedRoot}\n${linkedPath ?? ''}\n${linkedLine ?? ''}\n${linkedEndLine ?? ''}`;
    if (followedLink.current === link) return;
    followedLink.current = link;
    const line = Number(linkedLine);
    const endLine = Number(linkedEndLine);
    void followLink(
      linkedRoot,
      linkedPath,
      Number.isInteger(line) && line >= 1 ? line : null,
      Number.isInteger(endLine) && endLine >= 1 ? endLine : null,
    );
  }, [linkedRoot, linkedPath, linkedLine, linkedEndLine]);

  // Closing waits for the batch in flight and a save, so it says so.
  const closeFolder = async () => {
    setClosing(true);
    try {
      // Unsaved edits are asked about before anything is closed, not after.
      flushPendingEdit();
      const unsaved = rootPath ? dirtyPaths(rootPath) : [];
      if (rootPath && unsaved.length > 0 && !(await confirmLeaving(rootPath, unsaved))) return;
      await index.close(rootPath);
      await switchRoot(null);
    } finally {
      setClosing(false);
    }
  };

  const rebuildIndex = async (retry: boolean) => {
    if (!rootPath) return;
    // Opening a failed index again retries it without wiping what it has.
    await index.rebuild(rootPath, retry);
  };

  /** The open folder's row, read fresh: its settings may have changed on the start screen. */
  const openSettings = async () => {
    if (!rootPath) return;
    let folder: FolderSettingsTarget | undefined;
    try {
      const list = await queryClient.fetchQuery({ ...explorerFoldersQueryOptions(api), staleTime: 0 });
      folder = list.folders.find((item) => item.root === rootPath);
      if (!folder) throw new Error('It isn’t in Your folders yet. Try again in a moment.');
    } catch (error) {
      toast.error("Couldn't load this folder's settings", {
        message: error instanceof Error ? error.message : String(error),
      });
      return;
    }
    setSettingsFor(folder);
  };

  const saveSettings = async (target: FolderSettingsTarget, instructions: string, spaceId: string) => {
    try {
      await setSettings.mutateAsync({ root: target.root, instructions, spaceId });
      return true;
    } catch (error) {
      toast.error("Couldn't save this folder's settings", {
        message: error instanceof Error ? error.message : String(error),
      });
      return false;
    }
  };

  return {
    opening,
    closing,
    indexStatus,
    settingsFor,
    setSettingsFor,
    openRoot,
    chooseFolder,
    closeFolder,
    rebuildIndex,
    openSettings,
    saveSettings,
  };
}
