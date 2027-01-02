import { useCallback, useEffect, useMemo, useRef, useState, type KeyboardEvent as ReactKeyboardEvent } from 'react'

import { keepPreviousData, useQuery } from '@tanstack/react-query'
import { Command } from 'cmdk'
import { ArrowLeft, ChevronRight, Compass, FileText, Search, Sparkles, Terminal } from 'lucide-react'

import { Dialog, DialogContent, DialogTitle } from '@/components/ui/primitives/dialog'
import { useApi } from '@/contexts/ApiContext'
import { useClearCacheMutation } from '@/features/cache'
import { chooseFiles, chooseFolder, fetchDocument, openFilePath, useAddToLibrary } from '@/features/files'
import type { RecentItem } from '@/features/palette/hooks/useCommandPalette'
import { loadFrecency, recordCommandUsage, type FrecencyMap } from '@/features/palette/model/frecency'
import { createPaletteFilter, isSearchableQuery, parsePaletteQuery } from '@/features/palette/model/paletteMode'
import { fromDocumentMetadata, fromSearchResult, type ResolvedReaderTarget } from '@/features/reading'
import { quickSearchDocuments, scaleFusedScores } from '@/features/search/shell'
import { openSpacesInOrder, useSpacesQuery } from '@/features/spaces'
import { useAppNavigate } from '@/hooks/app/useAppNavigate'
import { useDebounce } from '@/hooks/ui/useDebounce'
import { isComposingKey } from '@/lib/dom/composition'
import { describeFailure } from '@/lib/errors/errorHandling'
import { getErrorMessage } from '@/lib/errors/errorUtils'
import { getModKeyPrefix } from '@/lib/platform'
import { selectPaletteGroups, usePaletteCommandsStore } from '@/shared/commands/paletteCommandsStore'
import { useOptionalConversationsStore } from '@/shared/conversations/conversationsStore'
import { toast } from '@/stores/toastStore'
import type { ConversationSpaceDto, SearchResult } from '@/types'
import { logger } from '@/utils/diagnostics/logger'
import { opensInReader } from '@/utils/files/fileTypeDetector'
import { copyText } from '@/utils/ui/clipboard'
import { handleAsyncEvent } from '@/utils/ui/promiseHandlers'

import { CommandPalettePreview } from './CommandPalettePreview'
import { buildStaticCommandValueMap, CommandPaletteStaticGroups } from './CommandPaletteStaticGroups'
import { CommandPaletteSubPage, resolveResultDisplayName, resolveResultPath } from './CommandPaletteSubPage'

import '@/styles/command-palette.css'

const NO_RESULTS: SearchResult[] = []
const LOCAL_SEARCH_DEBOUNCE_MS = 300

interface DocumentActionsPage {
  type: 'document-actions'
  result: SearchResult
  previousQuery: string
  previousSelectedValue: string
}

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
  const setSelectedSpace = useOptionalConversationsStore((state) => state.setSelectedSpace)

  const { indexFile, indexFolder } = useAddToLibrary()
  const { mutateAsync: clearCache } = useClearCacheMutation()

  const registeredCommands = usePaletteCommandsStore((state) => state.commands)
  const registeredGroups = useMemo(
    () => selectPaletteGroups({ commands: registeredCommands }),
    [registeredCommands],
  )

  const inputRef = useRef<HTMLInputElement>(null)
  const [searchQuery, setSearchQuery] = useState('')
  const [selectedValue, setSelectedValue] = useState('')
  const [pageStack, setPageStack] = useState<DocumentActionsPage[]>([])
  const [subPageQuery, setSubPageQuery] = useState('')
  const [frecency, setFrecency] = useState<FrecencyMap>(() => loadFrecency())

  const activePage = pageStack.at(-1) ?? null
  const parsed = useMemo(() => parsePaletteQuery(searchQuery), [searchQuery])
  const { mode } = parsed
  const isAskMode = mode === 'ask'
  const askQuestion = isAskMode ? parsed.query : ''
  const effectiveQuery = isAskMode ? askQuestion : mode === 'all' ? searchQuery : ''

  const canQuerySpaces =
    isOpen && !activePage && mode === 'routes' && typeof api.listConversationSpaces === 'function'
  const { data: spacesData } = useSpacesQuery(canQuerySpaces)
  const spaces = useMemo(
    () => (spacesData ? openSpacesInOrder(spacesData) : []),
    [spacesData],
  )

  const debouncedSearchQuery = useDebounce(effectiveQuery, LOCAL_SEARCH_DEBOUNCE_MS)
  const searchActive = !activePage && (mode === 'all' || mode === 'ask') && isSearchableQuery(effectiveQuery)
  const quickSearch = useQuery({
    queryKey: ['search', 'quick', debouncedSearchQuery] as const,
    queryFn: async () => {
      const result = await quickSearchDocuments(debouncedSearchQuery, api)
      if (!result.ok) throw new Error(describeFailure(result))
      return result.data
    },
    enabled: searchActive && isSearchableQuery(debouncedSearchQuery),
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
    if (isOpen) {
      setFrecency(loadFrecency())
    } else {
      setSearchQuery('')
      setSelectedValue('')
      setPageStack([])
      setSubPageQuery('')
      returnToValue.current = null
    }
  }, [isOpen])

  const recordUsage = useCallback((commandId: string) => {
    setFrecency((prev) => recordCommandUsage(commandId, prev))
  }, [])

  // The document the preview and ⌘↵ act on: the highlighted one (or the sub-page's target),
  // never one the highlight is not on.
  const activeSearchResult = useMemo<SearchResult | null>(() => {
    if (activePage) return activePage.result
    return searchResults.find((item) => selectedValue === `search-result-${item.id}`) ?? null
  }, [activePage, searchResults, selectedValue])

  const isHighlightedDocument = !activePage && activeSearchResult !== null

  // Leaving the actions of a document puts its query back, and cmdk highlights the
  // first row whenever the query changes. The row the reader left is highlighted
  // again until they press a key, type or point at another one.
  const returnToValue = useRef<string | null>(null)
  const forgetReturn = useCallback(() => {
    returnToValue.current = null
  }, [])
  useEffect(() => {
    const target = returnToValue.current
    if (target && selectedValue !== target) setSelectedValue(target)
  }, [selectedValue])

  const showTwoPane = Boolean(activePage) || (searchActive && searchResults.length > 0) || isAskMode
  const showCommands = !activePage && !isAskMode

  const searchResultRank = useMemo(() => {
    const map = new Map<string, number>()
    searchResults.forEach((result, index) => {
      map.set(`search-result-${result.id}`, index)
    })
    return map
  }, [searchResults])

  const valueToCommandId = useMemo(
    () => buildStaticCommandValueMap(registeredGroups, spaces),
    [registeredGroups, spaces],
  )

  const paletteFilter = useMemo(
    () =>
      createPaletteFilter({
        inSubPage: Boolean(activePage),
        searchResultRank,
        valueToCommandId,
        frecency,
      }),
    [activePage, frecency, searchResultRank, valueToCommandId],
  )

  const pushDocumentActions = useCallback(
    (result: SearchResult) => {
      setPageStack((prev) => [
        ...prev,
        {
          type: 'document-actions',
          result,
          previousQuery: searchQuery,
          previousSelectedValue: selectedValue,
        },
      ])
      setSubPageQuery('')
      setSelectedValue('subpage-action-open')
    },
    [searchQuery, selectedValue],
  )

  const popPage = useCallback(() => {
    if (!activePage) return
    const restoredQuery = activePage.previousQuery
    setPageStack((prev) => prev.slice(0, -1))
    setSearchQuery(restoredQuery)
    returnToValue.current = activePage.previousSelectedValue
    setSelectedValue(activePage.previousSelectedValue)
    setSubPageQuery('')
    requestAnimationFrame(() => {
      const input = inputRef.current
      if (!input) return
      input.focus()
      const end = restoredQuery.length
      input.setSelectionRange?.(end, end)
    })
  }, [activePage])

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

  const handleSelectSpace = useCallback(
    (space: ConversationSpaceDto) => {
      run(() => {
        setSelectedSpace?.(space.id)
        navigate('/chat')
      })
    },
    [navigate, run, setSelectedSpace],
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
      if (effectiveQuery.trim()) {
        addRecentSearch(effectiveQuery)
      }
      // A result is a passage; recents open documents.
      addRecentDocument(result.documentId ?? result.id, resolveResultDisplayName(result))
      close()
      try {
        const filePath = resolveResultPath(result)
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

  const handleCopyPath = useCallback(
    async (path: string) => {
      close()
      const copied = await copyText(path)
      if (copied) {
        toast.success('Path copied', { message: path })
      } else {
        toast.error("Couldn't copy path")
      }
    },
    [close],
  )

  const handlePaletteKeyDown = useCallback(
    (event: ReactKeyboardEvent<HTMLDivElement>) => {
      forgetReturn()
      // While an input method is composing, its keys choose the text.
      if (isComposingKey(event.nativeEvent)) return
      if (activePage) {
        if ((event.key === 'Backspace' || event.key === 'ArrowLeft') && subPageQuery === '') {
          event.preventDefault()
          // A key held down would go on to eat the query it brings back.
          if (!event.repeat) popPage()
          return
        }
        if ((event.metaKey || event.ctrlKey) && event.key === 'Enter') {
          event.preventDefault()
          const docId = activePage.result.documentId || activePage.result.id
          handleAskInChat('', docId)
        }
        return
      }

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
        return
      }

      // Open nested document action sub-page via Tab or ArrowRight (at end of input).
      // Only from the input: on a focused button, Tab still moves to the next one.
      const input = inputRef.current
      const plainKey = !event.metaKey && !event.ctrlKey && !event.altKey && !event.shiftKey
      if (isHighlightedDocument && activeSearchResult && plainKey && input && event.target === input) {
        const isRightAtEnd =
          event.key === 'ArrowRight' &&
          input.selectionStart === input.value.length &&
          input.selectionEnd === input.value.length
        if (event.key === 'Tab' || isRightAtEnd) {
          event.preventDefault()
          pushDocumentActions(activeSearchResult)
        }
      }
    },
    [
      activePage,
      activeSearchResult,
      askQuestion,
      forgetReturn,
      handleAskInChat,
      isAskMode,
      isHighlightedDocument,
      popPage,
      pushDocumentActions,
      subPageQuery,
    ],
  )

  const cmd = getModKeyPrefix()

  const togglePrefix = (prefix: '?' | '>' | '/') => {
    setSearchQuery((prev) => {
      const trimmed = prev.trimStart()
      if (trimmed.startsWith(prefix)) {
        return trimmed.slice(1).trimStart()
      }
      const stripped =
        trimmed.startsWith('?') || trimmed.startsWith('>') || trimmed.startsWith('/')
          ? trimmed.slice(1).trimStart()
          : prev
      return `${prefix} ${stripped}`
    })
    // The chip may go away with its mode, and the next key belongs to the query either way.
    inputRef.current?.focus()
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
        onEscapeKeyDown={(event) => {
          if (pageStack.length > 0) {
            event.preventDefault()
            popPage()
          }
        }}
      >
        <DialogTitle className="sr-only">Command palette</DialogTitle>
        <Command
          className="command-palette"
          label="Command palette"
          value={selectedValue}
          onValueChange={setSelectedValue}
          filter={paletteFilter}
          // On the palette itself: it reads this first, and leaves a prevented Enter alone.
          onKeyDown={handlePaletteKeyDown}
          onPointerMoveCapture={forgetReturn}
        >
          <div className="command-input-wrapper group">
            {activePage ? (
              <button
                type="button"
                onClick={popPage}
                onKeyDown={keepEnterOnButton}
                aria-label="Back to results"
                className="command-subpage-crumb"
              >
                <ArrowLeft className="h-3 w-3 shrink-0" aria-hidden="true" />
                <span className="truncate">{resolveResultDisplayName(activePage.result)}</span>
              </button>
            ) : (
              <Search className="command-input-icon transition-colors group-focus-within:text-accent" strokeWidth={1.75} />
            )}

            <Command.Input
              ref={inputRef}
              placeholder={
                activePage
                  ? `Action for ${resolveResultDisplayName(activePage.result)}…`
                  : 'Search, or type a command'
              }
              className="command-input"
              autoFocus
              value={activePage ? subPageQuery : searchQuery}
              onValueChange={activePage ? setSubPageQuery : setSearchQuery}
            />

            {!activePage && isSearching && <span className="command-input-loading">Searching…</span>}

            {!activePage && mode === 'commands' && (
              <button
                type="button"
                onClick={() => togglePrefix('>')}
                onKeyDown={keepEnterOnButton}
                aria-pressed="true"
                className="command-mode-chip"
                title="Commands-only mode (>)"
              >
                <Terminal className="h-3 w-3" aria-hidden="true" />
                <span>&gt; Commands</span>
              </button>
            )}

            {!activePage && mode === 'routes' && (
              <button
                type="button"
                onClick={() => togglePrefix('/')}
                onKeyDown={keepEnterOnButton}
                aria-pressed="true"
                className="command-mode-chip"
                title="Routes and spaces mode (/)"
              >
                <Compass className="h-3 w-3" aria-hidden="true" />
                <span>/ Go to</span>
              </button>
            )}

            {!activePage && (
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
            )}
          </div>

          <div className="command-palette-body">
            <Command.List className="command-list">
              <Command.Empty className="command-empty">
                {searchError ? `Couldn't search. ${searchError}` : 'No matches.'}
              </Command.Empty>

              {activePage ? (
                <CommandPaletteSubPage
                  result={activePage.result}
                  cmd={cmd}
                  onOpen={handleSearchResultSelect}
                  onAskInChat={handleAskInChat}
                  onCopyPath={handleCopyPath}
                />
              ) : (
                <>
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

                  {/* cmdk sorts rows inside a group but leaves the groups in this order, and it
                      highlights the first row listed. A command the query names comes first. */}
                  {showCommands && (
                    <CommandPaletteStaticGroups
                      mode={mode}
                      cmd={cmd}
                      hasQuery={searchQuery.trim() !== ''}
                      frecency={frecency}
                      recentSearches={recentSearches}
                      recentDocuments={recentDocuments}
                      registeredGroups={registeredGroups}
                      spaces={spaces}
                      close={close}
                      onRecordUsage={recordUsage}
                      goTo={goTo}
                      goToImport={goToImport}
                      onSelectSpace={handleSelectSpace}
                      onRecentSearch={handleRecentSearch}
                      onClearRecentSearches={clearRecentSearches}
                      onRecentDocument={handleRecentDocument}
                      onAddFiles={handleAddFiles}
                      onAddFolder={handleAddFolder}
                      onShowKeyboardShortcuts={handleShowKeyboardShortcuts}
                      onClearCache={handleClearCache}
                    />
                  )}

                  {searchActive && searchResults.length > 0 && (
                    <Command.Group heading="Documents" className="command-group">
                      {searchResults.map((result) => {
                        const name = resolveResultDisplayName(result)
                        const path = resolveResultPath(result)
                        const clampedScore = Math.min(1, Math.max(0, result.score))
                        const relevancePct = Math.round(clampedScore * 100)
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
                                <div className="flex items-center justify-between gap-3">
                                  <span className="truncate text-sm text-text-primary group-aria-selected:font-medium">{name}</span>
                                  <span className="flex shrink-0 items-center gap-1.5">
                                    <span
                                      className="command-relevance-track"
                                      title={`${relevancePct}% relevance`}
                                      aria-label={`${relevancePct}% relevance`}
                                    >
                                      <span
                                        className="command-relevance-fill"
                                        style={{ transform: `scaleX(${Math.max(0.1, clampedScore)})` }}
                                      />
                                    </span>
                                    <ChevronRight
                                      className="h-3 w-3 text-text-muted opacity-0 transition-opacity duration-fast group-aria-selected:opacity-75"
                                      aria-hidden="true"
                                    />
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
                </>
              )}
            </Command.List>

            {showTwoPane && (
              <CommandPalettePreview
                isAskMode={!activePage && isAskMode}
                askQuestion={askQuestion}
                selectedValue={activePage ? `search-result-${activePage.result.id}` : selectedValue}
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
              <kbd className="kbd">↵</kbd> {activePage ? 'Run' : 'Open'}
            </span>
            {activePage ? (
              <span className="command-footer-hint">
                <kbd className="kbd">⌫</kbd> Back
              </span>
            ) : isHighlightedDocument ? (
              <span className="command-footer-hint">
                <kbd className="kbd">Tab</kbd> Actions
              </span>
            ) : null}
            {(activeSearchResult || (isAskMode && askQuestion)) && (
              <span className="command-footer-hint">
                <kbd className="kbd">{cmd}↵</kbd> Ask in Chat
              </span>
            )}
            {!activePage && (
              <>
                <span className="command-footer-hint">
                  <kbd className="kbd">&gt;</kbd> Commands
                </span>
                <span className="command-footer-hint">
                  <kbd className="kbd">/</kbd> Go to
                </span>
                <span className="command-footer-hint">
                  <kbd className="kbd">?</kbd> Ask AI
                </span>
              </>
            )}
            <span className="command-footer-hint">
              <kbd className="kbd">Esc</kbd> {activePage ? 'Back' : 'Close'}
            </span>
          </div>
        </Command>
      </DialogContent>
    </Dialog>
  )
}
