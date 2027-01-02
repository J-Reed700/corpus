import { useCallback, useEffect, useMemo, useRef, useState, type KeyboardEvent as ReactKeyboardEvent } from 'react'

import { keepPreviousData, useQuery } from '@tanstack/react-query'
import { Command } from 'cmdk'
import { Bookmark, Clock, FileText, Hash, Layers, Search, Sparkles, Terminal } from 'lucide-react'

import { Dialog, DialogContent, DialogTitle } from '@/components/ui/primitives/dialog'
import { isMacOS } from '@/config/shortcuts'
import { useApi } from '@/contexts/ApiContext'
import { useClearCacheMutation } from '@/features/cache'
import { chooseFiles, chooseFolder, fetchDocument, openFilePath, useAddToLibrary } from '@/features/files'
import type { RecentItem } from '@/features/palette/hooks/useCommandPalette'
import {
  parsePaletteQuery,
  rankPaletteItems,
  readFrecency,
  recordCommandUsage,
  type FrecencyMap,
  type PaletteMode,
} from '@/features/palette/model/fuzzyRank'
import { fromDocumentMetadata, fromSearchResult, type ResolvedReaderTarget } from '@/features/reading'
import { quickSearchDocuments, scaleFusedScores } from '@/features/search/shell'
import { openSpacesInOrder, useSpacesQuery } from '@/features/spaces'
import { useAppNavigate } from '@/hooks/app/useAppNavigate'
import { useDebounce } from '@/hooks/ui/useDebounce'
import { describeFailure } from '@/lib/errors/errorHandling'
import { getErrorMessage } from '@/lib/errors/errorUtils'
import { selectPaletteGroups, usePaletteCommandsStore } from '@/shared/commands/paletteCommandsStore'
import { useOptionalConversationsStore } from '@/shared/conversations/conversationsStore'
import { toast } from '@/stores/toastStore'
import type { SearchResult } from '@/types'
import { logger } from '@/utils/diagnostics/logger'

import { CommandPalettePreview } from './CommandPalettePreview'
import { CommandPaletteResults } from './CommandPaletteResults'
import { buildPaletteCommands, buildVirtualPaletteRows } from './paletteEntries'

import type { PaletteCommandEntry } from './VirtualizedCommandRows'

import '@/styles/command-palette.css'

const NO_RESULTS: SearchResult[] = []
/** Virtualize long result lists once total rows exceed a single screenful. */
const VIRTUALIZE_THRESHOLD = 36

/** Two characters, not all spaces, before the library is searched. */
const isSearchable = (query: string) => query.length >= 2 && query.trim().length > 0

/**
 * The palette opens the highlighted row on any Enter pressed inside it. A
 * focused button keeps its own Enter; ⌘↵ still means "Ask in Chat" there.
 */
const keepEnterOnButton = (event: ReactKeyboardEvent<HTMLElement>) => {
  if (event.key === 'Enter' && !event.metaKey && !event.ctrlKey) event.stopPropagation()
}

interface PaletteReferenceEntry {
  id: string
  label: string
  description: string
  keywords: string[]
}

export interface CommandPaletteDialogProps {
  isOpen: boolean
  recentSearches: RecentItem[]
  recentDocuments: RecentItem[]
  close: () => void
  addRecentSearch: (search: string) => void
  addRecentDocument: (id: string, label: string) => void
  clearRecentSearches: () => void
  onShowShortcuts: () => void
  onPreviewTarget?: (target: ResolvedReaderTarget) => void
}

export function CommandPaletteDialog({
  isOpen,
  recentSearches,
  recentDocuments,
  close,
  addRecentSearch,
  addRecentDocument,
  clearRecentSearches,
  onShowShortcuts,
  onPreviewTarget,
}: CommandPaletteDialogProps) {
  const api = useApi()
  const navigate = useAppNavigate()
  const setSelectedSpace = useOptionalConversationsStore((state) => state.setSelectedSpace)

  const { indexFile, indexFolder } = useAddToLibrary()
  const { mutateAsync: clearCache } = useClearCacheMutation()

  const registeredCommands = usePaletteCommandsStore((state) => state.commands)
  const registeredGroups = useMemo(
    () => selectPaletteGroups({ commands: registeredCommands }),
    [registeredCommands],
  )
  const [searchQuery, setSearchQuery] = useState('')
  const [selectedValue, setSelectedValue] = useState('')
  const [frecency, setFrecency] = useState<FrecencyMap>(() => readFrecency())
  const listRef = useRef<HTMLDivElement>(null)

  const parsed = useMemo(() => parsePaletteQuery(searchQuery), [searchQuery])
  const mode: PaletteMode = parsed.mode
  const effectiveQuery = parsed.query
  const isAskMode = mode === 'ask'
  const askQuestion = isAskMode ? effectiveQuery : ''
  const hasTypedQuery = effectiveQuery.trim().length > 0

  // Document search runs in default (`all`), `@` (`spaces`), and `?` (`ask`) modes,
  // never in `>` (commands only) or `#` (references only).
  const allowDocumentSearch = mode === 'all' || mode === 'spaces' || mode === 'ask'
  const debouncedSearchQuery = useDebounce(effectiveQuery, 100)
  const searchActive = allowDocumentSearch && isSearchable(effectiveQuery)
  const quickSearch = useQuery({
    queryKey: ['search', 'quick', debouncedSearchQuery] as const,
    queryFn: async () => {
      const result = await quickSearchDocuments(debouncedSearchQuery, api)
      if (!result.ok) throw new Error(describeFailure(result))
      return result.data
    },
    enabled: isOpen && searchActive && isSearchable(debouncedSearchQuery),
    placeholderData: keepPreviousData,
    retry: false,
    staleTime: 30_000,
  })
  const found = searchActive ? quickSearch.data ?? NO_RESULTS : NO_RESULTS
  const searchResults = useMemo(() => scaleFusedScores(found), [found])
  const isSearching = searchActive && (effectiveQuery !== debouncedSearchQuery || quickSearch.isFetching)
  const searchError =
    searchActive && !isSearching && quickSearch.isError
      ? quickSearch.error instanceof Error ? quickSearch.error.message : 'Search failed'
      : null

  // Spaces for `@` prefix mode and universal search.
  const spacesQuery = useSpacesQuery(isOpen && (mode === 'spaces' || (mode === 'all' && hasTypedQuery)))
  const openSpaces = useMemo(
    () => openSpacesInOrder(spacesQuery.data ?? []),
    [spacesQuery.data],
  )

  // Saved references for `#` prefix mode.
  const referencesQuery = useQuery<PaletteReferenceEntry[]>({
    queryKey: ['palette', 'references'] as const,
    queryFn: async () => {
      const entries: PaletteReferenceEntry[] = []
      const [bookmarksRes, passagesRes] = await Promise.all([
        typeof api.listMessageBookmarks === 'function'
          ? api.listMessageBookmarks({ conversationId: null, query: null, limit: null, offset: null }).catch(() => null)
          : Promise.resolve(null),
        typeof api.listPassageReferences === 'function'
          ? api.listPassageReferences().catch(() => null)
          : Promise.resolve(null),
      ])
      if (bookmarksRes?.ok && Array.isArray(bookmarksRes.data?.bookmarks)) {
        for (const bookmark of bookmarksRes.data.bookmarks) {
          const title = bookmark.title?.trim() || bookmark.note?.trim() || bookmark.messagePreview?.trim() || 'Saved message'
          entries.push({
            id: bookmark.id,
            label: title,
            description: bookmark.conversationTitle || 'Message reference',
            keywords: [bookmark.note ?? '', bookmark.messagePreview ?? '', bookmark.conversationTitle ?? ''].filter(Boolean),
          })
        }
      }
      if (passagesRes?.ok && Array.isArray(passagesRes.data)) {
        for (const passage of passagesRes.data) {
          const title = passage.title?.trim() || passage.text?.trim() || 'Saved passage'
          entries.push({
            id: passage.id,
            label: title,
            description: passage.fileName || 'Passage reference',
            keywords: [passage.note ?? '', passage.text ?? '', passage.fileName ?? '', passage.locator ?? ''].filter(Boolean),
          })
        }
      }
      return entries
    },
    enabled: isOpen && mode === 'references',
    retry: false,
    staleTime: 30_000,
  })

  useEffect(() => {
    if (!isOpen) {
      setSearchQuery('')
      setSelectedValue('')
    } else {
      setFrecency(readFrecency())
    }
  }, [isOpen])

  const activeSearchResult = useMemo<SearchResult | null>(() => {
    if (searchResults.length === 0) return null
    if (selectedValue.startsWith('search-result-')) {
      const id = selectedValue.slice('search-result-'.length)
      const matched = searchResults.find((item) => item.id === id)
      if (matched) return matched
    }
    return searchResults[0] ?? null
  }, [searchResults, selectedValue])

  const showTwoPane = (searchActive && searchResults.length > 0) || isAskMode

  const onRecordUsage = useCallback((usageId: string) => {
    setFrecency(recordCommandUsage(usageId))
  }, [])

  const trackAndRun = useCallback(
    (usageId: string | null, action: () => void | Promise<void>): void => {
      if (usageId) onRecordUsage(usageId)
      close()
      void Promise.resolve(action()).catch((error: unknown) => {
        logger.error('Command palette action failed:', { error })
      })
    },
    [close, onRecordUsage],
  )

  const run = useCallback(
    (action: () => void | Promise<void>): void => trackAndRun(null, action),
    [trackAndRun],
  )

  const goTo = useCallback(
    (path: string, usageId?: string) => () => trackAndRun(usageId ?? `go:${path}`, () => navigate(path)),
    [navigate, trackAndRun],
  )

  const goToImport = useCallback(
    (tab: 'single-url' | 'files') => () => trackAndRun(`import:${tab}`, () => navigate(`/ingest?tab=${tab}`)),
    [navigate, trackAndRun],
  )

  const handleAskInChat = useCallback(
    (prompt: string, documentId?: string) => {
      run(() => {
        const params = new URLSearchParams({ new: '1' })
        if (documentId) params.set('documentId', documentId)
        const trimmed = prompt.trim()
        navigate(`/chat?${params.toString()}`, trimmed ? { state: { draft: trimmed } } : undefined)
      })
    },
    [navigate, run],
  )

  const handleAddFiles = useCallback(() => {
    trackAndRun('action:add-files', async () => {
      try {
        const selected = await chooseFiles(api)
        if (!selected || selected.length === 0) return
        const failures: string[] = []
        for (const file of selected) {
          const result = await indexFile(file)
          if (!result.ok) {
            logger.error('Failed to index file:', { file, error: result.error })
            failures.push(describeFailure(result))
          }
        }
        if (failures.length > 0) {
          toast.error(
            `Couldn't add ${failures.length} of ${selected.length} file${selected.length !== 1 ? 's' : ''}`,
            { message: failures[0] },
          )
        }
      } catch (error) {
        logger.error('Failed to add files:', { error })
        toast.error("Couldn't add files", { message: getErrorMessage(error) })
      }
    })
  }, [api, indexFile, trackAndRun])

  const handleAddFolder = useCallback(() => {
    trackAndRun('action:add-folder', async () => {
      try {
        const selected = await chooseFolder(api)
        if (!selected) return
        const result = await indexFolder(selected)
        if (!result.ok) {
          logger.error('Failed to index directory:', { path: selected, error: result.error })
          toast.error("Couldn't add this folder", { message: describeFailure(result) })
        }
      } catch (error) {
        logger.error('Failed to add folder:', { error })
        toast.error("Couldn't add this folder", { message: getErrorMessage(error) })
      }
    })
  }, [api, indexFolder, trackAndRun])

  const handleClearCache = useCallback(() => {
    trackAndRun('action:clear-cache', async () => {
      const result = await clearCache()
      if (!result.ok) {
        logger.error('Failed to clear cache:', { error: result.error })
        toast.error("Couldn't clear the cache", { message: result.error })
      }
    })
  }, [clearCache, trackAndRun])

  const handleShowKeyboardShortcuts = useCallback(() => {
    onRecordUsage('action:shortcuts')
    close()
    onShowShortcuts()
  }, [close, onRecordUsage, onShowShortcuts])

  const handleRecentSearch = useCallback(
    (search: string) => {
      run(() => {
        addRecentSearch(search)
        navigate(`/search?q=${encodeURIComponent(search)}`)
      })
    },
    [addRecentSearch, navigate, run],
  )

  const handleRecentDocument = useCallback(
    (docId: string, docName: string) => {
      run(async () => {
        addRecentDocument(docId, docName)
        try {
          const docResult = await fetchDocument(docId, api)
          if (!docResult.ok) {
            logger.error('Failed to retrieve document metadata', { component: 'command-palette', docId, error: docResult.error })
            toast.error("Couldn't open document", { message: docResult.error })
            return
          }
          const { filePath } = docResult.data
          if (!filePath) return
          const openResult = await openFilePath(filePath, api)
          if (!openResult.ok) {
            logger.error('Failed to open document', { component: 'command-palette', docId, path: filePath, error: openResult.error })
            toast.error("Couldn't open document", { message: openResult.error })
            return
          }
          if (openResult.data?.action === 'render_internal') {
            onPreviewTarget?.(fromDocumentMetadata(docResult.data))
          }
        } catch (error) {
          logger.error('Unexpected error opening recent document', {
            component: 'command-palette',
            docId,
            error: getErrorMessage(error),
          })
          toast.error("Couldn't open document", { message: getErrorMessage(error) })
        }
      })
    },
    [addRecentDocument, api, onPreviewTarget, run],
  )

  const handleSearchResultSelect = useCallback(
    async (result: SearchResult) => {
      addRecentSearch(effectiveQuery)
      addRecentDocument(result.id, result.metadata.filename ?? result.title)
      close()
      try {
        const metadataPath = result.metadata.path
        const filePath = result.path ?? (typeof metadataPath === 'string' ? metadataPath : undefined)
        if (!filePath) return
        const openResult = await openFilePath(filePath, api)
        if (!openResult.ok) {
          logger.error('Failed to open file:', { error: openResult.error })
          toast.error("Couldn't open document", { message: openResult.error })
          return
        }
        if (openResult.data?.action === 'render_internal') {
          onPreviewTarget?.(fromSearchResult(result))
        }
      } catch (error) {
        logger.error('Failed to open search result:', { error })
        toast.error("Couldn't open document", { message: getErrorMessage(error) })
      }
    },
    [addRecentDocument, addRecentSearch, api, close, effectiveQuery, onPreviewTarget],
  )

  const handleSelectSpace = useCallback(
    (spaceId: string) => {
      trackAndRun(`space:${spaceId}`, () => {
        setSelectedSpace?.(spaceId)
        navigate('/chat')
      })
    },
    [navigate, setSelectedSpace, trackAndRun],
  )

  const handleSelectReference = useCallback(
    (referenceId: string) => {
      trackAndRun(`ref:${referenceId}`, () => {
        navigate(`/references?${new URLSearchParams({ referenceId }).toString()}`)
      })
    },
    [navigate, trackAndRun],
  )

  const handlePaletteKeyDown = useCallback(
    (event: ReactKeyboardEvent<HTMLDivElement>) => {
      if ((event.metaKey || event.ctrlKey) && event.key === 'Enter') {
        if (isAskMode && askQuestion) {
          event.preventDefault()
          handleAskInChat(askQuestion)
          return
        }
        if (activeSearchResult) {
          event.preventDefault()
          const docId = activeSearchResult.documentId || activeSearchResult.id
          handleAskInChat('', docId)
        }
      }
    },
    [activeSearchResult, askQuestion, handleAskInChat, isAskMode],
  )

  const cmd = isMacOS() ? '⌘' : 'Ctrl+'

  const allCommandEntries = useMemo<PaletteCommandEntry[]>(
    () =>
      buildPaletteCommands({
        cmd,
        registeredGroups,
        close,
        onRecordUsage,
        goTo,
        goToImport,
        onAddFiles: handleAddFiles,
        onAddFolder: handleAddFolder,
        onShowKeyboardShortcuts: handleShowKeyboardShortcuts,
        onClearCache: handleClearCache,
      }),
    [
      close,
      cmd,
      goTo,
      goToImport,
      handleAddFiles,
      handleAddFolder,
      handleClearCache,
      handleShowKeyboardShortcuts,
      onRecordUsage,
      registeredGroups,
    ],
  )

  const spaceEntries = useMemo<PaletteCommandEntry[]>(
    () =>
      openSpaces.map((space) => ({
        id: `space:${space.id}`,
        group: 'Spaces',
        label: space.name,
        value: `space-${space.id}`,
        icon: Layers,
        description: space.description ?? undefined,
        keywords: space.description ? [space.description] : undefined,
        onSelect: () => handleSelectSpace(space.id),
      })),
    [handleSelectSpace, openSpaces],
  )

  const recentDocEntries = useMemo<PaletteCommandEntry[]>(
    () =>
      recentDocuments.map((doc) => ({
        id: `recent-doc:${doc.id}`,
        group: 'Recent documents',
        label: doc.label,
        value: `recent-doc-${doc.id}`,
        icon: FileText,
        onSelect: () => handleRecentDocument(doc.id, doc.label),
      })),
    [handleRecentDocument, recentDocuments],
  )

  const recentSearchEntries = useMemo<PaletteCommandEntry[]>(
    () =>
      recentSearches.map((search) => ({
        id: `recent-search:${search.id}`,
        group: 'Recent searches',
        label: search.label,
        value: `recent-search-${search.label}`,
        icon: Clock,
        onSelect: () => handleRecentSearch(search.label),
      })),
    [handleRecentSearch, recentSearches],
  )

  const referenceEntries = useMemo<PaletteCommandEntry[]>(
    () =>
      (referencesQuery.data ?? []).map((ref) => ({
        id: `ref:${ref.id}`,
        group: 'References',
        label: ref.label,
        value: `reference-${ref.id}`,
        icon: Bookmark,
        description: ref.description,
        keywords: ref.keywords,
        onSelect: () => handleSelectReference(ref.id),
      })),
    [handleSelectReference, referencesQuery.data],
  )

  const rankedCommands = useMemo(() => {
    if (mode !== 'all' && mode !== 'commands') return []
    if (!hasTypedQuery) return allCommandEntries
    return rankPaletteItems(allCommandEntries, effectiveQuery, frecency).map((r) => r.item)
  }, [allCommandEntries, effectiveQuery, frecency, hasTypedQuery, mode])

  const rankedSpaces = useMemo(() => {
    if (mode !== 'all' && mode !== 'spaces') return []
    if (!hasTypedQuery) return mode === 'spaces' ? spaceEntries : []
    return rankPaletteItems(spaceEntries, effectiveQuery, frecency).map((r) => r.item)
  }, [effectiveQuery, frecency, hasTypedQuery, mode, spaceEntries])

  const rankedRecentDocs = useMemo(() => {
    if (mode !== 'spaces') return []
    if (!hasTypedQuery) return recentDocEntries
    return rankPaletteItems(recentDocEntries, effectiveQuery, frecency).map((r) => r.item)
  }, [effectiveQuery, frecency, hasTypedQuery, mode, recentDocEntries])

  const rankedReferences = useMemo(() => {
    if (mode !== 'references') return []
    if (!hasTypedQuery) return referenceEntries
    return rankPaletteItems(referenceEntries, effectiveQuery, frecency).map((r) => r.item)
  }, [effectiveQuery, frecency, hasTypedQuery, mode, referenceEntries])

  const isDefaultEmptyView = mode === 'all' && !hasTypedQuery

  const virtualRows = useMemo(
    () =>
      buildVirtualPaletteRows({
        isAskMode,
        isDefaultEmptyView,
        mode,
        searchActive,
        searchResults,
        allCommandEntries,
        recentSearchEntries,
        recentDocEntries,
        rankedCommands,
        rankedSpaces,
        rankedRecentDocs,
        rankedReferences,
        onSelectSearchResult: handleSearchResultSelect,
      }),
    [
      allCommandEntries,
      handleSearchResultSelect,
      isAskMode,
      isDefaultEmptyView,
      mode,
      rankedCommands,
      rankedRecentDocs,
      rankedReferences,
      rankedSpaces,
      recentDocEntries,
      recentSearchEntries,
      searchActive,
      searchResults,
    ],
  )

  const useVirtualizedList = !isAskMode && virtualRows.length > VIRTUALIZE_THRESHOLD

  const togglePrefix = (prefix: '>' | '@' | '#' | '?') => {
    setSearchQuery((prev) => {
      const trimmed = prev.trimStart()
      if (trimmed.startsWith(prefix)) {
        return trimmed.slice(1).trimStart()
      }
      const stripped = /^[>@#?]/.test(trimmed) ? trimmed.slice(1).trimStart() : trimmed
      return stripped ? `${prefix} ${stripped}` : `${prefix} `
    })
  }

  return (
    <Dialog open={isOpen} onOpenChange={(open) => { if (!open) close() }}>
      <DialogContent
        unstyled
        hideClose
        overlayClassName="command-palette-backdrop overlay-fade"
        className="command-palette-container surface-pop"
        data-two-pane={showTwoPane ? 'true' : 'false'}
        aria-describedby={undefined}
        aria-modal="true"
      >
        <DialogTitle className="sr-only">Command palette</DialogTitle>
        <Command
          className="command-palette"
          label="Command palette"
          value={selectedValue}
          onValueChange={setSelectedValue}
          shouldFilter={false}
          // On the palette itself: it reads this first, and leaves a prevented Enter alone.
          onKeyDown={handlePaletteKeyDown}
        >
          <div className="command-input-wrapper group">
            <Search className="command-input-icon transition-colors group-focus-within:text-accent" strokeWidth={1.75} />
            <Command.Input
              placeholder="Search, or type a command"
              className="command-input"
              autoFocus
              value={searchQuery}
              onValueChange={setSearchQuery}
            />
            {(isSearching || (mode === 'references' && referencesQuery.isFetching)) && (
              <span className="command-input-loading">Searching…</span>
            )}
            <div className="command-mode-chips">
              <button
                type="button"
                onClick={() => togglePrefix('>')}
                onKeyDown={keepEnterOnButton}
                aria-pressed={mode === 'commands'}
                className="command-mode-chip"
                title="Prefix with > to filter commands only"
              >
                <Terminal className="h-3 w-3" aria-hidden="true" />
                <span>&gt;</span>
              </button>
              <button
                type="button"
                onClick={() => togglePrefix('@')}
                onKeyDown={keepEnterOnButton}
                aria-pressed={mode === 'spaces'}
                className="command-mode-chip"
                title="Prefix with @ to search spaces and files"
              >
                <span>@</span>
              </button>
              <button
                type="button"
                onClick={() => togglePrefix('#')}
                onKeyDown={keepEnterOnButton}
                aria-pressed={mode === 'references'}
                className="command-mode-chip"
                title="Prefix with # to search saved references"
              >
                <Hash className="h-3 w-3" aria-hidden="true" />
              </button>
              <button
                type="button"
                onClick={() => togglePrefix('?')}
                onKeyDown={keepEnterOnButton}
                aria-pressed={isAskMode}
                className="command-mode-chip"
                title="Prefix with ? to ask in a new chat"
              >
                <Sparkles className="h-3 w-3" aria-hidden="true" />
                <span>? Ask</span>
              </button>
            </div>
          </div>

          <div className="command-palette-body">
            <CommandPaletteResults
              listRef={listRef}
              cmd={cmd}
              mode={mode}
              isAskMode={isAskMode}
              askQuestion={askQuestion}
              isDefaultEmptyView={isDefaultEmptyView}
              useVirtualizedList={useVirtualizedList}
              virtualRows={virtualRows}
              searchActive={searchActive}
              searchError={searchError}
              searchResults={searchResults}
              recentSearches={recentSearches}
              recentDocuments={recentDocuments}
              registeredGroups={registeredGroups}
              rankedCommands={rankedCommands}
              rankedSpaces={rankedSpaces}
              rankedRecentDocs={rankedRecentDocs}
              rankedReferences={rankedReferences}
              close={close}
              goTo={goTo}
              goToImport={goToImport}
              onAskInChat={handleAskInChat}
              onSelectSearchResult={handleSearchResultSelect}
              onRecentSearch={handleRecentSearch}
              onClearRecentSearches={clearRecentSearches}
              onRecentDocument={handleRecentDocument}
              onAddFiles={handleAddFiles}
              onAddFolder={handleAddFolder}
              onShowKeyboardShortcuts={handleShowKeyboardShortcuts}
              onClearCache={handleClearCache}
            />

            {showTwoPane && (
              <CommandPalettePreview
                isAskMode={isAskMode}
                askQuestion={askQuestion}
                selectedValue={selectedValue}
                activeSearchResult={activeSearchResult}
                searchResultCount={searchResults.length}
                onKeepEnterOnButton={keepEnterOnButton}
                onAskInChat={handleAskInChat}
                onOpenSearchResult={handleSearchResultSelect}
              />
            )}
          </div>

          <div className="command-footer">
            <span className="command-footer-hint">
              <kbd className="kbd">↑↓</kbd> Move
            </span>
            <span className="command-footer-hint">
              <kbd className="kbd">↵</kbd> Open
            </span>
            {activeSearchResult && (
              <span className="command-footer-hint">
                <kbd className="kbd">{cmd}↵</kbd> Ask in Chat
              </span>
            )}
            <span className="command-footer-hint">
              <kbd className="kbd">&gt;</kbd> Commands
            </span>
            <span className="command-footer-hint">
              <kbd className="kbd">@</kbd> Spaces
            </span>
            <span className="command-footer-hint">
              <kbd className="kbd">#</kbd> References
            </span>
            <span className="command-footer-hint">
              <kbd className="kbd">?</kbd> Ask AI
            </span>
            <span className="command-footer-hint">
              <kbd className="kbd">Esc</kbd> Close
            </span>
          </div>
        </Command>
      </DialogContent>
    </Dialog>
  )
}
