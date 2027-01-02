import type { RefObject } from 'react'

import { Command } from 'cmdk'
import { FileText, Sparkles } from 'lucide-react'

import type { RecentItem } from '@/features/palette/hooks/useCommandPalette'
import type { PaletteMode } from '@/features/palette/model/fuzzyRank'
import type { SearchResult } from '@/types'
import { handleAsyncEvent } from '@/utils/ui/promiseHandlers'

import { CommandPaletteStaticGroups, type RegisteredPaletteGroup } from './CommandPaletteStaticGroups'
import {
  VirtualizedCommandRows,
  type PaletteCommandEntry,
  type VirtualPaletteRow,
} from './VirtualizedCommandRows'
import { CommandItem } from '../CommandItem'

export interface CommandPaletteResultsProps {
  listRef: RefObject<HTMLDivElement | null>
  cmd: string
  mode: PaletteMode
  isAskMode: boolean
  askQuestion: string
  isDefaultEmptyView: boolean
  useVirtualizedList: boolean
  virtualRows: readonly VirtualPaletteRow[]
  searchActive: boolean
  searchError: string | null
  searchResults: readonly SearchResult[]
  recentSearches: RecentItem[]
  recentDocuments: RecentItem[]
  registeredGroups: RegisteredPaletteGroup[]
  rankedCommands: readonly PaletteCommandEntry[]
  rankedSpaces: readonly PaletteCommandEntry[]
  rankedRecentDocs: readonly PaletteCommandEntry[]
  rankedReferences: readonly PaletteCommandEntry[]
  close: () => void
  goTo: (path: string) => () => void
  goToImport: (tab: 'single-url' | 'files') => () => void
  onAskInChat: (prompt: string, documentId?: string) => void
  onSelectSearchResult: (result: SearchResult) => Promise<void>
  onRecentSearch: (search: string) => void
  onClearRecentSearches: () => void
  onRecentDocument: (id: string, label: string) => void
  onAddFiles: () => void
  onAddFolder: () => void
  onShowKeyboardShortcuts: () => void
  onClearCache: () => void
}

export function CommandPaletteResults({
  listRef,
  cmd,
  mode,
  isAskMode,
  askQuestion,
  isDefaultEmptyView,
  useVirtualizedList,
  virtualRows,
  searchActive,
  searchError,
  searchResults,
  recentSearches,
  recentDocuments,
  registeredGroups,
  rankedCommands,
  rankedSpaces,
  rankedRecentDocs,
  rankedReferences,
  close,
  goTo,
  goToImport,
  onAskInChat,
  onSelectSearchResult,
  onRecentSearch,
  onClearRecentSearches,
  onRecentDocument,
  onAddFiles,
  onAddFolder,
  onShowKeyboardShortcuts,
  onClearCache,
}: CommandPaletteResultsProps) {
  return (
    <Command.List ref={listRef} className="command-list">
      <Command.Empty className="command-empty">
        {searchError ? `Couldn't search. ${searchError}` : 'No matches.'}
      </Command.Empty>

      {isAskMode && (
        <Command.Group heading="Ask in Chat" className="command-group">
          <Command.Item
            value="ask-in-chat"
            onSelect={() => onAskInChat(askQuestion)}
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

      {useVirtualizedList ? (
        <VirtualizedCommandRows rows={virtualRows} scrollElementRef={listRef} />
      ) : (
        <>
          {searchActive && searchResults.length > 0 && (
            <Command.Group heading="Documents" className="command-group">
              {searchResults.map((result) => {
                const name = result.metadata.filename ?? result.title
                const path = result.path ?? (typeof result.metadata.path === 'string' ? result.metadata.path : '')
                return (
                  <Command.Item
                    key={result.id}
                    value={`search-result-${result.id}`}
                    onSelect={handleAsyncEvent(() => onSelectSearchResult(result))}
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

          {isDefaultEmptyView && (
            <CommandPaletteStaticGroups
              cmd={cmd}
              recentSearches={recentSearches}
              recentDocuments={recentDocuments}
              registeredGroups={registeredGroups}
              close={close}
              goTo={goTo}
              goToImport={goToImport}
              onRecentSearch={onRecentSearch}
              onClearRecentSearches={onClearRecentSearches}
              onRecentDocument={onRecentDocument}
              onAddFiles={onAddFiles}
              onAddFolder={onAddFolder}
              onShowKeyboardShortcuts={onShowKeyboardShortcuts}
              onClearCache={onClearCache}
            />
          )}

          {!isDefaultEmptyView && !isAskMode && rankedCommands.length > 0 && (
            <Command.Group heading="Commands" className="command-group">
              {rankedCommands.map((entry) => (
                <CommandItem
                  key={entry.id}
                  icon={entry.icon}
                  label={entry.label}
                  shortcut={entry.shortcut}
                  description={entry.description}
                  value={entry.value}
                  onSelect={entry.onSelect}
                />
              ))}
            </Command.Group>
          )}

          {!isDefaultEmptyView && rankedSpaces.length > 0 && (
            <Command.Group heading="Spaces" className="command-group">
              {rankedSpaces.map((entry) => (
                <CommandItem
                  key={entry.id}
                  icon={entry.icon}
                  label={entry.label}
                  description={entry.description}
                  value={entry.value}
                  onSelect={entry.onSelect}
                />
              ))}
            </Command.Group>
          )}

          {mode === 'spaces' && rankedRecentDocs.length > 0 && (
            <Command.Group heading="Recent documents" className="command-group">
              {rankedRecentDocs.map((entry) => (
                <CommandItem
                  key={entry.id}
                  icon={entry.icon}
                  label={entry.label}
                  value={entry.value}
                  onSelect={entry.onSelect}
                />
              ))}
            </Command.Group>
          )}

          {mode === 'references' && rankedReferences.length > 0 && (
            <Command.Group heading="References" className="command-group">
              {rankedReferences.map((entry) => (
                <CommandItem
                  key={entry.id}
                  icon={entry.icon}
                  label={entry.label}
                  description={entry.description}
                  value={entry.value}
                  onSelect={entry.onSelect}
                />
              ))}
            </Command.Group>
          )}
        </>
      )}
    </Command.List>
  )
}
