/**
 * The Explorer: a folder from disk beside a chat.
 *
 * One store for the page, which also serves Chat as its folder-thread host
 * (the send path reads the focus, answers reveal references).
 * The open folder survives a restart; what is expanded, open and selected
 * belongs to the session. The folders picked before, the thread each last
 * showed and their index statuses are the backend's, kept in React Query.
 */

import { create } from 'zustand';

import { setFolderThreadHost } from '@/features/chat';

const ROOT_KEY = 'explorer.root';
const WRAP_KEY = 'explorer.wrap';

/** Lines of a file, 1-based and inclusive, as the backend's `ExplorerLineRangeDto`. */
export interface ExplorerLineRange {
  startLine: number;
  endLine: number;
}

/** What the Explorer shows, as the backend's `ExplorerFocusDto`. */
export interface ExplorerFocus {
  openPath: string | null;
  selection: ExplorerLineRange | null;
}

/** A folder after canonicalisation, as the backend's `ExplorerRootDto`. */
export interface ExplorerRoot {
  root: string;
  name: string;
}

/** Where a folder's search index stands, as the backend's `FolderIndexState`. */
export type FolderIndexState = 'scanning' | 'indexing' | 'ready' | 'refused' | 'unavailable' | 'error';

/**
 * The open folder's search index, as the backend's `FolderIndexStatusDto`.
 * `indexRoot` differs from `root` when a parent folder's index is reused.
 * Passages move after every embedded batch, files when a save marks them;
 * the rate and time left stay null until a run has ~10 s behind it.
 */
export interface FolderIndexStatus {
  root: string;
  indexRoot: string;
  state: FolderIndexState;
  filesTotal: number;
  filesIndexed: number;
  passagesTotal: number;
  passagesEmbedded: number;
  passagesPerSecond: number | null;
  etaSeconds: number | null;
  message: string | null;
}

/** A range to light up in the viewer. `nonce` re-scrolls to the same range. */
export interface ExplorerHighlight {
  path: string;
  range: ExplorerLineRange;
  nonce: number;
}

/** An open file tab in Explorer's tab bar. */
export interface ExplorerTab {
  path: string;
  /** Pinned tabs stay leftmost and keep their close affordance behind unpin. */
  pinned: boolean;
  /** Preview tabs render in italics and are replaced when another preview file opens. */
  preview: boolean;
}

export interface ExplorerState {
  root: ExplorerRoot | null;
  /** Directories open in the tree, as scope-relative paths. */
  expanded: ReadonlySet<string>;
  openPath: string | null;
  /** Open tabs for the current folder. */
  openTabs: readonly ExplorerTab[];
  /** Files opened before the one on screen, the most recent last. */
  back: readonly string[];
  /** Files left by going back, the next one last. */
  forward: readonly string[];
  /** Lines the reader picked in the gutter; sent with the next turn. */
  selection: ExplorerLineRange | null;
  /** Lines an answer pointed at. */
  highlight: ExplorerHighlight | null;
  /**
   * Cited paths that named no file, each with the file it turned out to
   * mean, so the same link opens that file at once instead of being looked
   * for again. Kept for the open folder only.
   */
  aliases: Readonly<Record<string, string>>;
  /** Edit mode: the open file can be changed and saved. It stays on from file to file until it is turned off or the folder changes. */
  editing: boolean;
  /** Wrap long lines in the file viewer to fit its pane width. Persisted across sessions and folders. */
  wrap: boolean;

  setRoot: (_root: ExplorerRoot | null) => void;
  /**
   * `setRoot`, for a caller that goes on to use the new folder: resolves `true` once the folder is the open one (it
   * already was, or the person chose to leave unsaved edits behind), `false` when they chose to stay.
   */
  switchRoot: (_root: ExplorerRoot | null) => Promise<boolean>;
  /** Updates the open folder's display name from the authoritative folders query without rewriting persistence. */
  syncRootName: (_rootPath: string, _name: string) => void;
  toggleExpanded: (_path: string) => void;
  setExpanded: (_path: string, _open: boolean) => void;
  openFile: (_path: string, _options?: { preview?: boolean }) => void;
  /** Open a file with the folders above it expanded, as a link from another page does. */
  showFile: (_path: string) => void;
  /** Promotes a preview tab to permanent or toggles pinned status. */
  pinTab: (_path: string) => void;
  togglePinTab: (_path: string) => void;
  /** Closes an open tab (confirming unsaved changes if active/dirty). */
  closeTab: (_path: string) => void;
  /** Reopen the file before this one, as a browser's Back does. */
  goBack: () => void;
  /** Reopen the file Back left, until another file is opened. */
  goForward: () => void;
  /**
   * The open path named no file, and `to` is the one it meant: show that
   * instead, at the same lines, without a step in the history, and remember
   * it for the next link that cites `from`.
   */
  retarget: (_from: string, _to: string) => void;
  setSelection: (_range: ExplorerLineRange | null) => void;
  setEditing: (_editing: boolean) => void;
  toggleWrap: () => void;
  /** Open a file and light up the lines a line reference names. */
  reveal: (_path: string, _range: ExplorerLineRange) => void;
}

function basenameOf(rootPath: string): string {
  const trimmed = rootPath.replace(/[\\/]+$/, '');
  const segment = trimmed.split(/[\\/]/).pop();
  return segment || rootPath;
}

/**
 * Persists only the canonical root path (never a cached display name that can
 * drift after a rename). Legacy `{ root, name }` values are read by path only
 * and derive their initial label until the folders query loads.
 */
function readStoredRoot(): ExplorerRoot | null {
  const stored = read<unknown>(ROOT_KEY, null);
  if (typeof stored === 'string' && stored.length > 0) {
    return { root: stored, name: basenameOf(stored) };
  }
  if (
    stored &&
    typeof stored === 'object' &&
    'root' in stored &&
    typeof (stored as { root?: unknown }).root === 'string' &&
    (stored as { root: string }).root.length > 0
  ) {
    const rootPath = (stored as { root: string }).root;
    return { root: rootPath, name: basenameOf(rootPath) };
  }
  return null;
}

function read<T>(key: string, fallback: T): T {
  try {
    const raw = localStorage.getItem(key);
    return raw ? (JSON.parse(raw) as T) : fallback;
  } catch {
    return fallback;
  }
}

function readBoolean(key: string, fallback: boolean): boolean {
  const value = read<unknown>(key, fallback);
  return typeof value === 'boolean' ? value : fallback;
}

function write(key: string, value: unknown): void {
  try {
    if (value === null) localStorage.removeItem(key);
    else localStorage.setItem(key, JSON.stringify(value));
  } catch {
    // Preference only.
  }
}

/** Every directory above `path`, so revealing a file opens its way down. */
function ancestors(path: string): string[] {
  const parts = path.split('/');
  return parts.slice(0, -1).map((_, index) => parts.slice(0, index + 1).join('/'));
}

/** `expanded` with the folders above `path` open, or the same set when they already are. */
function withAncestors(expanded: ReadonlySet<string>, path: string): ReadonlySet<string> {
  const missing = ancestors(path).filter((dir) => !expanded.has(dir));
  return missing.length ? new Set([...expanded, ...missing]) : expanded;
}

/** How many files Back remembers. */
const HISTORY_LIMIT = 50;

/** Leaving the open file for another: it goes on the Back list, and Forward is spent. */
function leaving(state: ExplorerState): Pick<ExplorerState, 'back' | 'forward'> {
  return {
    back: state.openPath ? [...state.back, state.openPath].slice(-HISTORY_LIMIT) : state.back,
    forward: [],
  };
}

let nonce = 0;
let navToken = 0;

let flushEdit: (() => void) | null = null;

/**
 * The open file's editor says how to hand over what it holds that the file's
 * buffer has not heard yet (the editor reports a beat after typing), so a
 * change of file or folder asks about the work the person really has. Returns
 * how to take it back.
 */
export function registerEditFlush(flush: () => void): () => void {
  flushEdit = flush;
  return () => {
    if (flushEdit === flush) flushEdit = null;
  };
}

/** Hands the open editor's latest text to its buffer; nothing when none is open. */
export function flushPendingEdit(): void {
  flushEdit?.();
}

/**
 * What the store needs to know about unsaved edits, which the file view hands
 * over while it is on screen. The store is read by screens that never edit, so
 * it does not import the file editor; nothing is edited while no file view
 * is there to say so.
 */
export interface UnsavedWork {
  /** The files of the folder with changes that are not saved. */
  paths: (_root: string) => readonly string[];
  /** Asks what becomes of them; `true` when it is fine to go on. */
  confirm: (_root: string, _paths: readonly string[]) => Promise<boolean>;
}

let unsavedWork: UnsavedWork | null = null;

/** The file view says where unsaved edits are and how to ask about them. Returns how to take it back. */
export function registerUnsavedWork(work: UnsavedWork): () => void {
  unsavedWork = work;
  return () => {
    if (unsavedWork === work) unsavedWork = null;
  };
}

/**
 * Runs `change` at once when it drops no work, and resolves `true`. Otherwise the person is asked what becomes of
 * their unsaved edits first (save, discard, or stay), and `change` runs, and it resolves `true`, only if they go on.
 * Leaving the open file is about that file's edits; leaving the folder is about every file of it.
 */
function afterUnsaved(state: ExplorerState, change: () => void, leaves: 'file' | 'folder' = 'file'): Promise<boolean> {
  flushPendingEdit();
  const token = ++navToken;
  const { root, openPath } = state;
  const work = unsavedWork;
  const dirty = work && root ? work.paths(root.root) : [];
  const unsaved = leaves === 'folder' ? dirty : openPath && dirty.includes(openPath) ? [openPath] : [];
  if (!work || !root || unsaved.length === 0) {
    change();
    return Promise.resolve(true);
  }
  return work.confirm(root.root, unsaved).then(
    (proceed) => {
      if (token !== navToken) return false;
      if (proceed) change();
      return proceed;
    },
    (error: unknown) => {
      if (import.meta.env.DEV) {
        console.error('[explorerStore] Unsaved-changes confirmation failed:', error);
      }
      return false;
    },
  );
}

/** Inserts or promotes a file in `openTabs`, keeping pinned tabs grouped on the left. */
function upsertTab(tabs: readonly ExplorerTab[], path: string, preview: boolean): readonly ExplorerTab[] {
  const existingIdx = tabs.findIndex((tab) => tab.path === path);
  if (existingIdx >= 0) {
    const existing = tabs[existingIdx]!;
    if (!preview && existing.preview) {
      return tabs.map((tab, idx) => (idx === existingIdx ? { ...tab, preview: false } : tab));
    }
    return tabs;
  }
  if (preview) {
    const previewIdx = tabs.findIndex((tab) => tab.preview && !tab.pinned);
    if (previewIdx >= 0) {
      return tabs.map((tab, idx) => (idx === previewIdx ? { path, pinned: false, preview: true } : tab));
    }
  }
  return [...tabs, { path, pinned: false, preview }];
}

function orderTabs(tabs: readonly ExplorerTab[]): ExplorerTab[] {
  const pinned = tabs.filter((tab) => tab.pinned);
  const rest = tabs.filter((tab) => !tab.pinned);
  return [...pinned, ...rest];
}

export const useExplorerStore = create<ExplorerState>((set, get) => ({
  root: readStoredRoot(),
  expanded: new Set<string>(),
  openPath: null,
  openTabs: [],
  back: [],
  forward: [],
  selection: null,
  highlight: null,
  aliases: {},
  editing: false,
  wrap: readBoolean(WRAP_KEY, true),

  setRoot: (root) => {
    void get().switchRoot(root);
  },

  switchRoot: (root) => {
    if (root?.root === get().root?.root) return Promise.resolve(true);
    return afterUnsaved(
      get(),
      () => {
        write(ROOT_KEY, root ? root.root : null);
        // Paths are relative to the root, so nothing about the old view carries over.
        set({
          root,
          expanded: new Set(),
          openPath: null,
          openTabs: [],
          back: [],
          forward: [],
          selection: null,
          highlight: null,
          aliases: {},
          editing: false,
        });
      },
      'folder',
    );
  },

  syncRootName: (rootPath, name) => {
    const current = get().root;
    if (current?.root !== rootPath || current.name === name) return;
    set({ root: { root: current.root, name } });
  },

  toggleExpanded: (path) => {
    const expanded = new Set(get().expanded);
    if (expanded.has(path)) expanded.delete(path);
    else expanded.add(path);
    set({ expanded });
  },

  setExpanded: (path, open) => {
    if (get().expanded.has(path) === open) return;
    const expanded = new Set(get().expanded);
    if (open) expanded.add(path);
    else expanded.delete(path);
    set({ expanded });
  },

  openFile: (cited, options) => {
    const path = get().aliases[cited] ?? cited;
    const preview = options?.preview ?? false;
    if (get().openPath === path) {
      if (!preview) {
        const currentTabs = get().openTabs;
        const nextTabs = upsertTab(currentTabs, path, false);
        if (nextTabs !== currentTabs) set({ openTabs: nextTabs });
      }
      return;
    }
    void afterUnsaved(get(), () =>
      set((state) => ({
        ...leaving(state),
        openPath: path,
        openTabs: upsertTab(state.openTabs, path, preview),
        selection: null,
        highlight: null,
      })),
    );
  },

  showFile: (cited) => {
    const state = get();
    const path = state.aliases[cited] ?? cited;
    const expanded = withAncestors(state.expanded, path);
    if (state.openPath === path) {
      const nextTabs = upsertTab(state.openTabs, path, false);
      if (expanded !== state.expanded || nextTabs !== state.openTabs) {
        set({ expanded, openTabs: nextTabs });
      }
      return;
    }
    void afterUnsaved(get(), () =>
      set((current) => ({
        ...leaving(current),
        expanded: withAncestors(current.expanded, path),
        openPath: path,
        openTabs: upsertTab(current.openTabs, path, false),
        selection: null,
        highlight: null,
      })),
    );
  },

  pinTab: (path) => {
    set((state) => ({
      openTabs: state.openTabs.map((tab) => (tab.path === path ? { ...tab, preview: false } : tab)),
    }));
  },

  togglePinTab: (path) => {
    set((state) => ({
      openTabs: orderTabs(
        state.openTabs.map((tab) =>
          tab.path === path ? { ...tab, pinned: !tab.pinned, preview: false } : tab,
        ),
      ),
    }));
  },

  closeTab: (path) => {
    const state = get();
    const index = state.openTabs.findIndex((tab) => tab.path === path);
    if (index < 0) return;
    const doClose = () => {
      set((current) => {
        const idx = current.openTabs.findIndex((tab) => tab.path === path);
        if (idx < 0) return current;
        const remaining = current.openTabs.filter((tab) => tab.path !== path);
        if (current.openPath !== path) {
          return { openTabs: remaining };
        }
        const nextOpen = remaining[Math.min(idx, remaining.length - 1)]?.path ?? null;
        return {
          openTabs: remaining,
          openPath: nextOpen,
          selection: null,
          highlight: null,
        };
      });
    };
    if (state.openPath === path) {
      void afterUnsaved(state, doClose, 'file');
    } else {
      doClose();
    }
  },

  goBack: () => {
    if (!get().back[get().back.length - 1]) return;
    void afterUnsaved(get(), () => {
      const { back, forward, openPath, expanded, openTabs } = get();
      const path = back[back.length - 1];
      if (!path) return;
      set({
        back: back.slice(0, -1),
        forward: openPath ? [...forward, openPath] : forward,
        openPath: path,
        openTabs: upsertTab(openTabs, path, false),
        expanded: withAncestors(expanded, path),
        selection: null,
        highlight: null,
      });
    });
  },

  goForward: () => {
    if (!get().forward[get().forward.length - 1]) return;
    void afterUnsaved(get(), () => {
      const { back, forward, openPath, expanded, openTabs } = get();
      const path = forward[forward.length - 1];
      if (!path) return;
      set({
        back: openPath ? [...back, openPath] : back,
        forward: forward.slice(0, -1),
        openPath: path,
        openTabs: upsertTab(openTabs, path, false),
        expanded: withAncestors(expanded, path),
        selection: null,
        highlight: null,
      });
    });
  },

  retarget: (from, to) => {
    const { openPath, openTabs, highlight, expanded, aliases } = get();
    if (openPath !== from || from === to) return;
    // A remembered file that has since gone points its citers at the new one.
    const remembered = Object.fromEntries(
      Object.entries(aliases).map(([cited, file]) => [cited, file === from ? to : file]),
    );
    const hasTo = openTabs.some((tab) => tab.path === to);
    const nextTabs = hasTo
      ? openTabs.filter((tab) => tab.path !== from)
      : openTabs.map((tab) => (tab.path === from ? { ...tab, path: to } : tab));
    set({
      openPath: to,
      openTabs: nextTabs,
      expanded: withAncestors(expanded, to),
      highlight: highlight?.path === from ? { ...highlight, path: to } : highlight,
      aliases: { ...remembered, [from]: to },
    });
  },

  setSelection: (selection) => set({ selection }),

  setEditing: (editing) =>
    set((state) => ({
      editing,
      openTabs:
        editing && state.openPath
          ? state.openTabs.map((tab) => (tab.path === state.openPath ? { ...tab, preview: false } : tab))
          : state.openTabs,
    })),

  toggleWrap: () => {
    const wrap = !get().wrap;
    write(WRAP_KEY, wrap);
    set({ wrap });
  },

  reveal: (cited, range) => {
    const path = get().aliases[cited] ?? cited;
    const apply = () => {
      const expanded = new Set(get().expanded);
      for (const dir of ancestors(path)) expanded.add(dir);
      nonce += 1;
      set({
        expanded,
        openTabs: upsertTab(get().openTabs, path, false),
        // A selection belongs to the file it was made in.
        ...(get().openPath === path ? {} : { ...leaving(get()), openPath: path, selection: null }),
        highlight: { path, range, nonce },
      });
    };
    // Lines of the file already open light up in place; another file replaces it.
    if (get().openPath === path) {
      navToken += 1;
      apply();
    } else {
      void afterUnsaved(get(), apply);
    }
  },
}));

export const explorerStore = useExplorerStore;

/**
 * What a turn from an Explorer conversation tells the model is on screen.
 * Null when nothing is open, so the backend does not get an empty focus.
 */
export function currentExplorerFocus(): ExplorerFocus | null {
  const { openPath, selection } = useExplorerStore.getState();
  if (!openPath) return null;
  return { openPath, selection };
}

// Chat reaches the Explorer only through this host: a turn from a folder's
// thread carries the focus while the Explorer shows that folder, and an
// answer's line references open here.
setFolderThreadHost({
  focusFor: (root) => (useExplorerStore.getState().root?.root === root ? currentExplorerFocus() : null),
  reveal: (path, range) => useExplorerStore.getState().reveal(path, range),
  openFile: (path) => useExplorerStore.getState().openFile(path),
});
