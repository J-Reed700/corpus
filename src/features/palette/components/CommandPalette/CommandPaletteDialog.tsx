import { useCallback, useEffect, useMemo, useState, type KeyboardEvent as ReactKeyboardEvent } from 'react'

import { keepPreviousData, useQuery } from '@tanstack/react-query'
import { Command } from 'cmdk'
import { FileText, Search, Sparkles } from 'lucide-react'

import { Dialog, DialogContent, DialogTitle } from '@/components/ui/primitives/dialog'
import { useApi } from '@/contexts/ApiContext'
import { useClearCacheMutation } from '@/features/cache'
import { chooseFiles, chooseFolder, fetchDocument, openFilePath, useAddToLibrary } from '@/features/files'
import type { RecentItem } from '@/features/palette/hooks/useCommandPalette'
import { fromDocumentMetadata, fromSearchResult, type ResolvedReaderTarget } from '@/features/reading'
import { quickSearchDocuments, scaleFusedScores } from '@/features/search/shell'
import { useAppNavigate } from '@/hooks/app/useAppNavigate'
import { useDebounce } from '@/hooks/ui/useDebounce'
import { describeFailure } from '@/lib/errors/errorHandling'
import { getErrorMessage } from '@/lib/errors/errorUtils'
import { selectPaletteGroups, usePaletteCommandsStore } from '@/shared/commands/paletteCommandsStore'
import { toast } from '@/stores/toastStore'
import type { SearchResult } from '@/types'
import { logger } from '@/utils/diagnostics/logger'
import { opensInReader } from '@/utils/files/fileTypeDetector'
import { handleAsyncEvent } from '@/utils/ui/promiseHandlers'

import { CommandPalettePreview } from './CommandPalettePreview'
import { CommandPaletteStaticGroups } from './CommandPaletteStaticGroups'

import '@/styles/command-palette.css'

const NO_RESULTS: SearchResult[] = []

/** Two characters, not all spaces, before the library is searched. */
const isSearchable = (query: string) => query.length >= 2 && query.trim().length > 0

/**
 * The palette opens the highlighted row on any Enter pressed inside it. A
 * focused button keeps its own Enter; ⌘↵ still means "Ask in Chat" there.
 */
const keepEnterOnButton = (event: ReactKeyboardEvent<HTMLElement>) => {
  if (event.key === 'Enter' && !event.metaKey && !event.ctrlKey) event.stopPropagation()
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

  const { indexFile, indexFolder } = useAddToLibrary()
  const { mutateAsync: clearCache } = useClearCacheMutation()

  const registeredCommands = usePaletteCommandsStore((state) => state.commands)
  const registeredGroups = useMemo(
    () => selectPaletteGroups({ commands: registeredCommands }),
    [registeredCommands],
  )
  const [searchQuery, setSearchQuery] = useState('')
  const [selectedValue, setSelectedValue] = useState('')

  const isAskMode = searchQuery.trimStart().startsWith('?')
  const askQuestion = isAskMode ? searchQuery.trimStart().slice(1).trim() : ''
  const effectiveQuery = isAskMode ? askQuestion : searchQuery

  const debouncedSearchQuery = useDebounce(effectiveQuery, 300)
  const searchActive = isSearchable(effectiveQuery)
  const quickSearch = useQuery({
    queryKey: ['search', 'quick', debouncedSearchQuery] as const,
    queryFn: async () => {
      const result = await quickSearchDocuments(debouncedSearchQuery, api)
      if (!result.ok) throw new Error(describeFailure(result))
      return result.data
    },
    enabled: searchActive && isSearchable(debouncedSearchQuery),
    placeholderData: keepPreviousData,
    retry: false,
    staleTime: 0,
  })
  const found = searchActive ? quickSearch.data ?? NO_RESULTS : NO_RESULTS
  const searchResults = useMemo(() => scaleFusedScores(found), [found])
  const isSearching = searchActive && (effectiveQuery !== debouncedSearchQuery || quickSearch.isFetching)
  const searchError =
    searchActive && !isSearching && quickSearch.isError
      ? quickSearch.error instanceof Error ? quickSearch.error.message : 'Search failed'
      : null

  useEffect(() => {
    if (!isOpen) {
      setSearchQuery('')
      setSelectedValue('')
    }
  }, [isOpen])

  // Keep preview focused on the highlighted search result (falling back to the first match).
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

  const run = useCallback(
    (action: () => void | Promise<void>): void => {
      close()
      void Promise.resolve(action()).catch((error: unknown) => {
        logger.error('Command palette action failed:', { error })
      })
    },
    [close],
  )

  const goTo = useCallback((path: string) => () => run(() => navigate(path)), [navigate, run])

  const goToImport = useCallback(
    (tab: 'single-url' | 'files') => () => run(() => navigate(`/ingest?tab=${tab}`)),
    [navigate, run],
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
    run(async () => {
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
  }, [api, indexFile, run])

  const handleAddFolder = useCallback(() => {
    run(async () => {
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
  }, [api, indexFolder, run])

  const handleClearCache = useCallback(() => {
    run(async () => {
      const result = await clearCache()
      if (!result.ok) {
        logger.error('Failed to clear cache:', { error: result.error })
        toast.error("Couldn't clear the cache", { message: result.error })
      }
    })
  }, [clearCache, run])

  const handleShowKeyboardShortcuts = useCallback(() => {
    close()
    onShowShortcuts()
  }, [close, onShowShortcuts])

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
          if (opensInReader(filePath)) {
            onPreviewTarget?.(fromDocumentMetadata(docResult.data))
            return
          }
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
      // A result is a passage; recents open documents.
      addRecentDocument(result.documentId ?? result.id, result.metadata.filename ?? result.title)
      close()
      try {
        const metadataPath = result.metadata.path
        const filePath = result.path ?? (typeof metadataPath === 'string' ? metadataPath : undefined)
        if (!filePath) return
        if (opensInReader(filePath)) {
          onPreviewTarget?.(fromSearchResult(result))
          return
        }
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

  const isMac = typeof navigator !== 'undefined' && navigator.platform.toUpperCase().includes('MAC')
  const cmd = isMac ? '⌘' : 'Ctrl+'
  const showCommands = !isAskMode && searchQuery.length < 2

  const toggleAskPrefix = () => {
    setSearchQuery((prev) => {
      const trimmed = prev.trimStart()
      return trimmed.startsWith('?') ? trimmed.slice(1).trimStart() : `? ${prev}`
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
          shouldFilter={showCommands}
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
            {isSearching && <span className="command-input-loading">Searching…</span>}
            <button
              type="button"
              onClick={toggleAskPrefix}
              onKeyDown={keepEnterOnButton}
              aria-pressed={isAskMode}
              className="command-mode-chip"
              title="Prefix with ? to ask in a new chat"
            >
              <Sparkles className="h-3 w-3" aria-hidden="true" />
              <span>? Ask</span>
            </button>
          </div>

          <div className="command-palette-body">
            <Command.List className="command-list">
              <Command.Empty className="command-empty">
                {searchError ? `Couldn't search. ${searchError}` : 'No matches.'}
              </Command.Empty>

              {isAskMode && (
                <Command.Group heading="Ask in Chat" className="command-group">
                  <Command.Item
                    value="ask-in-chat"
                    onSelect={() => handleAskInChat(askQuestion)}
                    className="command-item group rounded-lg outline-hidden transition-colors duration-75"
                  >
                    <div className="flex items-start gap-3 px-3 py-2.5">
                      <Sparkles className="mt-0.5 h-4 w-4 shrink-0 text-accent" strokeWidth={1.75} />
                      <div className="min-w-0 flex-1">
                        <div className="truncate text-sm font-medium text-text-primary">
                          {askQuestion ? `Ask “${askQuestion}”` : 'Start a new grounded chat'}
                        </div>
                        <p className="mt-0.5 text-xs text-text-muted">
                          Opens a new conversation with your question pre-filled
                        </p>
                      </div>
                    </div>
                  </Command.Item>
                </Command.Group>
              )}

              {searchActive && searchResults.length > 0 && (
                <Command.Group heading="Documents" className="command-group">
                  {searchResults.map((result) => {
                    const name = result.metadata.filename ?? result.title
                    const path = result.path ?? (typeof result.metadata.path === 'string' ? result.metadata.path : '')
                    return (
                      <Command.Item
                        key={result.id}
                        value={`search-result-${result.id}`}
                        onSelect={handleAsyncEvent(() => handleSearchResultSelect(result))}
                        className="command-item group rounded-lg outline-hidden transition-colors duration-75"
                      >
                        <div className="flex items-start gap-3 px-3 py-2">
                          <FileText className="mt-0.5 h-4 w-4 shrink-0 text-text-muted transition-colors duration-75 group-aria-selected:text-accent" strokeWidth={1.75} />
                          <div className="min-w-0 flex-1">
                            <div className="flex items-baseline justify-between gap-3">
                              <span className="truncate text-sm text-text-primary group-aria-selected:font-medium">{name}</span>
                              <span className="shrink-0 font-mono text-xxs tabular-nums text-text-muted group-aria-selected:text-accent">
                                {result.score.toFixed(2)}
                              </span>
                            </div>
                            {path ? <p className="truncate text-xs text-text-muted">{path}</p> : null}
                          </div>
                        </div>
                      </Command.Item>
                    )
                  })}
                </Command.Group>
              )}

              {showCommands && (
                <CommandPaletteStaticGroups
                  cmd={cmd}
                  recentSearches={recentSearches}
                  recentDocuments={recentDocuments}
                  registeredGroups={registeredGroups}
                  close={close}
                  goTo={goTo}
                  goToImport={goToImport}
                  onRecentSearch={handleRecentSearch}
                  onClearRecentSearches={clearRecentSearches}
                  onRecentDocument={handleRecentDocument}
                  onAddFiles={handleAddFiles}
                  onAddFolder={handleAddFolder}
                  onShowKeyboardShortcuts={handleShowKeyboardShortcuts}
                  onClearCache={handleClearCache}
                />
              )}
            </Command.List>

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
