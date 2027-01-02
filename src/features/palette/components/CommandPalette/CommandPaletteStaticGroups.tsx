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
} from 'lucide-react'

import type { RecentItem } from '@/features/palette/hooks/useCommandPalette'
import { APP_WIDE_PALETTE_GROUPS, type PaletteCommand } from '@/shared/commands/paletteCommandsStore'
import { logger } from '@/utils/diagnostics/logger'

import { CommandItem } from '../CommandItem'

export interface RegisteredPaletteGroup {
  heading: string
  commands: PaletteCommand[]
}

interface CommandPaletteStaticGroupsProps {
  cmd: string
  recentSearches: RecentItem[]
  recentDocuments: RecentItem[]
  registeredGroups: RegisteredPaletteGroup[]
  close: () => void
  goTo: (path: string) => () => void
  goToImport: (tab: 'single-url' | 'files') => () => void
  onRecentSearch: (search: string) => void
  onClearRecentSearches: () => void
  onRecentDocument: (id: string, label: string) => void
  onAddFiles: () => void
  onAddFolder: () => void
  onShowKeyboardShortcuts: () => void
  onClearCache: () => void
}

export function CommandPaletteStaticGroups({
  cmd,
  recentSearches,
  recentDocuments,
  registeredGroups,
  close,
  goTo,
  goToImport,
  onRecentSearch,
  onClearRecentSearches,
  onRecentDocument,
  onAddFiles,
  onAddFolder,
  onShowKeyboardShortcuts,
  onClearCache,
}: CommandPaletteStaticGroupsProps) {
  const renderRegisteredGroup = (group: RegisteredPaletteGroup) => (
    <Command.Group key={group.heading} heading={group.heading} className="command-group">
      {group.commands.map((command) => (
        <CommandItem
          key={command.id}
          icon={command.icon ?? Zap}
          label={command.label}
          shortcut={command.shortcut}
          description={command.description}
          value={[command.label, ...(command.keywords ?? [])].join(' ')}
          onSelect={() => {
            close()
            void Promise.resolve(command.run()).catch((error: unknown) => {
              logger.error('Palette command failed:', { id: command.id, error })
            })
          }}
        />
      ))}
    </Command.Group>
  )

  return (
    <>
      {recentSearches.length > 0 && (
        <Command.Group heading="Recent searches" className="command-group">
          {recentSearches.map((search) => (
            <CommandItem
              key={search.id}
              icon={Clock}
              label={search.label}
              onSelect={() => onRecentSearch(search.label)}
              value={`recent-search-${search.label}`}
            />
          ))}
          <CommandItem
            icon={Trash2}
            label="Clear recent searches"
            onSelect={onClearRecentSearches}
            value="clear-recent-searches"
          />
        </Command.Group>
      )}

      {recentDocuments.length > 0 && (
        <Command.Group heading="Recent documents" className="command-group">
          {recentDocuments.map((doc) => (
            <CommandItem
              key={doc.id}
              icon={FileText}
              label={doc.label}
              onSelect={() => onRecentDocument(doc.id, doc.label)}
              value={`recent-doc-${doc.id}`}
            />
          ))}
        </Command.Group>
      )}

      {registeredGroups.filter((group) => !APP_WIDE_PALETTE_GROUPS.has(group.heading)).map(renderRegisteredGroup)}

      <Command.Group heading="New" className="command-group">
        <CommandItem icon={BookOpen} label="New learning program" onSelect={goTo('/studio?new=1')} />
        <CommandItem icon={MessageSquarePlus} label="New conversation" shortcut={`${cmd}N`} onSelect={goTo('/chat?new=1')} />
        <CommandItem icon={NotebookPen} label="New journal entry" onSelect={goTo('/journals?new=1')} />
        <CommandItem icon={FilePlus} label="Add files" onSelect={onAddFiles} />
        <CommandItem icon={FolderPlus} label="Add folder" onSelect={onAddFolder} />
        <CommandItem icon={Globe} label="Add web page" onSelect={goToImport('single-url')} />
      </Command.Group>

      <Command.Group heading="Go to" className="command-group">
        <CommandItem icon={Home} label="Home" shortcut={`${cmd}0`} onSelect={goTo('/home')} />
        <CommandItem icon={Search} label="Search" shortcut={`${cmd}1`} onSelect={goTo('/search')} />
        <CommandItem icon={FolderOpen} label="Library" shortcut={`${cmd}2`} onSelect={goTo('/files')} />
        <CommandItem icon={NotebookPen} label="Journal" shortcut={`${cmd}3`} onSelect={goTo('/journals')} />
        <CommandItem icon={MessageCircle} label="Chat" shortcut={`${cmd}4`} onSelect={goTo('/chat')} />
        <CommandItem icon={Bookmark} label="References" shortcut={`${cmd}5`} onSelect={goTo('/references')} />
        <CommandItem icon={FolderTree} label="Explorer" shortcut={`${cmd}6`} onSelect={goTo('/explorer')} />
        <CommandItem icon={BookOpen} label="Studio" shortcut={`${cmd}7`} onSelect={goTo('/studio')} />
        <CommandItem icon={GitCompareArrows} label="Review" shortcut={`${cmd}8`} onSelect={goTo('/review')} />
        <CommandItem icon={Brain} label="Memory" shortcut={`${cmd}9`} onSelect={goTo('/memory')} />
        <CommandItem icon={Columns3} label="Compare" onSelect={goTo('/compare')} />
        <CommandItem icon={Layers} label="Flashcards" onSelect={goTo('/studio?section=flashcards')} />
        <CommandItem icon={FileSearch} label="Review drills" onSelect={goTo('/studio?drills=open')} />
        <CommandItem icon={FilePlus2} label="Import" shortcut={`${cmd}I`} onSelect={goToImport('files')} />
        <CommandItem icon={SettingsIcon} label="Settings" shortcut={`${cmd},`} onSelect={goTo('/settings')} />
      </Command.Group>

      {registeredGroups.filter((group) => APP_WIDE_PALETTE_GROUPS.has(group.heading)).map(renderRegisteredGroup)}

      <Command.Group heading="More" className="command-group">
        <CommandItem icon={Keyboard} label="Keyboard shortcuts" shortcut="?" onSelect={onShowKeyboardShortcuts} />
        <CommandItem icon={Trash2} label="Clear search cache" onSelect={onClearCache} />
      </Command.Group>
    </>
  )
}
