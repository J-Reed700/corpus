import {
  Bookmark,
  BookOpen,
  Brain,
  Columns3,
  FilePlus,
  FilePlus2,
  FileSearch,
  FolderOpen,
  FolderPlus,
  FolderTree,
  GitCompareArrows,
  Globe,
  Home,
  Keyboard,
  Layers,
  MessageCircle,
  MessageSquarePlus,
  NotebookPen,
  Search,
  Settings as SettingsIcon,
  Trash2,
  Zap,
} from 'lucide-react'

import type { PaletteMode } from '@/features/palette/model/fuzzyRank'
import { APP_WIDE_PALETTE_GROUPS } from '@/shared/commands/paletteCommandsStore'
import type { SearchResult } from '@/types'
import { logger } from '@/utils/diagnostics/logger'
import { handleAsyncEvent } from '@/utils/ui/promiseHandlers'

import type { RegisteredPaletteGroup } from './CommandPaletteStaticGroups'
import type { PaletteCommandEntry, VirtualPaletteRow } from './VirtualizedCommandRows'

export interface BuildPaletteCommandsParams {
  cmd: string
  registeredGroups: readonly RegisteredPaletteGroup[]
  close: () => void
  onRecordUsage: (id: string) => void
  goTo: (path: string, usageId?: string) => () => void
  goToImport: (tab: 'single-url' | 'files') => () => void
  onAddFiles: () => void
  onAddFolder: () => void
  onShowKeyboardShortcuts: () => void
  onClearCache: () => void
}

/**
 * Builds the canonical flat list of palette commands (screen-registered, New,
 * Go to, app-wide registered, More) so they can be fuzzy-ranked + frecency-scored
 * alongside live document search results.
 */
export function buildPaletteCommands({
  cmd,
  registeredGroups,
  close,
  onRecordUsage,
  goTo,
  goToImport,
  onAddFiles,
  onAddFolder,
  onShowKeyboardShortcuts,
  onClearCache,
}: BuildPaletteCommandsParams): PaletteCommandEntry[] {
  const entries: PaletteCommandEntry[] = []

  const pushRegistered = (appWide: boolean) => {
    for (const group of registeredGroups) {
      if (APP_WIDE_PALETTE_GROUPS.has(group.heading) !== appWide) continue
      for (const command of group.commands) {
        entries.push({
          id: `reg:${command.id}`,
          group: group.heading,
          label: command.label,
          value: `reg-${command.id}-${command.label}`,
          icon: command.icon ?? Zap,
          shortcut: command.shortcut,
          description: command.description,
          keywords: command.keywords,
          onSelect: () => {
            onRecordUsage(`reg:${command.id}`)
            close()
            void Promise.resolve(command.run()).catch((error: unknown) => {
              logger.error('Palette command failed:', { id: command.id, error })
            })
          },
        })
      }
    }
  }

  // Screen-specific registered commands first.
  pushRegistered(false)

  // New
  entries.push(
    { id: 'new:program', group: 'New', label: 'New learning program', value: 'new-learning-program', icon: BookOpen, keywords: ['course', 'studio'], onSelect: goTo('/studio?new=1', 'new:program') },
    { id: 'new:chat', group: 'New', label: 'New conversation', value: 'new-conversation', icon: MessageSquarePlus, shortcut: `${cmd}N`, keywords: ['chat', 'ask'], onSelect: goTo('/chat?new=1', 'new:chat') },
    { id: 'new:journal', group: 'New', label: 'New journal entry', value: 'new-journal-entry', icon: NotebookPen, keywords: ['daily', 'note', 'write'], onSelect: goTo('/journals?new=1', 'new:journal') },
    { id: 'action:add-files', group: 'New', label: 'Add files', value: 'add-files', icon: FilePlus, keywords: ['import', 'upload', 'index'], onSelect: onAddFiles },
    { id: 'action:add-folder', group: 'New', label: 'Add folder', value: 'add-folder', icon: FolderPlus, keywords: ['directory', 'import', 'index'], onSelect: onAddFolder },
    { id: 'import:single-url', group: 'New', label: 'Add web page', value: 'add-web-page', icon: Globe, keywords: ['url', 'link', 'import'], onSelect: goToImport('single-url') },
  )

  // Go to
  entries.push(
    { id: 'go:/home', group: 'Go to', label: 'Home', value: 'go-home', icon: Home, shortcut: `${cmd}0`, keywords: ['dashboard'], onSelect: goTo('/home', 'go:/home') },
    { id: 'go:/search', group: 'Go to', label: 'Search', value: 'go-search', icon: Search, shortcut: `${cmd}1`, keywords: ['find'], onSelect: goTo('/search', 'go:/search') },
    { id: 'go:/files', group: 'Go to', label: 'Library', value: 'go-library', icon: FolderOpen, shortcut: `${cmd}2`, keywords: ['files', 'documents'], onSelect: goTo('/files', 'go:/files') },
    { id: 'go:/journals', group: 'Go to', label: 'Journal', value: 'go-journal', icon: NotebookPen, shortcut: `${cmd}3`, keywords: ['daily', 'notes'], onSelect: goTo('/journals', 'go:/journals') },
    { id: 'go:/chat', group: 'Go to', label: 'Chat', value: 'go-chat', icon: MessageCircle, shortcut: `${cmd}4`, keywords: ['conversations', 'ask'], onSelect: goTo('/chat', 'go:/chat') },
    { id: 'go:/references', group: 'Go to', label: 'References', value: 'go-references', icon: Bookmark, shortcut: `${cmd}5`, keywords: ['bookmarks', 'saved', 'citations'], onSelect: goTo('/references', 'go:/references') },
    { id: 'go:/explorer', group: 'Go to', label: 'Explorer', value: 'go-explorer', icon: FolderTree, shortcut: `${cmd}6`, keywords: ['code', 'files', 'repo'], onSelect: goTo('/explorer', 'go:/explorer') },
    { id: 'go:/studio', group: 'Go to', label: 'Studio', value: 'go-studio', icon: BookOpen, shortcut: `${cmd}7`, keywords: ['learning', 'courses'], onSelect: goTo('/studio', 'go:/studio') },
    { id: 'go:/review', group: 'Go to', label: 'Review', value: 'go-review', icon: GitCompareArrows, shortcut: `${cmd}8`, keywords: ['git', 'diff', 'pr'], onSelect: goTo('/review', 'go:/review') },
    { id: 'go:/memory', group: 'Go to', label: 'Memory', value: 'go-memory', icon: Brain, shortcut: `${cmd}9`, keywords: ['facts', 'recall'], onSelect: goTo('/memory', 'go:/memory') },
    { id: 'go:/compare', group: 'Go to', label: 'Compare', value: 'go-compare', icon: Columns3, keywords: ['models', 'side by side'], onSelect: goTo('/compare', 'go:/compare') },
    { id: 'go:/studio?section=flashcards', group: 'Go to', label: 'Flashcards', value: 'go-flashcards', icon: Layers, keywords: ['cards', 'study', 'srs'], onSelect: goTo('/studio?section=flashcards', 'go:/studio?section=flashcards') },
    { id: 'go:/studio?drills=open', group: 'Go to', label: 'Review drills', value: 'go-drills', icon: FileSearch, keywords: ['practice', 'quiz'], onSelect: goTo('/studio?drills=open', 'go:/studio?drills=open') },
    { id: 'import:files', group: 'Go to', label: 'Import', value: 'go-import', icon: FilePlus2, shortcut: `${cmd}I`, keywords: ['ingest', 'add'], onSelect: goToImport('files') },
    { id: 'go:/settings', group: 'Go to', label: 'Settings', value: 'go-settings', icon: SettingsIcon, shortcut: `${cmd},`, keywords: ['preferences', 'config', 'models', 'vault'], onSelect: goTo('/settings', 'go:/settings') },
  )

  // App-wide registered commands after Go to.
  pushRegistered(true)

  // More
  entries.push(
    { id: 'action:shortcuts', group: 'More', label: 'Keyboard shortcuts', value: 'keyboard-shortcuts', icon: Keyboard, shortcut: '?', keywords: ['hotkeys', 'keys', 'help'], onSelect: onShowKeyboardShortcuts },
    { id: 'action:clear-cache', group: 'More', label: 'Clear search cache', value: 'clear-search-cache', icon: Trash2, keywords: ['reset', 'cache'], onSelect: onClearCache },
  )

  return entries
}

export interface BuildVirtualRowsParams {
  isAskMode: boolean
  isDefaultEmptyView: boolean
  mode: PaletteMode
  searchActive: boolean
  searchResults: readonly SearchResult[]
  allCommandEntries: readonly PaletteCommandEntry[]
  recentSearchEntries: readonly PaletteCommandEntry[]
  recentDocEntries: readonly PaletteCommandEntry[]
  rankedCommands: readonly PaletteCommandEntry[]
  rankedSpaces: readonly PaletteCommandEntry[]
  rankedRecentDocs: readonly PaletteCommandEntry[]
  rankedReferences: readonly PaletteCommandEntry[]
  onSelectSearchResult: (result: SearchResult) => Promise<void>
}

/** Flattens grouped palette results into virtualizer rows when lists grow long. */
export function buildVirtualPaletteRows({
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
  onSelectSearchResult,
}: BuildVirtualRowsParams): VirtualPaletteRow[] {
  if (isAskMode) return []

  const rows: VirtualPaletteRow[] = []
  const appendGroup = (heading: string, entries: readonly PaletteCommandEntry[]) => {
    if (entries.length === 0) return
    rows.push({ kind: 'heading', key: `h:${heading}`, heading })
    for (const entry of entries) {
      rows.push({ kind: 'command', key: entry.id, entry })
    }
  }

  if (isDefaultEmptyView) {
    if (recentSearchEntries.length > 0) appendGroup('Recent searches', recentSearchEntries)
    if (recentDocEntries.length > 0) appendGroup('Recent documents', recentDocEntries)
    let currentGroup = ''
    for (const entry of allCommandEntries) {
      if (entry.group !== currentGroup) {
        currentGroup = entry.group
        rows.push({ kind: 'heading', key: `h:${currentGroup}`, heading: currentGroup })
      }
      rows.push({ kind: 'command', key: entry.id, entry })
    }
    return rows
  }

  if (searchActive && searchResults.length > 0) {
    rows.push({ kind: 'heading', key: 'h:Documents', heading: 'Documents' })
    for (const result of searchResults) {
      const name = result.metadata.filename ?? result.title
      const path = result.path ?? (typeof result.metadata.path === 'string' ? result.metadata.path : '')
      rows.push({
        kind: 'document',
        key: `doc:${result.id}`,
        value: `search-result-${result.id}`,
        name,
        path,
        score: result.score.toFixed(2),
        onSelect: handleAsyncEvent(() => onSelectSearchResult(result)),
      })
    }
  }

  if (mode === 'commands') {
    appendGroup('Commands', rankedCommands)
  } else if (mode === 'spaces') {
    appendGroup('Spaces', rankedSpaces)
    appendGroup('Recent documents', rankedRecentDocs)
  } else if (mode === 'references') {
    appendGroup('References', rankedReferences)
  } else {
    appendGroup('Commands', rankedCommands)
    appendGroup('Spaces', rankedSpaces)
  }

  return rows
}
