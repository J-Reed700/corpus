import type { KeyboardEvent as ReactKeyboardEvent } from 'react'

import { ArrowUpRight, Sparkles } from 'lucide-react'

import type { SearchResult } from '@/types'
import { handleAsyncEvent } from '@/utils/ui/promiseHandlers'

interface CommandPalettePreviewProps {
  isAskMode: boolean
  askQuestion: string
  selectedValue: string
  activeSearchResult: SearchResult | null
  searchResultCount: number
  onKeepEnterOnButton: (event: ReactKeyboardEvent<HTMLElement>) => void
  onAskInChat: (prompt: string, documentId?: string) => void
  onOpenSearchResult: (result: SearchResult) => Promise<void>
}

export function CommandPalettePreview({
  isAskMode,
  askQuestion,
  selectedValue,
  activeSearchResult,
  searchResultCount,
  onKeepEnterOnButton,
  onAskInChat,
  onOpenSearchResult,
}: CommandPalettePreviewProps) {
  return (
    <aside className="command-preview-pane" aria-label="Result preview" onKeyDown={onKeepEnterOnButton}>
      {isAskMode && (!selectedValue.startsWith('search-result-') || !activeSearchResult) ? (
        <>
          <div className="space-y-3">
            <div className="flex items-center justify-between gap-2">
              <span className="inline-flex items-center gap-1 rounded bg-accent-muted px-1.5 py-0.5 text-xxs font-medium text-accent">
                <Sparkles className="h-3 w-3" aria-hidden="true" />
                Ask your library
              </span>
              {searchResultCount > 0 && (
                <span className="font-mono text-xxs tabular-nums text-text-muted">
                  {searchResultCount} matching {searchResultCount === 1 ? 'source' : 'sources'}
                </span>
              )}
            </div>
            <p className="text-sm font-medium text-text-primary">
              {askQuestion || 'Type any question after ?'}
            </p>
            <p className="text-xs leading-relaxed text-text-tertiary">
              Press Enter to launch a grounded conversation with your question ready in the composer.
            </p>
          </div>
          <div className="flex items-center justify-end gap-2 border-t border-border-subtle pt-3">
            <button
              type="button"
              onClick={() => onAskInChat(askQuestion)}
              className="pressable inline-flex h-7 items-center gap-1.5 rounded-md bg-action px-3 text-xs font-medium text-action-fg shadow-action transition-colors duration-fast hover:bg-action-hover"
            >
              <span>Ask in Chat</span>
              <ArrowUpRight className="h-3.5 w-3.5" aria-hidden="true" />
            </button>
          </div>
        </>
      ) : activeSearchResult ? (
        <>
          <div className="space-y-3">
            <div className="flex items-center justify-between gap-2">
              <span className="text-xxs font-medium uppercase tracking-[0.06em] text-accent">
                Document preview
              </span>
              <span className="font-mono text-xxs tabular-nums text-text-muted">
                {Math.round(Math.min(1, Math.max(0, activeSearchResult.score)) * 100)}% relevance
              </span>
            </div>
            <div>
              <div className="text-sm font-semibold text-text-primary">
                {activeSearchResult.title || activeSearchResult.metadata.filename || 'Untitled document'}
              </div>
              {activeSearchResult.title &&
                activeSearchResult.metadata.filename &&
                activeSearchResult.title !== activeSearchResult.metadata.filename && (
                  <p className="mt-0.5 truncate font-mono text-xxs text-text-tertiary">
                    {activeSearchResult.metadata.filename}
                  </p>
                )}
              {(activeSearchResult.path ?? (typeof activeSearchResult.metadata.path === 'string' ? activeSearchResult.metadata.path : '')) && (
                <p className="mt-0.5 break-all font-mono text-xxs text-text-muted">
                  {activeSearchResult.path ?? String(activeSearchResult.metadata.path)}
                </p>
              )}
            </div>
            {activeSearchResult.content ? (
              <div className="command-preview-excerpt">{activeSearchResult.content}</div>
            ) : (
              <p className="text-xs text-text-muted">No text excerpt available for this match.</p>
            )}
          </div>

          <div className="flex items-center justify-between gap-2 border-t border-border-subtle pt-3">
            <button
              type="button"
              onClick={handleAsyncEvent(() => onOpenSearchResult(activeSearchResult))}
              className="pressable inline-flex h-7 items-center gap-1.5 rounded-md border border-border-default bg-surface px-2.5 text-xs font-medium text-text-primary shadow-control transition-colors duration-fast hover:border-border-strong hover:bg-surface-raised"
            >
              Open
            </button>
            <button
              type="button"
              onClick={() =>
                onAskInChat('', activeSearchResult.documentId || activeSearchResult.id)
              }
              className="pressable inline-flex h-7 items-center gap-1.5 rounded-md bg-action px-2.5 text-xs font-medium text-action-fg shadow-action transition-colors duration-fast hover:bg-action-hover"
            >
              <span>Ask about this</span>
              <ArrowUpRight className="h-3.5 w-3.5" aria-hidden="true" />
            </button>
          </div>
        </>
      ) : null}
    </aside>
  )
}
