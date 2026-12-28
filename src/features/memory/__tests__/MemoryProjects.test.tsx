import { fireEvent, screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { beforeEach, describe, expect, it, vi } from 'vitest';

import { conversationUiStore } from '@/features/chat/stores/conversationUiStore';

import { catalogOf, memory, ok, renderWorkspace } from './support';

const toast = vi.hoisted(() => ({ success: vi.fn(), error: vi.fn(), warning: vi.fn(), info: vi.fn() }));
vi.mock('@/stores/toastStore', () => ({ toast }));
// jsdom has no layout, so the list would see a viewport of no height.
vi.mock('@tanstack/react-virtual', () => ({
  useVirtualizer: ({ count, getItemKey }: { count: number; getItemKey: (index: number) => React.Key }) => ({
    getTotalSize: () => count * 90,
    getVirtualItems: () =>
      Array.from({ length: count }, (_value, index) => ({ index, key: getItemKey(index), start: index * 90 })),
    measureElement: () => {},
  }),
}));

beforeEach(() => {
  Object.values(toast).forEach((fn) => fn.mockClear());
  conversationUiStore.setState({ requestedThread: null });
  Element.prototype.scrollIntoView = vi.fn();
  Element.prototype.hasPointerCapture = () => false;
  Element.prototype.releasePointerCapture = vi.fn();
});

const learned = memory({
  id: 'm1', label: 'Prefers small PRs', conversationId: 'thread-1', conversationTitle: 'lattice · Dec 20',
  scope: 'folder', folderRoot: '/work/lattice', folderName: 'lattice',
});
const counts = ok({
  active: 1, personal: 0, needsVerification: 1, expiringSoon: 0, archived: 0,
  bySpace: [{ spaceId: 'sp', spaceName: 'Health', sensitivity: 'personal', activeCount: 0 }],
  byFolder: [
    { root: '/work/lattice', name: 'lattice', activeCount: 1 },
    { root: '/old/lattice', name: 'lattice', activeCount: 2 },
    { root: '/work/other', name: 'other', activeCount: 0 },
  ],
  byCourse: [{ programId: 'rust', title: 'Rust', activeCount: 0 }],
});
const source = {
  conversationId: 'thread-1', title: 'lattice · Dec 20', folderRoot: '/work/lattice', folderName: 'lattice',
  reviewId: null, programId: null, programTitle: null,
};

const page = (overrides: Parameters<typeof renderWorkspace>[0] = {}) => renderWorkspace({
  memoryGetSummaryCounts: counts,
  memoryListCatalog: catalogOf([learned]),
  memoryGetDetail: ok({ item: learned, source, revisions: [] }),
  ...overrides,
} as never);

const choose = async (name: string, option: RegExp | string) => {
  const user = userEvent.setup();
  await user.click(await screen.findByRole('combobox', { name }));
  await user.click(await screen.findByRole('option', { name: option }));
};

describe('memories of a project', () => {
  it('names the project and the chat a memory came from', async () => {
    page();
    fireEvent.click(await screen.findByText('Prefers small PRs'));
    expect(screen.getByTestId('memory-catalog-row')).toHaveTextContent('Project: lattice');
    const details = await screen.findByRole('complementary', { name: 'Memory details' });
    expect(await within(details).findByText('Explorer · lattice · /work/lattice')).toBeInTheDocument();
    expect(within(details).getByText('lattice · Dec 20')).toBeInTheDocument();
    expect(within(details).getByRole('combobox', { name: 'Change memory scope' })).toHaveTextContent('/work/lattice');
  });

  it('opens the chat in its Explorer folder, not in Chat', async () => {
    const { router } = page({
      getConversation: ok({ conversation: { id: 'thread-1', explorerRoot: '/work/lattice' } }),
    } as never);
    fireEvent.click(await screen.findByText('Prefers small PRs'));
    fireEvent.click(await screen.findByRole('button', { name: 'Open chat' }));
    await waitFor(() => expect(router.state.location.pathname).toBe('/explorer'));
    expect(router.state.location.search).toBe('?root=%2Fwork%2Flattice');
    expect(conversationUiStore.getState().requestedThread).toEqual({ id: 'thread-1', scope: '/work/lattice' });
  });

  it('still opens the chat a correction was learned in, and offers none for a typed memory', async () => {
    const corrected = { ...learned, isSystemLedger: true, conversationId: 'manual_memory:space_general' };
    const memoryGetDetail = ok({ item: corrected, source, revisions: [] });
    const { queryClient } = page({ memoryGetDetail });
    fireEvent.click(await screen.findByText('Prefers small PRs'));
    expect(await screen.findByRole('button', { name: 'Open chat' })).toBeInTheDocument();

    memoryGetDetail.mockResolvedValue({ ok: true, data: { item: corrected, source: null, revisions: [] } });
    await queryClient.invalidateQueries({ queryKey: ['memory'] });
    await waitFor(() => expect(screen.queryByRole('button', { name: 'Open chat' })).not.toBeInTheDocument());
  });

  it.each([
    [/Project: other/, { scope: 'folder', folderRoot: '/work/other', spaceId: null, programId: null }],
    ['Course: Rust', { scope: 'course', programId: 'rust', folderRoot: null, spaceId: null }],
    ['Space: Health', { scope: 'space', spaceId: 'sp', folderRoot: null, programId: null }],
  ])('moves a memory to %s', async (option, scope) => {
    const { api } = page({ memoryApplyCommand: ok({ itemId: 'm1', restoredUnused: false }) });
    fireEvent.click(await screen.findByText('Prefers small PRs'));
    await choose('Change memory scope', option);
    await waitFor(() => expect(api.memoryApplyCommand).toHaveBeenCalledWith(
      expect.objectContaining({ action: 'scope', memoryId: 'm1', ...scope }),
    ));
  });

  it('moves every ticked memory at once', async () => {
    const { api } = page({
      memoryBulkCommand: ok({ updatedCount: 1, restoredUnusedCount: 0, skippedIds: [], failure: null }),
    });
    fireEvent.click(await screen.findByRole('checkbox', { name: 'Select memory Prefers small PRs' }));
    await choose('Move selected memories to', /Project: other/);
    await waitFor(() => expect(api.memoryBulkCommand).toHaveBeenCalledWith({
      action: 'scope', memoryIds: ['m1'], scope: 'folder', folderRoot: '/work/other', spaceId: null, programId: null,
    }));
    expect(toast.success).toHaveBeenCalledWith('Moved 1 memory', undefined);
  });

  it('lists the projects that have memories, tells same-named ones apart, and remembers into the one shown', async () => {
    const { api } = page({ memoryCreate: ok({ itemId: 'm2', restoredUnused: false }) });
    const views = await screen.findByRole('complementary', { name: 'Memory views' });
    const project = await within(views).findByRole('button', { name: /lattice \(work\)/ });
    expect(within(views).getByRole('button', { name: /lattice \(old\)/ })).toBeInTheDocument();
    expect(within(views).queryByRole('button', { name: /other/ })).not.toBeInTheDocument();

    fireEvent.click(project);
    await waitFor(() => expect(api.memoryListCatalog).toHaveBeenLastCalledWith(
      expect.objectContaining({ folderRoot: '/work/lattice', spaceId: null, scope: 'all' }),
    ));
    fireEvent.click(screen.getByRole('button', { name: 'Remember' }));
    fireEvent.change(await screen.findByLabelText('Statement'), { target: { value: 'Uses pnpm' } });
    fireEvent.click(within(screen.getByRole('dialog')).getByRole('button', { name: 'Remember' }));
    await waitFor(() => expect(api.memoryCreate).toHaveBeenCalledWith(
      expect.objectContaining({ text: 'Uses pnpm', scope: 'folder', folderRoot: '/work/lattice' }),
    ));
  });
});
