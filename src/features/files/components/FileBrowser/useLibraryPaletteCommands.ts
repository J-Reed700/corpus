import { useMemo } from 'react';

import { Layers, MessageSquare, PanelRight, RefreshCw, Trash2 } from 'lucide-react';

import type { PaletteCommand } from '@/shared/commands/paletteCommandsStore';
import { useRegisterPaletteCommands } from '@/shared/commands/useRegisterPaletteCommands';
import { type DocumentMetadata } from '@/types/domain/fileBrowser';

/** Registers the Library's command-palette entries for the focused document. */
export function useLibraryPaletteCommands({
  focusedDoc,
  askAbout,
  reindexDocument,
  requestDelete,
  isNeighborhoodOpen,
  toggleNeighborhood,
  hasRunThemes,
  themesEnabled,
  isFindingThemes,
  handleFindThemes,
}: {
  focusedDoc: DocumentMetadata | null;
  askAbout: (doc: DocumentMetadata) => void;
  reindexDocument: (doc: DocumentMetadata) => Promise<void>;
  /** Asks first; the document goes only once the dialog is confirmed. */
  requestDelete: (doc: DocumentMetadata) => void;
  isNeighborhoodOpen: boolean;
  toggleNeighborhood: () => void;
  hasRunThemes: boolean;
  themesEnabled: boolean;
  isFindingThemes: boolean;
  handleFindThemes: () => void;
}) {
  const paletteCommands = useMemo<PaletteCommand[]>(
    () => [
      {
        id: 'library.askAboutDocument',
        label: 'Ask about this document',
        group: 'Library',
        icon: MessageSquare,
        enabled: focusedDoc !== null,
        run: () => {
          if (focusedDoc) askAbout(focusedDoc);
        },
      },
      {
        id: 'library.reindexFile',
        label: 'Reindex this file',
        group: 'Library',
        icon: RefreshCw,
        enabled: focusedDoc !== null && !focusedDoc.web,
        run: () => {
          if (focusedDoc) void reindexDocument(focusedDoc);
        },
      },
      {
        id: 'library.deleteDocument',
        label: 'Delete this document…',
        group: 'Library',
        icon: Trash2,
        enabled: focusedDoc !== null,
        run: () => {
          if (focusedDoc) requestDelete(focusedDoc);
        },
      },
      {
        id: 'library.toggleRelated',
        label: isNeighborhoodOpen ? 'Hide related documents' : 'Show related documents',
        group: 'Library',
        icon: PanelRight,
        enabled: focusedDoc !== null,
        run: toggleNeighborhood,
      },
      {
        id: 'library.findThemes',
        label: hasRunThemes ? 'Refresh themes' : 'Find themes in vault',
        group: 'Library',
        icon: Layers,
        enabled: themesEnabled && !isFindingThemes,
        run: handleFindThemes,
      },
    ],
    [
      askAbout,
      focusedDoc,
      handleFindThemes,
      hasRunThemes,
      isFindingThemes,
      isNeighborhoodOpen,
      reindexDocument,
      requestDelete,
      themesEnabled,
      toggleNeighborhood,
    ]
  );
  useRegisterPaletteCommands(paletteCommands);
}
