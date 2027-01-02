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
 * Purpose: Manages command palette open/close state, keyboard toggle (`Mod+K`),
 * and recent items. Escape closing (and nested sub-page popping) is owned by
 * Radix Dialog's `onEscapeKeyDown` in `CommandPaletteDialog` to avoid duplicate
 * global Escape handlers.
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

  // Global Cmd+K / Ctrl+K toggle; Radix Dialog handles Escape cleanly.
  useEffect(() => {
    const handleKeyDown = (event: KeyboardEvent) => {
      if ((event.metaKey || event.ctrlKey) && !event.shiftKey && !event.altKey && event.key.toLowerCase() === 'k') {
        event.preventDefault()
        setIsOpen((prev) => !prev)
      }
    }

    const handleOpenRequest = () => setIsOpen(true)

    window.addEventListener('keydown', handleKeyDown)
    window.addEventListener(OPEN_PALETTE_EVENT, handleOpenRequest)
    return () => {
      window.removeEventListener('keydown', handleKeyDown)
      window.removeEventListener(OPEN_PALETTE_EVENT, handleOpenRequest)
    }
  }, [])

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
