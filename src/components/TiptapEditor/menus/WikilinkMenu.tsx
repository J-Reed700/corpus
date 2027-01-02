import { useCallback, useContext, useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react';

import { QueryClientContext, useQuery } from '@tanstack/react-query';
import { BookOpen, FileText } from 'lucide-react';
import { createPortal } from 'react-dom';

import { useApi } from '@/contexts/ApiContext';
import { WORKSPACE_NOTES_QUERY_KEY } from '@/lib/query/queryClient';
import { LIBRARY_DOCUMENTS_QUERY_KEY } from '@/shared/queryKeys/libraryKeys';
import type { WorkspaceNote } from '@/types/api/dailyNotes';
import type { DocumentMetadata } from '@/types/domain/fileBrowser';

import {
  WIKILINK_SUGGEST_PLUGIN_KEY,
  type WikilinkSuggestKey,
  type WikilinkSuggestState,
} from '../extensions/wikilink';

import type { Editor } from '@tiptap/react';

export interface WikilinkSuggestionItem {
  id: string;
  title: string;
  kind: 'note' | 'document';
  subtitle?: string;
}

export interface WikilinkHandlers {
  onStateChange: (_state: WikilinkSuggestState | null) => void;
  onKeyDown: (_key: WikilinkSuggestKey) => boolean;
}

interface WikilinkMenuProps {
  editor: Editor;
  handlersRef: React.MutableRefObject<WikilinkHandlers>;
  /** Optional explicit suggestions override (used by tests or custom hosts). */
  suggestions?: WikilinkSuggestionItem[];
}

const VIEWPORT_MARGIN = 8;
const MENU_OFFSET = 6;

function filterWikilinkSuggestions(
  items: readonly WikilinkSuggestionItem[],
  query: string,
): WikilinkSuggestionItem[] {
  const needle = query.trim().toLowerCase();
  if (!needle) return items.slice(0, 20);

  const prefix: WikilinkSuggestionItem[] = [];
  const substring: WikilinkSuggestionItem[] = [];

  for (const item of items) {
    const titleLower = item.title.toLowerCase();
    if (titleLower.startsWith(needle)) {
      prefix.push(item);
    } else if (titleLower.includes(needle)) {
      substring.push(item);
    }
  }

  return [...prefix, ...substring].slice(0, 20);
}

function CachedSuggestionsFetcher({
  enabled,
  onSuggestions,
}: {
  enabled: boolean;
  onSuggestions: (_items: WikilinkSuggestionItem[]) => void;
}) {
  const api = useApi();

  const notesQuery = useQuery<WorkspaceNote[]>({
    queryKey: [...WORKSPACE_NOTES_QUERY_KEY, 'list', null],
    queryFn: async () => {
      if (typeof api.listWorkspaceNotes !== 'function') return [];
      const res = await api.listWorkspaceNotes();
      return res.ok ? res.data.notes : [];
    },
    enabled,
    staleTime: 30_000,
  });

  const docsQuery = useQuery<DocumentMetadata[]>({
    queryKey: LIBRARY_DOCUMENTS_QUERY_KEY,
    queryFn: async () => {
      if (typeof api.listAllDocuments !== 'function') return [];
      const res = await api.listAllDocuments();
      return res.ok ? res.data : [];
    },
    enabled,
    staleTime: 30_000,
  });

  const combined = useMemo<WikilinkSuggestionItem[]>(() => {
    const seen = new Set<string>();
    const items: WikilinkSuggestionItem[] = [];

    for (const note of notesQuery.data ?? []) {
      const title = note.title?.trim();
      if (!title) continue;
      const key = `note:${title.toLowerCase()}`;
      if (seen.has(key)) continue;
      seen.add(key);
      items.push({ id: `note:${note.id}`, title, kind: 'note' });
    }

    for (const doc of docsQuery.data ?? []) {
      const title = doc.fileName?.trim();
      if (!title) continue;
      const key = `doc:${title.toLowerCase()}`;
      if (seen.has(key)) continue;
      seen.add(key);
      items.push({
        id: `doc:${doc.id}`,
        title,
        kind: 'document',
        subtitle: doc.typeBucket || undefined,
      });
    }

    return items;
  }, [docsQuery.data, notesQuery.data]);

  useEffect(() => {
    onSuggestions(combined);
  }, [combined, onSuggestions]);

  return null;
}

/**
 * Live `[[` wikilink autocomplete popup querying workspace notes and library
 * documents through TanStack Query's shared cache.
 */
export function WikilinkMenu({ editor, handlersRef, suggestions }: WikilinkMenuProps) {
  const queryClient = useContext(QueryClientContext);
  const [state, setState] = useState<WikilinkSuggestState | null>(null);
  const [activeIndex, setActiveIndex] = useState(0);
  const [queriedSuggestions, setQueriedSuggestions] = useState<WikilinkSuggestionItem[]>([]);

  const menuRef = useRef<HTMLDivElement>(null);
  const stateRef = useRef<WikilinkSuggestState | null>(null);
  const activeIndexRef = useRef(0);

  const sourceItems = suggestions ?? queriedSuggestions;
  const items = useMemo(
    () => (state ? filterWikilinkSuggestions(sourceItems, state.query) : []),
    [sourceItems, state],
  );
  const itemsRef = useRef(items);

  useLayoutEffect(() => {
    itemsRef.current = items;
    stateRef.current = state;
    activeIndexRef.current = activeIndex;
  }, [activeIndex, items, state]);

  useEffect(() => {
    setActiveIndex(0);
  }, [state?.query]);

  const commitItem = useCallback(
    (item: WikilinkSuggestionItem, range: WikilinkSuggestState) => {
      const docSize = editor.state.doc.content.size;
      const afterSlice = editor.state.doc.textBetween(
        range.to,
        Math.min(docSize, range.to + 2),
        '',
        '',
      );
      const replaceTo = afterSlice === ']]' ? range.to + 2 : range.to;
      editor
        .chain()
        .focus()
        .deleteRange({ from: range.from, to: replaceTo })
        .insertContent(`[[${item.title}]]`)
        .run();
      setState(null);
    },
    [editor],
  );

  useLayoutEffect(() => {
    handlersRef.current = {
      onStateChange: (next) => setState(next),
      onKeyDown: (key) => {
        const current = stateRef.current;
        const list = itemsRef.current;
        if (!current) return false;

        if (key === 'Escape') {
          const { view } = editor;
          view.dispatch(view.state.tr.setMeta(WIKILINK_SUGGEST_PLUGIN_KEY, 'dismiss'));
          setState(null);
          return true;
        }
        if (list.length === 0) return false;

        if (key === 'ArrowDown') {
          setActiveIndex((index) => (index + 1) % list.length);
          return true;
        }
        if (key === 'ArrowUp') {
          setActiveIndex((index) => (index - 1 + list.length) % list.length);
          return true;
        }
        const item = list[activeIndexRef.current] ?? list[0];
        if (!item) return false;
        commitItem(item, current);
        return true;
      },
    };
  }, [commitItem, editor, handlersRef]);

  useLayoutEffect(() => {
    const node = menuRef.current;
    if (!node || !state) return;
    const coords = editor.view.coordsAtPos(state.from);
    const rect = node.getBoundingClientRect();

    let left = coords.left;
    let top = coords.bottom + MENU_OFFSET;
    if (left + rect.width > window.innerWidth - VIEWPORT_MARGIN) {
      left = Math.max(VIEWPORT_MARGIN, window.innerWidth - rect.width - VIEWPORT_MARGIN);
    }
    if (top + rect.height > window.innerHeight - VIEWPORT_MARGIN) {
      top = Math.max(VIEWPORT_MARGIN, coords.top - rect.height - MENU_OFFSET);
    }
    node.style.left = `${left}px`;
    node.style.top = `${top}px`;
  }, [editor, state, items.length]);

  const shouldFetch = Boolean(state && !suggestions && queryClient);

  return (
    <>
      {shouldFetch ? (
        <CachedSuggestionsFetcher enabled={shouldFetch} onSuggestions={setQueriedSuggestions} />
      ) : null}
      {state && items.length > 0 && typeof document !== 'undefined'
        ? createPortal(
            <div
              ref={menuRef}
              role="listbox"
              aria-label="Link to note or document"
              className="tiptap-slash-menu max-h-64 w-64 overflow-y-auto"
              style={{ position: 'fixed', left: 0, top: 0 }}
            >
              {items.map((item, index) => (
                <button
                  key={item.id}
                  type="button"
                  role="option"
                  aria-selected={index === activeIndex}
                  onMouseEnter={() => setActiveIndex(index)}
                  onMouseDown={(event) => {
                    event.preventDefault();
                    commitItem(item, state);
                  }}
                  className={`tiptap-slash-item justify-between ${index === activeIndex ? 'is-active' : ''}`}
                >
                  <span className="flex min-w-0 items-center gap-2">
                    {item.kind === 'note' ? (
                      <FileText className="h-3.5 w-3.5 shrink-0 text-accent" strokeWidth={1.75} />
                    ) : (
                      <BookOpen className="h-3.5 w-3.5 shrink-0 text-text-muted" strokeWidth={1.75} />
                    )}
                    <span className="truncate">{item.title}</span>
                  </span>
                  <span className="shrink-0 text-xxs text-text-muted">
                    {item.kind === 'note' ? 'Note' : item.subtitle ?? 'Doc'}
                  </span>
                </button>
              ))}
            </div>,
            document.body,
          )
        : null}
    </>
  );
}
