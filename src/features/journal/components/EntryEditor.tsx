import { useCallback, useContext, useEffect, useMemo, useRef, useState } from 'react';

import { QueryClientContext, useQuery } from '@tanstack/react-query';
import { FileText, Link2, PanelRight, PanelRightClose } from 'lucide-react';

import { TiptapEditor, type SelectionAction } from '@/components/TiptapEditor';
import { Tooltip, TooltipContent, TooltipTrigger } from '@/components/ui';
import { useApi } from '@/contexts/ApiContext';
import { workspaceNotesQueryOptions } from '@/features/journal/api/queries';
import { EntryActionRail } from '@/features/journal/components/EntryActionRail';
import { EntryFromConversation } from '@/features/journal/components/EntryFromConversation';
import { EntryHeader } from '@/features/journal/components/EntryHeader';
import { EntryHighlightsStrip } from '@/features/journal/components/EntryHighlightsStrip';
import { JournalContextRail } from '@/features/journal/components/JournalContextRail';
import { useJournalEditorContext } from '@/features/journal/components/JournalEditorContext';
import { JournalFormattingPill } from '@/features/journal/components/JournalFormattingPill';
import { journalCitationMap, toJournalCitationSource } from '@/features/journal/model/journalCitationSources';
import {
  type CitationHover,
  CitationHoverCard,
  fromDocumentMetadata,
  SourceCitations,
  useReaderStore,
} from '@/features/reading';
import { FilePreviewModal } from '@/features/reading/viewers';
import { useAppNavigate } from '@/hooks/app/useAppNavigate';
import { useMediaQuery } from '@/hooks/ui/useMediaQuery';
import { cn } from '@/lib/dom/utils';
import { useLocalStorageFlag } from '@/shared/hooks/useLocalStorageFlag';
import { LIBRARY_DOCUMENTS_QUERY_KEY } from '@/shared/queryKeys/libraryKeys';
import { locatorFromSource } from '@/shared/sources/passageLocator';
import type { WorkspaceNote } from '@/types/api/dailyNotes';
import type { SourceWithMetadata } from '@/types/domain/conversation';
import type { DocumentMetadata } from '@/types/domain/fileBrowser';

import type { Editor } from '@tiptap/react';

import './journal-editor.css';

const CONTEXT_RAIL_KEY = 'journal.contextRail.open';

const WIKILINK_PATTERN = /\[\[([^\]|#]+)(?:#[^\]|]+)?(?:\|[^\]]+)?\]\]/g;

interface BacklinkEntry {
  note: WorkspaceNote;
  kind: 'wikilink' | 'citation';
  snippet: string;
}

function findBacklinks(
  activeNote: WorkspaceNote | null,
  activeTitle: string | null,
  allNotes: readonly WorkspaceNote[],
): BacklinkEntry[] {
  if (!activeNote || allNotes.length === 0) return [];

  const titleCandidates = new Set(
    [activeNote.title, activeTitle]
      .map((value) => value?.trim().toLowerCase() ?? '')
      .filter(Boolean),
  );
  const activeSourceKeys = new Set(
    (activeNote.sources ?? [])
      .map((source) => source.documentId || source.filePath || '')
      .filter(Boolean),
  );

  const results: BacklinkEntry[] = [];
  for (const candidate of allNotes) {
    if (candidate.id === activeNote.id) continue;
    const content = candidate.content ?? '';

    let wikilinkSnippet: string | null = null;
    if (titleCandidates.size > 0 && content.includes('[[')) {
      WIKILINK_PATTERN.lastIndex = 0;
      let match: RegExpExecArray | null;
      while ((match = WIKILINK_PATTERN.exec(content)) !== null) {
        const target = match[1]?.trim().toLowerCase() ?? '';
        if (titleCandidates.has(target)) {
          const start = Math.max(0, match.index - 45);
          const end = Math.min(content.length, match.index + match[0].length + 55);
          const rawSnippet = content.slice(start, end).replace(/\s+/g, ' ').trim();
          wikilinkSnippet = `${start > 0 ? '…' : ''}${rawSnippet}${end < content.length ? '…' : ''}`;
          break;
        }
      }
    }

    if (wikilinkSnippet) {
      results.push({ note: candidate, kind: 'wikilink', snippet: wikilinkSnippet });
      continue;
    }

    if (activeSourceKeys.size > 0 && candidate.sources?.length) {
      const shared = candidate.sources.find((source) => {
        const key = source.documentId || source.filePath || '';
        return Boolean(key && activeSourceKeys.has(key));
      });
      if (shared) {
        results.push({
          note: candidate,
          kind: 'citation',
          snippet: `Shares citation: ${shared.fileName}`,
        });
      }
    }
  }

  return results;
}

function BacklinksQueryLoader({
  onNotesLoaded,
}: {
  onNotesLoaded: (_notes: WorkspaceNote[]) => void;
}) {
  const api = useApi();
  const query = useQuery({
    ...workspaceNotesQueryOptions(undefined, api),
    staleTime: 30_000,
  });

  useEffect(() => {
    if (query.data) {
      onNotesLoaded(query.data);
    }
  }, [onNotesLoaded, query.data]);

  return null;
}

function countWords(markdown: string): number {
  if (!markdown) return 0;
  const stripped = markdown
    .replace(/```[\s\S]*?```/g, ' ')
    .replace(/`[^`]*`/g, ' ')
    .replace(/!?\[[^\]]*\]\([^)]*\)/g, ' ')
    .replace(/[#>*_~`-]/g, ' ')
    .replace(/\s+/g, ' ')
    .trim();
  if (!stripped) return 0;
  return stripped.split(' ').filter(Boolean).length;
}

/**
 * The page and what sits beside it: a writing column on the desk, and a
 * context rail holding the picked conversation, the kept highlights and
 * Synthesize. The rail can be put away (⌘.) when the page wants the room.
 * Spec §5, §6.
 */
export function EntryEditor() {
  const {
    note: {
      activeNote,
      isLoadingNote,
      loadError,
      saveError,
      hasPendingChanges,
      isSaving,
      onSaveNow,
      onUpdateNoteContent,
    },
    highlights: {
      pinnedHighlightIds,
      onAddHighlight,
      onRemoveHighlight,
      onTogglePinnedHighlight,
    },
    page: {
      journalName,
      pageTitle,
      isDefaultPage,
      autoFocusTitle = false,
      onRenamePage,
      onOpenPage,
    },
    entries: {
      selectedEntry,
      selectedEntryMessages,
      selectedEntryLoading,
      pinnedEntryCount,
      deckCount,
      crossEntrySources,
      crossEntryLoading,
      scannedConversationCount,
      onJumpToEntry,
      onSynthesize,
      weekCandidates,
    },
    onNotify,
    openContextRequest = 0,
  } = useJournalEditorContext();
  const api = useApi();
  const queryClient = useContext(QueryClientContext);
  const navigate = useAppNavigate();
  const [cachedNotes, setCachedNotes] = useState<WorkspaceNote[]>([]);
  const editorContainerRef = useRef<HTMLDivElement | null>(null);
  const [tiptapEditor, setTiptapEditor] = useState<Editor | null>(null);
  const isCompactLayout = useMediaQuery('(max-width: 1023px)');
  // Default collapsed so the writing canvas opens with generous editorial
  // measure; users can toggle the Context Inspector any time via ⌘. or the
  // top-bar control.
  const [persistedRailOpen, setPersistedRailOpen] = useLocalStorageFlag(CONTEXT_RAIL_KEY, false);
  const [compactRailOpen, setCompactRailOpen] = useState(false);
  const railOpen = isCompactLayout ? compactRailOpen : persistedRailOpen;
  const [hover, setHover] = useState<CitationHover | null>(null);
  const seenOpenRequestRef = useRef(openContextRequest);
  useEffect(() => {
    if (seenOpenRequestRef.current === openContextRequest) return;
    seenOpenRequestRef.current = openContextRequest;
    if (openContextRequest > 0) {
      setPersistedRailOpen(true);
      setCompactRailOpen(true);
    }
  }, [openContextRequest, setPersistedRailOpen]);
  const readerSession = useReaderStore((state) => state.session);
  const openReader = useReaderStore((state) => state.open);
  const setReaderIndex = useReaderStore((state) => state.setIndex);
  const closeReader = useReaderStore((state) => state.close);
  const noteSources = useMemo(
    () => (activeNote?.sources ?? []).map((source, index) => toJournalCitationSource(source, activeNote?.citations?.[index])),
    [activeNote?.citations, activeNote?.sources],
  );
  const citationMap = useMemo(() => journalCitationMap(noteSources), [noteSources]);

  useEffect(() => {
    setHover(null);
  }, [activeNote?.id]);

  useEffect(() => {
    if (readerSession?.ownerKey.startsWith('journal:') && readerSession.ownerKey !== `journal:${activeNote?.id ?? ''}`) {
      closeReader();
    }
  }, [activeNote?.id, closeReader, readerSession?.ownerKey]);

  useEffect(() => () => {
    if (useReaderStore.getState().session?.ownerKey.startsWith('journal:')) closeReader();
  }, [closeReader]);

  const openJournalCitation = useCallback((number: number, occurrence: number | null = null) => {
    setHover(null);
    const source = citationMap.get(number);
    if (!source || !activeNote) return;
    const citations = [...citationMap.entries()].sort(([a], [b]) => a - b).map(([, value]) => value);
    const index = citations.findIndex((candidate) => candidate.citationId === number);
    openReader(`journal:${activeNote.id}`, citations, index, source.anchoredBy?.length ? null : occurrence);
  }, [activeNote, citationMap, openReader]);
  const handleCitationHover = useCallback((number: number, occurrence: number, rect: DOMRect) => {
    const source = citationMap.get(number);
    setHover({ number, occurrence: source?.anchoredBy?.length ? null : occurrence, rect });
  }, [citationMap]);
  const handleCitationLeave = useCallback(() => {
    setHover(null);
  }, []);
  // The page on screen, so a slow lookup does not act on one the reader left.
  const shownNoteId = useRef<string | null>(null);
  useEffect(() => {
    shownNoteId.current = activeNote?.id ?? null;
    return () => {
      shownNoteId.current = null;
    };
  }, [activeNote?.id]);
  // The link clicked last: a slower lookup for one clicked before it gives way.
  const latestWikilink = useRef(0);
  const handleWikilinkClick = useCallback((rawTitle: string) => {
    const target = rawTitle.split('|')[0]?.split('#')[0]?.trim() ?? '';
    if (!target || !activeNote) return;
    const needle = target.toLowerCase();
    const click = ++latestWikilink.current;
    const left = () => shownNoteId.current !== activeNote.id || latestWikilink.current !== click;

    void (async () => {
      let notes: WorkspaceNote[] | null = null;
      if (queryClient) {
        try {
          notes = await queryClient.fetchQuery({
            ...workspaceNotesQueryOptions(undefined, api),
            staleTime: 30_000,
          });
        } catch {
          notes = null;
        }
      } else {
        const notesResult = await api.listWorkspaceNotes();
        if (notesResult.ok) {
          notes = notesResult.data.notes;
        }
      }
      if (left()) return;
      if (notes) {
        const named = notes.filter((note) => note.title.trim().toLowerCase() === needle);
        // Journals can hold pages of the same name: this one's own comes first.
        const matchedNote = named.find((note) => note.journalId === activeNote.journalId) ?? named[0];
        if (matchedNote) {
          if (matchedNote.journalId === activeNote.journalId) {
            onOpenPage(matchedNote.id);
            return;
          }
          const params = new URLSearchParams({ noteId: matchedNote.id });
          if (matchedNote.journalId) {
            params.set('journalSpaceId', matchedNote.journalId);
          }
          navigate(`/journals?${params.toString()}`);
          return;
        }
      }

      let docs: DocumentMetadata[] | null = null;
      if (queryClient) {
        try {
          docs = await queryClient.fetchQuery<DocumentMetadata[]>({
            queryKey: LIBRARY_DOCUMENTS_QUERY_KEY,
            queryFn: async () => {
              const res = await api.listAllDocuments();
              if (!res.ok) throw new Error(res.error);
              return res.data;
            },
            staleTime: 30_000,
          });
        } catch {
          docs = null;
        }
      } else {
        const docsResult = await api.listAllDocuments();
        if (docsResult.ok) {
          docs = docsResult.data;
        }
      }
      if (left()) return;
      if (docs) {
        const matchedDoc = docs.find((doc) => {
          const name = doc.fileName.trim().toLowerCase();
          const stem = name.replace(/\.[^.]+$/, '');
          return name === needle || stem === needle;
        });
        if (matchedDoc) {
          const { source } = fromDocumentMetadata(matchedDoc);
          openReader(`journal:${activeNote.id}`, [source], 0, null, { citing: false });
          return;
        }
      }

      onNotify('info', `No note or document named “${target}” was found.`);
    })();
  }, [activeNote, api, navigate, onNotify, onOpenPage, openReader, queryClient]);
  const openJournalSource = useCallback((clickedSource: SourceWithMetadata, _occurrence?: number | null, chunkId?: string) => {
    if (!activeNote) return;
    const source = noteSources.find((candidate) => candidate.citationId === clickedSource.citationId) ?? clickedSource;
    if (!chunkId || chunkId === source.chunkId) {
      openJournalCitation(source.citationId ?? 0);
      return;
    }
    const excerpt = source.chunkExcerpts?.find((chunk) => chunk.chunkId === chunkId);
    if (!excerpt) {
      openJournalCitation(source.citationId ?? 0);
      return;
    }
    const citations = [...citationMap.entries()].sort(([a], [b]) => a - b).map(([, value]) => value);
    const index = citations.findIndex((candidate) => candidate.citationId === source.citationId);
    // The shared reader resolves the selected passage from source metadata.
    const selected = {
      ...source,
      chunkId: excerpt.chunkId,
      content: excerpt.excerpt,
      excerpt: excerpt.excerpt,
      section: excerpt.section ?? source.section,
      pageNumber: excerpt.pageNumber ?? source.pageNumber,
      ...(source.anchoredBy?.length
        ? {
            anchoredBy: [
              {
                occurrence: 0,
                relation: source.anchoredBy[0]!.relation,
                anchors: excerpt.excerpt ? [{ exact: excerpt.excerpt, span: null }] : source.anchoredBy[0]!.anchors,
              },
            ],
          }
        : {}),
    };
    if (index < 0) return;
    citations[index] = selected;
    openReader(`journal:${activeNote.id}`, citations, index, null);
  }, [activeNote, citationMap, noteSources, openJournalCitation, openReader]);

  useEffect(() => {
    if (isCompactLayout) setCompactRailOpen(false);
  }, [isCompactLayout]);

  const toggleRail = useCallback(() => {
    if (isCompactLayout) {
      const next = !compactRailOpen;
      setCompactRailOpen(next);
      setPersistedRailOpen(next);
      return;
    }
    setPersistedRailOpen((open) => !open);
  }, [compactRailOpen, isCompactLayout, setPersistedRailOpen]);

  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      if ((event.metaKey || event.ctrlKey) && !event.shiftKey && !event.altKey && event.key === '.') {
        event.preventDefault();
        toggleRail();
      }
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [toggleRail]);

  const date = useMemo(() => {
    if (activeNote?.updatedAt) {
      const d = new Date(activeNote.updatedAt);
      if (!Number.isNaN(d.getTime())) return d;
    }
    return new Date();
  }, [activeNote?.updatedAt]);

  const wordCount = useMemo(() => countWords(activeNote?.content ?? ''), [activeNote?.content]);

  // The Journal's one capture verb rides in the editor's selection toolbar so a
  // selection never grows a second floating bar.
  const selectionActions = useMemo<SelectionAction[]>(
    () => [
      {
        id: 'journal.highlight',
        label: 'Save highlight',
        onSelect: (text) => onAddHighlight(text),
      },
    ],
    [onAddHighlight],
  );

  const backlinks = useMemo(
    () => findBacklinks(activeNote, pageTitle, cachedNotes),
    [activeNote, cachedNotes, pageTitle],
  );

  const openBacklinkNote = useCallback(
    (targetNote: WorkspaceNote) => {
      if (!activeNote) return;
      if (targetNote.journalId === activeNote.journalId) {
        onOpenPage(targetNote.id);
        return;
      }
      const params = new URLSearchParams({ noteId: targetNote.id });
      if (targetNote.journalId) {
        params.set('journalSpaceId', targetNote.journalId);
      }
      navigate(`/journals?${params.toString()}`);
    },
    [activeNote, navigate, onOpenPage],
  );

  const ready = !loadError && !isLoadingNote && Boolean(activeNote);
  const contextItemCount =
    (activeNote?.highlights.length ?? 0) +
    noteSources.length +
    backlinks.length +
    (selectedEntry ? 1 : 0);

  return (
    <main className="relative flex min-h-0 min-w-0 flex-1 bg-bg">
      {queryClient && ready ? <BacklinksQueryLoader onNotesLoaded={setCachedNotes} /> : null}
      <div className="relative flex min-h-0 min-w-0 flex-1 flex-col">
        <div className="relative flex min-h-0 min-w-0 flex-1 flex-col overflow-y-auto [scrollbar-gutter:stable]">
          <div className="journal-editorial-sheet flex w-full flex-1 flex-col pb-16">
            {loadError ? (
              <p className="mx-auto w-full max-w-[740px] px-8 pt-8 text-sm text-danger-fg lg:px-14">{loadError}</p>
            ) : isLoadingNote || !activeNote ? (
              <p className="mx-auto w-full max-w-[740px] px-8 pt-8 text-sm text-text-muted lg:px-14">Loading journal…</p>
            ) : (
              <>
                <EntryHeader
                  date={date}
                  journalName={journalName}
                  pageId={activeNote.id}
                  pageTitle={isDefaultPage ? null : pageTitle}
                  autoFocusTitle={autoFocusTitle}
                  onRename={onRenamePage}
                  wordCount={wordCount}
                  lastEditedAt={activeNote.updatedAt}
                  hasPendingChanges={hasPendingChanges}
                  isSaving={isSaving}
                  saveError={saveError}
                  onRetrySave={onSaveNow}
                  toolbar={<JournalFormattingPill editor={tiptapEditor} />}
                  actions={
                    <Tooltip>
                      <TooltipTrigger asChild>
                        <button
                          type="button"
                          onClick={toggleRail}
                          aria-label={railOpen ? 'Hide context inspector' : 'Show conversation and highlights'}
                          aria-expanded={railOpen}
                          className={cn(
                            'pressable inline-flex h-7 items-center gap-1.5 rounded-lg border px-2 text-xs font-medium transition-colors duration-fast focus-visible:outline-hidden focus-visible:ring-2 focus-visible:ring-ring',
                            railOpen
                              ? 'border-accent/30 bg-accent-muted text-accent shadow-sm'
                              : 'border-border-subtle bg-surface text-text-secondary shadow-sm hover:border-border-default hover:text-text-primary',
                          )}
                        >
                          {railOpen ? (
                            <PanelRightClose className="h-3.5 w-3.5" strokeWidth={1.75} aria-hidden="true" />
                          ) : (
                            <PanelRight className="h-3.5 w-3.5" strokeWidth={1.75} aria-hidden="true" />
                          )}
                          <span className="hidden sm:inline">Context</span>
                          {contextItemCount > 0 ? (
                            <span className="inline-flex h-4 min-w-4 items-center justify-center rounded-full bg-[hsl(var(--text-primary)/0.08)] px-1 text-xxs font-medium tabular-nums text-text-secondary">
                              {contextItemCount}
                            </span>
                          ) : null}
                        </button>
                      </TooltipTrigger>
                      <TooltipContent>
                        <span className="inline-flex items-center gap-2">
                          <span>{railOpen ? 'Hide context inspector' : 'Show conversation and highlights'}</span>
                          <kbd className="font-mono text-xxs opacity-70">⌘.</kbd>
                        </span>
                      </TooltipContent>
                    </Tooltip>
                  }
                />
                <div
                  ref={editorContainerRef}
                  className="journal-editorial-prose mx-auto min-h-[52vh] w-full max-w-[740px] flex-1 px-8 font-serif text-lg font-normal leading-[1.85] text-text-primary lg:px-14"
                >
                  <TiptapEditor
                    value={activeNote.content ?? ''}
                    onChange={onUpdateNoteContent}
                    onEditorReady={setTiptapEditor}
                    ariaLabel="Journal entry"
                    placeholder="A thought, a question, a place to begin…"
                    selectionActions={selectionActions}
                    citationNumbers={[...citationMap.keys()]}
                    onCitationClick={openJournalCitation}
                    onCitationHover={handleCitationHover}
                    onCitationLeave={handleCitationLeave}
                    onWikilinkClick={handleWikilinkClick}
                  />
                </div>
                <CitationHoverCard hover={hover} source={hover ? citationMap.get(hover.number) ?? null : null} />
              </>
            )}
          </div>
        </div>

        {ready && activeNote ? (
          <div className="shrink-0 border-t border-border-subtle bg-bg">
            <div className="mx-auto w-full max-w-[740px] min-w-0 px-8 py-2.5 lg:px-14">
              <EntryActionRail
                selectedEntryId={selectedEntry?.id ?? null}
                pinnedCount={pinnedEntryCount}
                deckCount={deckCount}
                onSynthesize={onSynthesize}
                disabled={!activeNote}
                weekCandidates={weekCandidates}
              />
            </div>
          </div>
        ) : null}
      </div>

      {ready && activeNote && railOpen ? (
        <JournalContextRail
          selectedEntryId={selectedEntry?.id ?? null}
          highlightCount={activeNote.highlights.length}
          sourceCount={noteSources.length}
          backlinkCount={backlinks.length}
          onClose={toggleRail}
          conversation={
            <EntryFromConversation
              embedded
              entry={selectedEntry}
              messages={selectedEntryMessages}
              isLoading={selectedEntryLoading}
              crossEntrySources={crossEntrySources}
              crossEntryLoading={crossEntryLoading}
              scannedConversationCount={scannedConversationCount}
              onJumpToEntry={onJumpToEntry}
              onNotify={onNotify}
            />
          }
          highlights={
            <EntryHighlightsStrip
              embedded
              highlights={activeNote.highlights}
              pinnedIds={pinnedHighlightIds}
              onAddHighlight={onAddHighlight}
              onRemoveHighlight={onRemoveHighlight}
              onTogglePinned={onTogglePinnedHighlight}
              editorContainerRef={editorContainerRef}
              showFloatingToolbar={false}
            />
          }
          sources={
            noteSources.length === 0 ? (
              <div className="px-1 py-10 text-center">
                <p className="text-ui font-medium text-text-secondary">No sources saved yet</p>
                <p className="mx-auto mt-1 max-w-[230px] text-xs leading-relaxed text-text-muted">
                  Sources attached to journal syntheses will appear here.
                </p>
              </div>
            ) : (
              <section aria-label="Saved sources">
                <h3 className="mb-2 font-sans text-sm font-semibold text-text-primary">Sources & citations</h3>
                <p className="mb-4 text-xs leading-relaxed text-text-muted">
                  Select a source here or a citation in the page text to open its passage.
                </p>
                <SourceCitations
                  sources={noteSources}
                  onViewSource={openJournalSource}
                />
              </section>
            )
          }
          backlinks={
            backlinks.length === 0 ? (
              <div className="px-1 py-10 text-center">
                <Link2 className="mx-auto mb-3 h-5 w-5 text-text-muted" strokeWidth={1.5} />
                <p className="text-ui font-medium text-text-secondary">No backlinks yet</p>
                <p className="mx-auto mt-1 max-w-[230px] text-xs leading-relaxed text-text-muted">
                  Notes that reference this page via [[wikilinks]] or share cited sources will appear here.
                </p>
              </div>
            ) : (
              <section aria-label="Backlinks to this page">
                <h3 className="mb-2 font-sans text-sm font-semibold text-text-primary">
                  Linked mentions
                </h3>
                <ul className="space-y-2">
                  {backlinks.map(({ note, kind, snippet }) => (
                    <li key={note.id}>
                      <button
                        type="button"
                        onClick={() => openBacklinkNote(note)}
                        className="group flex w-full flex-col gap-1 rounded-lg border border-border-subtle bg-surface px-3 py-2.5 text-left transition-colors duration-fast hover:border-border-default hover:bg-surface-raised focus-visible:outline-hidden focus-visible:ring-2 focus-visible:ring-ring"
                      >
                        <span className="flex items-center gap-1.5 text-xs font-semibold text-text-primary">
                          {kind === 'wikilink' ? (
                            <Link2 className="h-3 w-3 shrink-0 text-accent" strokeWidth={1.75} aria-hidden="true" />
                          ) : (
                            <FileText className="h-3 w-3 shrink-0 text-text-muted" strokeWidth={1.75} aria-hidden="true" />
                          )}
                          <span className="truncate">{note.title || 'Untitled page'}</span>
                        </span>
                        <span className="line-clamp-2 text-xs leading-relaxed text-text-secondary">
                          {snippet}
                        </span>
                      </button>
                    </li>
                  ))}
                </ul>
              </section>
            )
          }
        />
      ) : null}
      {readerSession?.ownerKey === `journal:${activeNote?.id ?? ''}` ? (
        <FilePreviewModal
          isOpen
          presentation="reading-pane"
          onClose={closeReader}
          source={readerSession.citations[readerSession.index] ?? null}
          initialLocator={readerSession.citations[readerSession.index]
            ? locatorFromSource(readerSession.citations[readerSession.index]!, readerSession.citations[readerSession.index]!.chunkId)
            : null}
          citations={readerSession.citations}
          citationIndex={readerSession.index}
          onCitationIndexChange={setReaderIndex}
          ownerKey={readerSession.ownerKey}
          occurrence={readerSession.occurrence}
          citationContent={activeNote?.content ?? ''}
        />
      ) : null}
    </main>
  );
}
