import { useMemo } from 'react'

import { Command } from 'cmdk'
import {
  Bookmark,
  BookOpen,
  Brain,
  Clock,
  Columns3,
  FilePlus,
  FilePlus2,
  FileSearch,
  FileText,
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
  type LucideIcon,
} from 'lucide-react'

import type { RecentItem } from '@/features/palette/hooks/useCommandPalette'
import { sortByFrecency, type FrecencyMap } from '@/features/palette/model/frecency'
import type { PaletteMode } from '@/features/palette/model/paletteMode'
import { APP_WIDE_PALETTE_GROUPS, type PaletteCommand } from '@/shared/commands/paletteCommandsStore'
import type { ConversationSpaceDto } from '@/types'
import { logger } from '@/utils/diagnostics/logger'

import { CommandItem } from '../CommandItem'

export interface RegisteredPaletteGroup {
  heading: string
  commands: PaletteCommand[]
}

export interface StaticPaletteDescriptor {
  id: string
  label: string
  value: string
  icon: LucideIcon
  shortcut?: string
  keywords?: string[]
  run: () => void
}

interface CommandPaletteStaticGroupsProps {
  mode: Exclude<PaletteMode, 'ask'>
  cmd: string
  /** Whether anything is typed. */
  hasQuery: boolean
  frecency: FrecencyMap
  recentSearches: RecentItem[]
  recentDocuments: RecentItem[]
  registeredGroups: RegisteredPaletteGroup[]
  spaces: ConversationSpaceDto[]
  close: () => void
  onRecordUsage: (commandId: string) => void
  goTo: (path: string) => () => void
  goToImport: (tab: 'single-url' | 'files') => () => void
  onSelectSpace: (space: ConversationSpaceDto) => void
  onRecentSearch: (search: string) => void
  onClearRecentSearches: () => void
  onRecentDocument: (id: string, label: string) => void
  onAddFiles: () => void
  onAddFolder: () => void
  onShowKeyboardShortcuts: () => void
  onClearCache: () => void
}

export function buildStaticCommandValueMap(
  registeredGroups: RegisteredPaletteGroup[],
  spaces: ConversationSpaceDto[],
): Map<string, string> {
  const map = new Map<string, string>()
  const entries: Array<[string, string]> = [
    ['New learning program', 'new.learning'],
    ['New conversation', 'new.chat'],
    ['New journal entry', 'new.journal'],
    ['Add files', 'new.files'],
    ['Add folder', 'new.folder'],
    ['Add web page', 'new.web'],
    ['Home', 'go.home'],
    ['Search', 'go.search'],
    ['Library', 'go.files'],
    ['Journal', 'go.journals'],
    ['Chat', 'go.chat'],
    ['References', 'go.references'],
    ['Explorer', 'go.explorer'],
    ['Studio', 'go.studio'],
    ['Review', 'go.review'],
    ['Memory', 'go.memory'],
    ['Compare', 'go.compare'],
    ['Flashcards', 'go.flashcards'],
    ['Review drills', 'go.drills'],
    ['Import', 'go.import'],
    ['Settings', 'go.settings'],
    ['Keyboard shortcuts', 'more.shortcuts'],
    ['Clear search cache', 'more.clearCache'],
  ]
  for (const [label, id] of entries) {
    map.set(label, id)
    map.set(label.toLowerCase(), id)
  }
  for (const group of registeredGroups) {
    for (const command of group.commands) {
      const value = [command.label, ...(command.keywords ?? [])].join(' ')
      map.set(value, command.id)
      map.set(value.toLowerCase(), command.id)
    }
  }
  for (const space of spaces) {
    map.set(`space-${space.id}`, `space.${space.id}`)
  }
  return map
}

export function CommandPaletteStaticGroups({
  mode,
  cmd,
  hasQuery,
  frecency,
  recentSearches,
  recentDocuments,
  registeredGroups,
  spaces,
  close,
  onRecordUsage,
  goTo,
  goToImport,
  onSelectSpace,
  onRecentSearch,
  onClearRecentSearches,
  onRecentDocument,
  onAddFiles,
  onAddFolder,
  onShowKeyboardShortcuts,
  onClearCache,
}: CommandPaletteStaticGroupsProps) {
  const newCommands = useMemo<StaticPaletteDescriptor[]>(
    () =>
      sortByFrecency(
        [
          { id: 'new.learning', icon: BookOpen, label: 'New learning program', value: 'New learning program', run: goTo('/studio?new=1') },
          { id: 'new.chat', icon: MessageSquarePlus, label: 'New conversation', value: 'New conversation', shortcut: `${cmd}N`, run: goTo('/chat?new=1') },
          { id: 'new.journal', icon: NotebookPen, label: 'New journal entry', value: 'New journal entry', run: goTo('/journals?new=1') },
          { id: 'new.files', icon: FilePlus, label: 'Add files', value: 'Add files', run: onAddFiles },
          { id: 'new.folder', icon: FolderPlus, label: 'Add folder', value: 'Add folder', run: onAddFolder },
          { id: 'new.web', icon: Globe, label: 'Add web page', value: 'Add web page', run: goToImport('single-url') },
        ],
        frecency,
      ),
    [cmd, frecency, goTo, goToImport, onAddFiles, onAddFolder],
  )

  const goToCommands = useMemo<StaticPaletteDescriptor[]>(
    () =>
      sortByFrecency(
        [
          { id: 'go.home', icon: Home, label: 'Home', value: 'Home', shortcut: `${cmd}0`, run: goTo('/home') },
          { id: 'go.search', icon: Search, label: 'Search', value: 'Search', shortcut: `${cmd}1`, run: goTo('/search') },
          { id: 'go.files', icon: FolderOpen, label: 'Library', value: 'Library', shortcut: `${cmd}2`, run: goTo('/files') },
          { id: 'go.journals', icon: NotebookPen, label: 'Journal', value: 'Journal', shortcut: `${cmd}3`, run: goTo('/journals') },
          { id: 'go.chat', icon: MessageCircle, label: 'Chat', value: 'Chat', shortcut: `${cmd}4`, run: goTo('/chat') },
          { id: 'go.references', icon: Bookmark, label: 'References', value: 'References', shortcut: `${cmd}5`, run: goTo('/references') },
          { id: 'go.explorer', icon: FolderTree, label: 'Explorer', value: 'Explorer', shortcut: `${cmd}6`, run: goTo('/explorer') },
          { id: 'go.studio', icon: BookOpen, label: 'Studio', value: 'Studio', shortcut: `${cmd}7`, run: goTo('/studio') },
          { id: 'go.review', icon: GitCompareArrows, label: 'Review', value: 'Review', shortcut: `${cmd}8`, run: goTo('/review') },
          { id: 'go.memory', icon: Brain, label: 'Memory', value: 'Memory', shortcut: `${cmd}9`, run: goTo('/memory') },
          { id: 'go.compare', icon: Columns3, label: 'Compare', value: 'Compare', run: goTo('/compare') },
          { id: 'go.flashcards', icon: Layers, label: 'Flashcards', value: 'Flashcards', run: goTo('/studio?section=flashcards') },
          { id: 'go.drills', icon: FileSearch, label: 'Review drills', value: 'Review drills', run: goTo('/studio?drills=open') },
          { id: 'go.import', icon: FilePlus2, label: 'Import', value: 'Import', shortcut: `${cmd}I`, run: goToImport('files') },
          { id: 'go.settings', icon: SettingsIcon, label: 'Settings', value: 'Settings', shortcut: `${cmd},`, keywords: ['theme', 'preferences', 'display'], run: goTo('/settings') },
        ],
        frecency,
      ),
    [cmd, frecency, goTo, goToImport],
  )

  const moreCommands = useMemo<StaticPaletteDescriptor[]>(
    () =>
      sortByFrecency(
        [
          { id: 'more.shortcuts', icon: Keyboard, label: 'Keyboard shortcuts', value: 'Keyboard shortcuts', run: onShowKeyboardShortcuts },
          { id: 'more.clearCache', icon: Trash2, label: 'Clear search cache', value: 'Clear search cache', run: onClearCache },
        ],
        frecency,
      ),
    [frecency, onClearCache, onShowKeyboardShortcuts],
  )

  const sortedSpaces = useMemo(
    () => sortByFrecency(spaces.map((space) => ({ id: `space.${space.id}`, space })), frecency),
    [spaces, frecency],
  )

  const renderRegisteredGroup = (group: RegisteredPaletteGroup) => (
    <Command.Group key={group.heading} heading={group.heading} className="command-group">
      {sortByFrecency(group.commands, frecency).map((command) => (
        <CommandItem
          key={command.id}
          icon={command.icon ?? Zap}
          label={command.label}
          shortcut={command.shortcut}
          description={command.description}
          keywords={command.keywords}
          value={[command.label, ...(command.keywords ?? [])].join(' ')}
          onSelect={() => {
            onRecordUsage(command.id)
            close()
            void Promise.resolve(command.run()).catch((error: unknown) => {
              logger.error('Palette command failed:', { id: command.id, error })
            })
          }}
        />
      ))}
    </Command.Group>
  )

  const renderStaticItem = (item: StaticPaletteDescriptor) => (
    <CommandItem
      key={item.id}
      icon={item.icon}
      label={item.label}
      shortcut={item.shortcut}
      keywords={item.keywords}
      value={item.value}
      onSelect={() => {
        onRecordUsage(item.id)
        item.run()
      }}
    />
  )

  if (mode === 'routes') {
    return (
      <>
        <Command.Group heading="Go to" className="command-group">
          {goToCommands.map(renderStaticItem)}
        </Command.Group>

        {sortedSpaces.length > 0 && (
          <Command.Group heading="Spaces" className="command-group">
            {sortedSpaces.map(({ id, space }) => (
              <CommandItem
                key={id}
                icon={Layers}
                label={space.name}
                description={space.description ?? undefined}
                keywords={space.description ? [space.name, space.description] : [space.name]}
                value={`space-${space.id}`}
                onSelect={() => {
                  onRecordUsage(id)
                  onSelectSpace(space)
                }}
              />
            ))}
          </Command.Group>
        )}
      </>
    )
  }

  return (
    <>
      {mode === 'all' && recentSearches.length > 0 && (
        <Command.Group heading="Recent searches" className="command-group">
          {recentSearches.map((search) => (
            <CommandItem
              key={search.id}
              icon={Clock}
              label={search.label}
              onSelect={() => onRecentSearch(search.label)}
              value={`recent-search-${search.label}`}
              keywords={[search.label]}
            />
          ))}
          {/* It cannot be undone, so it is never what Enter picks for a few typed letters. */}
          {!hasQuery && (
            <CommandItem
              icon={Trash2}
              label="Clear recent searches"
              onSelect={onClearRecentSearches}
              value="clear-recent-searches"
            />
          )}
        </Command.Group>
      )}

      {mode === 'all' && recentDocuments.length > 0 && (
        <Command.Group heading="Recent documents" className="command-group">
          {recentDocuments.map((doc) => (
            <CommandItem
              key={doc.id}
              icon={FileText}
              label={doc.label}
              onSelect={() => onRecentDocument(doc.id, doc.label)}
              value={`recent-doc-${doc.id}`}
              keywords={[doc.label]}
            />
          ))}
        </Command.Group>
      )}

      {registeredGroups.filter((group) => !APP_WIDE_PALETTE_GROUPS.has(group.heading)).map(renderRegisteredGroup)}

      <Command.Group heading="New" className="command-group">
        {newCommands.map(renderStaticItem)}
      </Command.Group>

      <Command.Group heading="Go to" className="command-group">
        {goToCommands.map(renderStaticItem)}
      </Command.Group>

      {registeredGroups.filter((group) => APP_WIDE_PALETTE_GROUPS.has(group.heading)).map(renderRegisteredGroup)}

      <Command.Group heading="More" className="command-group">
        {moreCommands.map(renderStaticItem)}
      </Command.Group>
    </>
  )
}
