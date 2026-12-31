import { useState, useEffect, useCallback } from 'react'

import { OPEN_PALETTE_EVENT } from '@/shared/commands/openPaletteEvent'
import {
  useRecentSearchesStore,
  type RecentPaletteItem,
} from '@/shared/search/recentSearchesStore'

export type RecentItem = RecentPaletteItem

export interface CommandPaletteState {
  isOpen: boolean
  recentSearches: RecentItem[]
  recentDocuments: RecentItem[]
}

/**
 * useCommandPalette
 *
 * Purpose: Manages command palette open/close state, keyboard shortcuts, and recent items.
 * Recent searches and documents live in `useRecentSearchesStore` so sibling features
 * (such as Search) read the same shared store without cross-feature localStorage keys.
 */
export function useCommandPalette() {
  const [isOpen, setIsOpen] = useState(false)
  const recentSearches = useRecentSearchesStore((state) => state.recentSearches)
  const recentDocuments = useRecentSearchesStore((state) => state.recentDocuments)
  const addRecentSearch = useRecentSearchesStore((state) => state.addRecentSearch)
  const addRecentDocument = useRecentSearchesStore((state) => state.addRecentDocument)
  const clearRecentSearches = useRecentSearchesStore((state) => state.clearRecentSearches)
  const hydrateFromStorage = useRecentSearchesStore((state) => state.hydrateFromStorage)

  useEffect(() => {
    hydrateFromStorage()
  }, [hydrateFromStorage])

  // Keyboard shortcut handler
  useEffect(() => {
    const handleKeyDown = (event: KeyboardEvent) => {
      // Cmd+K (Mac) or Ctrl+K (Windows/Linux)
      if ((event.metaKey || event.ctrlKey) && !event.shiftKey && !event.altKey && event.key.toLowerCase() === 'k') {
        event.preventDefault()
        setIsOpen((prev) => !prev)
      }

      // Escape to close
      if (event.key === 'Escape' && isOpen) {
        event.preventDefault()
        setIsOpen(false)
      }
    }

    const handleOpenRequest = () => setIsOpen(true)

    window.addEventListener('keydown', handleKeyDown)
    window.addEventListener(OPEN_PALETTE_EVENT, handleOpenRequest)
    return () => {
      window.removeEventListener('keydown', handleKeyDown)
      window.removeEventListener(OPEN_PALETTE_EVENT, handleOpenRequest)
    }
  }, [isOpen])

  const open = useCallback(() => {
    setIsOpen(true)
  }, [])

  const close = useCallback(() => {
    setIsOpen(false)
  }, [])

  const toggle = useCallback(() => {
    setIsOpen((prev) => !prev)
  }, [])

  const clearRecentDocuments = useCallback(() => {
    useRecentSearchesStore.setState({ recentDocuments: [] })
  }, [])

  return {
    isOpen,
    recentSearches,
    recentDocuments,
    open,
    close,
    toggle,
    addRecentSearch,
    addRecentDocument,
    clearRecentSearches,
    clearRecentDocuments,
  }
}
