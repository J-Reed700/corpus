import { Command } from 'cmdk'
import { Copy, FileText, Sparkles } from 'lucide-react'

import type { SearchResult } from '@/types'
import { handleAsyncEvent } from '@/utils/ui/promiseHandlers'

import { CommandItem } from '../CommandItem'

export interface DocumentActionsSubPageProps {
  result: SearchResult
  cmd: string
  onOpen: (result: SearchResult) => Promise<void>
  onAskInChat: (prompt: string, documentId?: string) => void
  onCopyPath: (path: string) => Promise<void>
}

export function resolveResultPath(result: SearchResult): string {
  const metadataPath = result.metadata.path
  return result.path ?? (typeof metadataPath === 'string' ? metadataPath : '')
}

export function resolveResultDisplayName(result: SearchResult): string {
  return result.metadata.filename ?? result.title ?? 'Untitled document'
}

/**
 * Stacked nested action sub-page for a highlighted document search result.
 * Reached via `Tab` or `→`; popped back via `Backspace` (on empty input) or `Esc`.
 */
export function CommandPaletteSubPage({
  result,
  cmd,
  onOpen,
  onAskInChat,
  onCopyPath,
}: DocumentActionsSubPageProps) {
  const filePath = resolveResultPath(result)
  const docId = result.documentId || result.id

  return (
    <Command.Group heading="Actions" className="command-group">
      <CommandItem
        icon={FileText}
        label="Open"
        shortcut="↵"
        description={filePath || undefined}
        value="subpage-action-open"
        keywords={['open', 'view', 'read', 'document']}
        onSelect={handleAsyncEvent(() => onOpen(result))}
      />
      <CommandItem
        icon={Sparkles}
        label="Ask in Chat"
        shortcut={`${cmd}↵`}
        description="Start a grounded conversation with this document"
        value="subpage-action-ask"
        keywords={['ask', 'chat', 'ai', 'question']}
        onSelect={() => onAskInChat('', docId)}
      />
      {filePath ? (
        <CommandItem
          icon={Copy}
          label="Copy Path"
          description={filePath}
          value="subpage-action-copy-path"
          keywords={['copy', 'path', 'clipboard', filePath]}
          onSelect={handleAsyncEvent(() => onCopyPath(filePath))}
        />
      ) : null}
    </Command.Group>
  )
}
