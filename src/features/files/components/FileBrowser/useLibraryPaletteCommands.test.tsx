import { renderHook } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';

import type { PaletteCommand } from '@/shared/commands/paletteCommandsStore';
import type { DocumentMetadata } from '@/types/domain/fileBrowser';

import { useLibraryPaletteCommands } from './useLibraryPaletteCommands';

const h = vi.hoisted(() => ({ commands: [] as PaletteCommand[] }));
vi.mock('@/shared/commands/useRegisterPaletteCommands', () => ({
  useRegisterPaletteCommands: (commands: PaletteCommand[]) => { h.commands = commands; },
}));

const local = { id: 'd1', fileName: 'herbal.pdf', filePath: '/lib/herbal.pdf', category: 'document', fileType: 'pdf', web: false, typeBucket: 'PDF' } as DocumentMetadata;
const web = { id: 'w1', fileName: 'Bread', filePath: 'https://example.org/bread', category: 'web', fileType: 'html', web: true, typeBucket: 'Web' } as DocumentMetadata;

const setup = (overrides: Partial<Parameters<typeof useLibraryPaletteCommands>[0]> = {}) => {
  const props = {
    focusedDoc: local as DocumentMetadata | null,
    askAbout: vi.fn(),
    reindexDocument: vi.fn().mockResolvedValue(undefined),
    requestDelete: vi.fn(),
    isNeighborhoodOpen: false,
    toggleNeighborhood: vi.fn(),
    hasRunThemes: false,
    themesEnabled: true,
    isFindingThemes: false,
    handleFindThemes: vi.fn(),
    ...overrides,
  };
  renderHook(() => useLibraryPaletteCommands(props));
  const command = (id: string) => h.commands.find((entry) => entry.id === id)!;
  return { props, command };
};

describe('useLibraryPaletteCommands', () => {
  beforeEach(() => { h.commands = []; });

  it('acts on the focused document', () => {
    const { props, command } = setup();
    command('library.askAboutDocument').run();
    command('library.reindexFile').run();
    command('library.deleteDocument').run();
    command('library.toggleRelated').run();
    command('library.findThemes').run();
    expect(props.askAbout).toHaveBeenCalledWith(local);
    expect(props.reindexDocument).toHaveBeenCalledWith(local);
    expect(props.requestDelete).toHaveBeenCalledWith(local);
    expect(props.toggleNeighborhood).toHaveBeenCalled();
    expect(props.handleFindThemes).toHaveBeenCalled();
    expect(h.commands.every((entry) => entry.enabled)).toBe(true);
    expect(command('library.toggleRelated').label).toBe('Show related documents');
    expect(command('library.findThemes').label).toBe('Find themes in vault');
  });

  it('cannot reindex a web page, but can delete it', () => {
    const { command } = setup({ focusedDoc: web });
    expect(command('library.reindexFile').enabled).toBe(false);
    expect(command('library.deleteDocument').enabled).toBe(true);
  });

  it('disables document commands with nothing focused, and they do nothing', () => {
    const { props, command } = setup({ focusedDoc: null, isNeighborhoodOpen: true, hasRunThemes: true, isFindingThemes: true });
    for (const id of ['library.askAboutDocument', 'library.reindexFile', 'library.deleteDocument', 'library.toggleRelated', 'library.findThemes']) {
      expect(command(id).enabled).toBe(false);
    }
    command('library.askAboutDocument').run();
    command('library.reindexFile').run();
    command('library.deleteDocument').run();
    expect(props.askAbout).not.toHaveBeenCalled();
    expect(props.reindexDocument).not.toHaveBeenCalled();
    expect(props.requestDelete).not.toHaveBeenCalled();
    expect(command('library.toggleRelated').label).toBe('Hide related documents');
    expect(command('library.findThemes').label).toBe('Refresh themes');
  });
});
