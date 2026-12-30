import { fireEvent, screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { beforeEach, describe, expect, it, vi } from 'vitest';

import { conversationUiStore } from '@/features/chat/stores/conversationUiStore';

import '@/tests/helpers/interactionDom';

import { catalogOf, memory, ok, renderWorkspace, targetsOf } from './support';
import { useMemoryViewStore } from '../stores/memoryViewStore';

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
  useMemoryViewStore.setState({ folded: [], recent: [] });
  Element.prototype.scrollIntoView = vi.fn();
});

const learned = memory({
  id: 'm1', label: 'Prefers small PRs', conversationId: 'thread-1', conversationTitle: 'sourcework · Dec 20',
  scope: 'folder', folderRoot: '/work/sourcework', folderName: 'sourcework',
});
const counted = {
  active: 1, personal: 0, needsVerification: 1, expiringSoon: 0, archived: 0,
  bySpace: [{ spaceId: 'sp', spaceName: 'Health', sensitivity: 'personal', activeCount: 0 }],
  byFolder: [
    { root: '/work/sourcework', name: 'sourcework', activeCount: 1 },
    { root: '/old/sourcework', name: 'sourcework', activeCount: 2 },
    { root: '/work/other', name: 'other', activeCount: 0 },
  ],
  byCourse: [{ programId: 'rust', title: 'Rust', activeCount: 0 }],
};
const source = {
  conversationId: 'thread-1', title: 'sourcework · Dec 20', folderRoot: '/work/sourcework', folderName: 'sourcework',
  reviewId: null, programId: null, programTitle: null,
};

const page = (overrides: Parameters<typeof renderWorkspace>[0] = {}) => renderWorkspace({
  memoryGetSummaryCounts: ok(counted),
  memoryListTargets: ok(targetsOf(counted)),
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
    expect(screen.getByTestId('memory-catalog-row')).toHaveTextContent('Project: sourcework');
    const details = await screen.findByRole('complementary', { name: 'Memory details' });
    expect(await within(details).findByText('Explorer · sourcework · /work/sourcework')).toBeInTheDocument();
    expect(within(details).getByText('sourcework · Dec 20')).toBeInTheDocument();
    expect(within(details).getByRole('combobox', { name: 'Change memory scope' })).toHaveTextContent('Project: sourcework');
    expect(within(details).getByText(/chats about \/work\/sourcework and the folders inside it/)).toBeInTheDocument();
  });

  it('opens the chat in its Explorer folder, not in Chat', async () => {
    const { router } = page({
      getConversation: ok({ conversation: { id: 'thread-1', explorerRoot: '/work/sourcework' } }),
    } as never);
    fireEvent.click(await screen.findByText('Prefers small PRs'));
    fireEvent.click(await screen.findByRole('button', { name: 'Open chat' }));
    await waitFor(() => expect(router.state.location.pathname).toBe('/explorer'));
    expect(router.state.location.search).toBe('?root=%2Fwork%2Fsourcework');
    expect(conversationUiStore.getState().requestedThread).toEqual({ id: 'thread-1', scope: '/work/sourcework' });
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
    [/^other ?Project/, { scope: 'folder', folderRoot: '/work/other', spaceId: null, programId: null }],
    [/^Rust ?Course/, { scope: 'course', programId: 'rust', folderRoot: null, spaceId: null }],
    [/^Health ?Space/, { scope: 'space', spaceId: 'sp', folderRoot: null, programId: null }],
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
    await choose('Move selected memories to', /^other ?Project/);
    await waitFor(() => expect(api.memoryBulkCommand).toHaveBeenCalledWith({
      action: 'scope', memoryIds: ['m1'], scope: 'folder', folderRoot: '/work/other', spaceId: null, programId: null,
    }));
    expect(toast.success).toHaveBeenCalledWith('Moved 1 memory', undefined);
  });

  it('lists the projects that have memories, tells same-named ones apart, and remembers into the one shown', async () => {
    const { api } = page({ memoryCreate: ok({ itemId: 'm2', restoredUnused: false }) });
    const views = await screen.findByRole('complementary', { name: 'Memory views' });
    const project = await within(views).findByRole('button', { name: /sourcework \(work\)/ });
    expect(within(views).getByRole('button', { name: /sourcework \(old\)/ })).toBeInTheDocument();
    expect(within(views).queryByRole('button', { name: /other/ })).not.toBeInTheDocument();

    fireEvent.click(project);
    await waitFor(() => expect(api.memoryListCatalog).toHaveBeenLastCalledWith(
      expect.objectContaining({ folderRoot: '/work/sourcework', spaceId: null, scope: 'all' }),
    ));
    fireEvent.click(screen.getByRole('button', { name: 'Remember' }));
    fireEvent.change(await screen.findByLabelText('Statement'), { target: { value: 'Uses pnpm' } });
    fireEvent.click(within(screen.getByRole('dialog')).getByRole('button', { name: 'Remember' }));
    await waitFor(() => expect(api.memoryCreate).toHaveBeenCalledWith(
      expect.objectContaining({ text: 'Uses pnpm', scope: 'folder', folderRoot: '/work/sourcework' }),
    ));
  });
});

describe('with hundreds of projects and courses', () => {
  const number = (index: number) => String(index).padStart(3, '0');
  const many = {
    active: 1, personal: 0, needsVerification: 0, expiringSoon: 0, archived: 0,
    bySpace: [{ spaceId: 'sp', spaceName: 'Health', sensitivity: 'personal', activeCount: 0 }],
    byFolder: [
      ...Array.from({ length: 400 }, (_, index) => ({
        root: `/work/client-${number(index)}`, name: `client-${number(index)}`, activeCount: index < 3 ? 1 : 0,
      })),
      { root: '/work/sourcework', name: 'sourcework', activeCount: 1 },
    ],
    byCourse: Array.from({ length: 30 }, (_, index) => ({ programId: `c${index}`, title: `Course ${number(index)}`, activeCount: 0 })),
  };
  // The chat was on a folder inside the project.
  const inside = { ...source, folderRoot: '/work/sourcework/docs', folderName: 'docs' };
  const open = async () => {
    const rendered = page({
      memoryGetSummaryCounts: ok(many),
      memoryListTargets: ok(targetsOf(many)),
      memoryGetDetail: ok({ item: learned, source: inside, revisions: [] }),
      memoryApplyCommand: ok({ itemId: 'm1', restoredUnused: false }),
    } as never);
    const user = userEvent.setup();
    await user.click(await screen.findByText('Prefers small PRs'));
    await user.click(await screen.findByRole('combobox', { name: 'Change memory scope' }));
    return { ...rendered, user, find: await screen.findByRole('combobox', { name: 'Search change memory scope' }) };
  };
  const names = () => screen.getAllByRole('option').map((option) => option.textContent ?? '');

  it('puts the project the memory was learned in first and draws the rest as they are scrolled to', async () => {
    await open();
    expect(names()[2]).toMatch(/^sourceworkProject · \/work\/sourcework/);
    expect(screen.getByText('Learned in', { selector: '[cmdk-group-heading]' })).toBeInTheDocument();
    expect(names()).toHaveLength(50);
    fireEvent.scroll(screen.getByRole('listbox'));
    expect(names()).toHaveLength(100);
    expect(new Set(names()).size).toBe(100);
  });

  it('finds a project past the drawn ones by words of its name or path, and the best match is chosen by Enter', async () => {
    const { user, find, api } = await open();
    await user.type(find, 'work 399');
    expect(names()).toEqual(['client-399Project · /work/client-399']);
    await user.clear(find);
    await user.type(find, 'client-250');
    await user.keyboard('{Enter}');
    await waitFor(() => expect(api.memoryApplyCommand).toHaveBeenCalledWith(
      expect.objectContaining({ action: 'scope', folderRoot: '/work/client-250' }),
    ));
    await user.click(screen.getByRole('combobox', { name: 'Change memory scope' }));
    expect(await screen.findByText('Recently used')).toBeInTheDocument();
    expect(names()[3]).toMatch(/^client-250/);
  });

  it('narrows to one kind, and Enter on that control chooses nothing', async () => {
    const { user, api } = await open();
    const courses = screen.getByRole('button', { name: 'Courses 30' });
    courses.focus();
    await user.keyboard('{Enter}');
    expect(names()).toHaveLength(30);
    expect(names()[0]).toBe('Course 000Course');
    expect(api.memoryApplyCommand).not.toHaveBeenCalled();
  });

  it('does nothing when what is chosen already is chosen again', async () => {
    const { user, api } = await open();
    await user.click(screen.getByRole('option', { name: /^sourcework/ }));
    expect(screen.queryByRole('listbox')).not.toBeInTheDocument();
    expect(api.memoryApplyCommand).not.toHaveBeenCalled();
  });

  it('keeps the sidebar short, finds any project there, and folds a section', async () => {
    const { api, user } = await open();
    await user.keyboard('{Escape}');
    const views = screen.getByRole('complementary', { name: 'Memory views' });
    expect(within(views).getAllByRole('button', { name: /client-/ })).toHaveLength(3);

    const find = within(views).getByRole('textbox', { name: 'Find a project, course or space' });
    await user.type(find, 'client-37');
    expect(within(views).getAllByRole('button', { name: /client-/ })).toHaveLength(10);
    await user.click(within(views).getByRole('button', { name: 'client-377' }));
    await waitFor(() => expect(api.memoryListCatalog).toHaveBeenLastCalledWith(
      expect.objectContaining({ folderRoot: '/work/client-377' }),
    ));
    await user.clear(find);
    expect(within(views).getByRole('button', { name: 'client-377' })).toHaveAttribute('aria-current', 'page');

    await user.click(within(views).getByRole('button', { name: /^Projects/ }));
    expect(within(views).queryByRole('button', { name: /client-/ })).not.toBeInTheDocument();
    expect(within(views).getByRole('button', { name: /^Health/ })).toBeInTheDocument();
  });

  it('can choose a project while the memories are still being counted', async () => {
    let finish: (value: unknown) => void = () => {};
    const { api } = page({
      memoryGetSummaryCounts: vi.fn(() => new Promise((resolve) => { finish = resolve; })),
      memoryListTargets: ok({ ...targetsOf(many), folders: targetsOf(many).folders.slice(1) }),
      memoryApplyCommand: ok({ itemId: 'm1', restoredUnused: false }),
    } as never);
    const user = userEvent.setup();
    await user.click(await screen.findByText('Prefers small PRs'));
    await choose('Change memory scope', /^client-001/);
    await waitFor(() => expect(api.memoryApplyCommand).toHaveBeenCalledWith(
      expect.objectContaining({ folderRoot: '/work/client-001' }),
    ));

    // One that only its memories still name joins the sidebar, in its place, with the counts.
    finish({ ok: true, data: many });
    const views = screen.getByRole('complementary', { name: 'Memory views' });
    expect((await within(views).findAllByRole('button', { name: /client-/ })).map((row) => row.textContent)).toEqual(
      ['client-0001', 'client-0011', 'client-0021'],
    );
  });
});

describe('a folder taken off the Explorer’s list that still holds memories', () => {
  // `/work` holds the listed project the memory was learned in.
  const off = { ...counted, byFolder: [{ root: '/work', name: 'work', activeCount: 1 }, ...counted.byFolder] };
  const withUnlisted = () => page({
    memoryGetSummaryCounts: ok(off),
    memoryListTargets: ok(targetsOf(counted)),
    memoryGetDetail: ok({ item: learned, source: { ...source, folderRoot: '/work/sourcework/docs' }, revisions: [] }),
    memoryCreate: ok({ itemId: 'm2', restoredUnused: false }),
  } as never);

  it('is shown in the sidebar, but neither offered nor taken for where a memory was learned', async () => {
    withUnlisted();
    const views = await screen.findByRole('complementary', { name: 'Memory views' });
    expect(await within(views).findByRole('button', { name: /^work/ })).toBeInTheDocument();
    const user = userEvent.setup();
    await user.click(await screen.findByText('Prefers small PRs'));
    await user.click(await screen.findByRole('combobox', { name: 'Change memory scope' }));
    const options = (await screen.findAllByRole('option')).map((option) => option.textContent);
    expect(options[2]).toBe('sourceworkProject · /work/sourcework');
    expect(options).not.toContain('workProject · /work');
  });

  it('is not what a new memory is given to', async () => {
    const { api } = withUnlisted();
    const views = await screen.findByRole('complementary', { name: 'Memory views' });
    fireEvent.click(await within(views).findByRole('button', { name: /^work/ }));
    fireEvent.click(screen.getByRole('button', { name: 'Remember' }));
    fireEvent.change(await screen.findByLabelText('Statement'), { target: { value: 'Uses pnpm' } });
    fireEvent.click(within(screen.getByRole('dialog')).getByRole('button', { name: 'Remember' }));
    await waitFor(() => expect(api.memoryCreate).toHaveBeenCalledWith(
      expect.objectContaining({ text: 'Uses pnpm', scope: 'personal', folderRoot: null }),
    ));
  });

  it('omits empty parentheses when a top-level folder shares a name with a nested project', async () => {
    const sameName = {
      ...counted,
      byFolder: [
        { root: '/app', name: 'app', activeCount: 1 },
        { root: '/work/app', name: 'app', activeCount: 1 },
      ],
    };
    page({
      memoryGetSummaryCounts: ok(sameName),
      memoryListTargets: ok(targetsOf(sameName)),
    } as never);
    const views = await screen.findByRole('complementary', { name: 'Memory views' });
    const rows = (await within(views).findAllByRole('button', { name: /^app/ })).map((row) => row.textContent);
    expect(rows).toEqual(['app1', 'app (work)1']);
  });
});
