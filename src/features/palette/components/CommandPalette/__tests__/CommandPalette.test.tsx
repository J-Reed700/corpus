import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { MemoryRouter, useLocation } from 'react-router';
import { afterEach, beforeAll, beforeEach, expect, it, vi } from 'vitest';

import { FRECENCY_STORAGE_KEY } from '@/features/palette/model/frecency';
import { VaultAPI } from '@/lib/api/api';
import { OPEN_PALETTE_EVENT } from '@/shared/commands/openPaletteEvent';
import { useToastStore } from '@/stores/toastStore';

import { CommandPalette } from '../CommandPalette';

const api = VaultAPI as unknown as Record<string, ReturnType<typeof vi.fn>>;

// cmdk measures its list and scrolls the active item; jsdom has neither.
globalThis.ResizeObserver ??= class {
  observe() {}
  unobserve() {}
  disconnect() {}
} as unknown as typeof ResizeObserver;
Element.prototype.scrollIntoView ??= () => {};

function LocationProbe() {
  const location = useLocation();
  const draft =
    location.state && typeof location.state === 'object' && 'draft' in location.state
      ? String((location.state as { draft: unknown }).draft)
      : '';
  return (
    <output aria-label="route" data-draft={draft}>
      {location.pathname + location.search}
    </output>
  );
}

beforeAll(async () => {
  // Pre-warm the lazy dialog chunk transform so test #1 doesn't race Vite's
  // cold module compilation against findByRole's 3s UI timeout.
  await import('../CommandPaletteDialog');
}, 15_000);

beforeEach(() => {
  useToastStore.setState({ toasts: [] });
  localStorage.removeItem(FRECENCY_STORAGE_KEY);
  localStorage.removeItem('lattice-command-palette');
});

afterEach(() => {
  vi.restoreAllMocks();
});

async function openPalette() {
  render(
    <QueryClientProvider client={new QueryClient({ defaultOptions: { mutations: { retry: false } } })}>
      <MemoryRouter>
        <CommandPalette />
        <LocationProbe />
      </MemoryRouter>
    </QueryClientProvider>
  );
  act(() => { window.dispatchEvent(new Event(OPEN_PALETTE_EVENT)); });
  return screen.findByRole('dialog', {}, { timeout: 3000 });
}

it('is a modal dialog', async () => {
  const dialog = await openPalette();
  expect(dialog).toHaveAttribute('aria-modal', 'true');
  expect(dialog).toHaveAccessibleName('Command palette');
});

it('tells the user when an action fails after the palette closed', async () => {
  api.clearCache = vi.fn().mockResolvedValue({ ok: false, error: 'cache is locked' });
  await openPalette();
  fireEvent.click(screen.getByText('Clear search cache'));
  await waitFor(() =>
    expect(useToastStore.getState().toasts).toEqual([
      expect.objectContaining({ type: 'error', title: "Couldn't clear the cache", message: 'cache is locked' }),
    ])
  );
});

it('keeps fuzzy-filtered commands visible on 2+ character queries like "se", "th", and "jo"', async () => {
  api.searchDocuments = vi.fn().mockResolvedValue({ ok: true, data: [] });
  await openPalette();
  const input = screen.getByPlaceholderText('Search, or type a command');

  fireEvent.change(input, { target: { value: 'se' } });
  expect(screen.getByRole('option', { name: /Settings/ })).toBeInTheDocument();

  fireEvent.change(input, { target: { value: 'th' } });
  expect(screen.getByRole('option', { name: /Settings/ })).toBeInTheDocument();

  fireEvent.change(input, { target: { value: 'jo' } });
  expect(screen.getByRole('option', { name: /Journal/ })).toBeInTheDocument();
});

it('supports > prefix for commands-only mode without firing library search', async () => {
  api.searchDocuments = vi.fn().mockResolvedValue({ ok: true, data: [] });
  await openPalette();
  const input = screen.getByPlaceholderText('Search, or type a command');

  fireEvent.change(input, { target: { value: '> set' } });
  expect(screen.getByRole('option', { name: /Settings/ })).toBeInTheDocument();
  await new Promise((resolve) => setTimeout(resolve, 400));
  expect(api.searchDocuments).not.toHaveBeenCalled();
});

it('supports / prefix for routes and spaces navigation', async () => {
  api.searchDocuments = vi.fn().mockResolvedValue({ ok: true, data: [] });
  api.listConversationSpaces = vi.fn().mockResolvedValue({
    ok: true,
    data: [{ id: 'space-bio', name: 'Botany Research', description: 'Plant notes', isArchived: false }],
  });
  await openPalette();
  const input = screen.getByPlaceholderText('Search, or type a command');

  fireEvent.change(input, { target: { value: '/ bot' } });
  const spaceOption = await screen.findByRole('option', { name: /Botany Research/ });
  fireEvent.click(spaceOption);
  expect(screen.getByRole('status', { name: 'route' })).toHaveTextContent('/chat');
  expect(api.searchDocuments).not.toHaveBeenCalled();
});

it('matches spaces and recents on their names, never on the ids behind them', async () => {
  localStorage.setItem('lattice-command-palette', JSON.stringify({
    recentSearches: [{ id: 's1', label: 'mitochondria', timestamp: 1 }],
    recentDocuments: [{ id: 'doc-9', label: 'Cell cycle', timestamp: 1 }],
  }));
  api.searchDocuments = vi.fn().mockResolvedValue({ ok: true, data: [] });
  await openPalette();
  const input = screen.getByPlaceholderText('Search, or type a command');

  fireEvent.change(input, { target: { value: 'doc' } });
  expect(screen.queryByRole('option', { name: /Cell cycle/ })).not.toBeInTheDocument();

  fireEvent.change(input, { target: { value: 'cell' } });
  expect(screen.getByRole('option', { name: /Cell cycle/ })).toBeInTheDocument();
  expect(screen.queryByRole('option', { name: /mitochondria/ })).not.toBeInTheDocument();
});

it('leaves Tab to the focused button instead of opening the document actions', async () => {
  await searchForCanopy();
  fireEvent.keyDown(screen.getByRole('button', { name: 'Ask about this' }), { key: 'Tab' });
  expect(screen.queryByRole('option', { name: /Copy Path/ })).not.toBeInTheDocument();
});

it('searches the library once typing settles and lists the matches', async () => {
  api.searchDocuments = vi.fn().mockResolvedValue({
    ok: true,
    data: [{ id: 'doc-1', title: 'Canopy survey', path: '/vault/canopy.pages', score: 0.91, content: '', metadata: { filename: 'canopy.pages' } }],
  });
  await openPalette();
  fireEvent.change(screen.getByPlaceholderText('Search, or type a command'), { target: { value: 'canopy' } });
  expect(await screen.findByText('canopy.pages')).toBeInTheDocument();
  expect(api.searchDocuments).toHaveBeenCalledTimes(1);
  expect(api.searchDocuments).toHaveBeenCalledWith({ query: 'canopy', limit: 10, searchMode: 'hybrid' });
});

it('says why a search failed', async () => {
  api.searchDocuments = vi.fn().mockResolvedValue({ ok: false, error: 'index is rebuilding' });
  await openPalette();
  fireEvent.change(screen.getByPlaceholderText('Search, or type a command'), { target: { value: 'canopy' } });
  expect(await screen.findByText(/Couldn't search\./)).toHaveTextContent('index is rebuilding');
});

it('shows a live preview pane without redundant "Preview · " prefix when title equals filename', async () => {
  api.searchDocuments = vi.fn().mockResolvedValue({
    ok: true,
    data: [
      {
        id: 'doc-1',
        documentId: 'doc-1',
        title: 'Canopy survey',
        path: '/vault/canopy.pages',
        score: 0.91,
        content: 'Old-growth cedars hold moisture across dry summers.',
        metadata: { filename: 'canopy.pages' },
      },
    ],
  });
  await openPalette();
  fireEvent.change(screen.getByPlaceholderText('Search, or type a command'), { target: { value: 'canopy' } });
  const preview = await screen.findByLabelText('Result preview');
  expect(preview).toHaveTextContent('Old-growth cedars hold moisture across dry summers.');
  expect(preview).toHaveTextContent('91% relevance');
  expect(preview).toHaveTextContent('canopy.pages');
  expect(preview).not.toHaveTextContent('Preview ·');

  fireEvent.click(screen.getByRole('button', { name: 'Ask about this' }));
  expect(screen.getByRole('status', { name: 'route' })).toHaveTextContent('/chat?new=1&documentId=doc-1');
});

it('supports ? prefix mode to jump straight into a new chat with a pre-filled question', async () => {
  api.searchDocuments = vi.fn().mockResolvedValue({ ok: true, data: [] });
  await openPalette();
  fireEvent.change(screen.getByPlaceholderText('Search, or type a command'), {
    target: { value: '? how does hybrid fusion work' },
  });
  expect(await screen.findByLabelText('Result preview')).toHaveTextContent('how does hybrid fusion work');
  fireEvent.click(screen.getByRole('button', { name: 'Ask in Chat' }));
  const route = screen.getByRole('status', { name: 'route' });
  expect(route).toHaveTextContent('/chat?new=1');
  expect(route).toHaveAttribute('data-draft', 'how does hybrid fusion work');
});

const CANOPY = {
  id: 'doc-1',
  documentId: 'doc-1',
  title: 'Canopy survey',
  path: '/vault/canopy.pages',
  score: 0.03,
  content: 'Old-growth cedars hold moisture across dry summers.',
  metadata: { filename: 'canopy.pages' },
};

async function searchForCanopy() {
  api.searchDocuments = vi.fn().mockResolvedValue({
    ok: true,
    data: [CANOPY, { ...CANOPY, id: 'doc-2', documentId: 'doc-2', title: 'Fern notes', path: '/vault/fern.pages', score: 0.015, metadata: { filename: 'fern.pages' } }],
  });
  api.openFile = vi.fn().mockResolvedValue({ ok: true, data: null });
  await openPalette();
  const input = screen.getByPlaceholderText('Search, or type a command');
  fireEvent.change(input, { target: { value: 'canopy' } });
  // Enter acts on the highlighted row, so wait until there is one.
  await screen.findByRole('option', { selected: true, name: /canopy.pages/ });
  return input;
}

const route = () => screen.getByRole('status', { name: 'route' }).textContent;

it('asks about the highlighted document on ⌘↵ without opening its file too', async () => {
  const input = await searchForCanopy();
  fireEvent.keyDown(input, { key: 'Enter', metaKey: true });
  expect(route()).toBe('/chat?new=1&documentId=doc-1');
  expect(api.openFile).not.toHaveBeenCalled();
});

it('leaves Enter on a focused button to that button', async () => {
  const input = await searchForCanopy();
  for (const name of ['Ask about this', 'Open', '? Ask']) {
    // Nothing prevented the key, so the browser goes on to press the button.
    expect(fireEvent.keyDown(screen.getByRole('button', { name }), { key: 'Enter' })).toBe(true);
  }
  expect(api.openFile).not.toHaveBeenCalled();

  fireEvent.keyDown(input, { key: 'Enter' });
  await waitFor(() => expect(api.openFile).toHaveBeenCalledWith('/vault/canopy.pages'));
});

it('shows visual relevance indicators in rows instead of raw decimals while keeping % in tooltip and preview', async () => {
  await searchForCanopy();
  expect(screen.getByLabelText('Result preview')).toHaveTextContent('100% relevance');
  expect(screen.getByLabelText('100% relevance')).toHaveAttribute('title', '100% relevance');
  expect(screen.getByLabelText('50% relevance')).toHaveAttribute('title', '50% relevance');
  expect(screen.queryByText('0.50')).not.toBeInTheDocument();
});

it('opens stacked document action sub-page on Tab/ArrowRight and pops back on Backspace or Escape', async () => {
  const writeText = vi.fn().mockResolvedValue(undefined);
  Object.defineProperty(navigator, 'clipboard', {
    configurable: true,
    value: { writeText },
  });

  const input = await searchForCanopy();
  fireEvent.keyDown(input, { key: 'Tab' });

  expect(await screen.findByRole('option', { name: /Copy Path/ })).toBeInTheDocument();
  expect(screen.getByRole('option', { name: /^Open/ })).toBeInTheDocument();
  expect(screen.getByRole('option', { name: /Ask in Chat/ })).toBeInTheDocument();

  // First Escape pops the sub-page without closing the dialog.
  fireEvent.keyDown(document, { key: 'Escape' });
  expect(screen.getByRole('dialog')).toBeInTheDocument();
  expect(screen.queryByRole('option', { name: /Copy Path/ })).not.toBeInTheDocument();
  expect(screen.getByRole('option', { name: /canopy.pages/ })).toBeInTheDocument();

  // ArrowRight at the end of input opens the sub-page again, and Backspace on empty input pops it.
  const restoredInput = screen.getByPlaceholderText<HTMLInputElement>('Search, or type a command');
  restoredInput.setSelectionRange(restoredInput.value.length, restoredInput.value.length);
  fireEvent.keyDown(restoredInput, { key: 'ArrowRight' });
  expect(await screen.findByRole('option', { name: /Copy Path/ })).toBeInTheDocument();
  fireEvent.keyDown(screen.getByPlaceholderText('Action for canopy.pages…'), { key: 'Backspace' });
  expect(screen.queryByRole('option', { name: /Copy Path/ })).not.toBeInTheDocument();

  // Re-open sub-page and trigger Copy Path.
  fireEvent.keyDown(screen.getByPlaceholderText('Search, or type a command'), { key: 'Tab' });
  fireEvent.click(await screen.findByRole('option', { name: /Copy Path/ }));
  await waitFor(() => expect(writeText).toHaveBeenCalledWith('/vault/canopy.pages'));
  await waitFor(() =>
    expect(useToastStore.getState().toasts).toContainEqual(
      expect.objectContaining({ type: 'success', title: 'Path copied' }),
    ),
  );
});

it('never leaves clearing the recent searches one Enter away while typing', async () => {
  localStorage.setItem('lattice-command-palette', JSON.stringify({
    recentSearches: [{ id: 's1', label: 'mitochondria', timestamp: 1 }],
    recentDocuments: [],
  }));
  api.searchDocuments = vi.fn().mockResolvedValue({ ok: true, data: [] });
  await openPalette();
  expect(screen.getByRole('option', { name: 'Clear recent searches' })).toBeInTheDocument();

  fireEvent.change(screen.getByPlaceholderText('Search, or type a command'), { target: { value: 're' } });
  expect(screen.queryByRole('option', { name: 'Clear recent searches' })).not.toBeInTheDocument();
  expect(await screen.findByRole('option', { selected: true })).toBeInTheDocument();
});

it('lists a command the query names above the documents, and previews only a highlighted document', async () => {
  api.searchDocuments = vi.fn().mockResolvedValue({ ok: true, data: [CANOPY] });
  await openPalette();
  const input = screen.getByPlaceholderText('Search, or type a command');
  fireEvent.change(input, { target: { value: 'journal' } });
  const document1 = await screen.findByRole('option', { name: /canopy.pages/ });

  const options = screen.getAllByRole('option');
  expect(options[0]).toHaveTextContent(/journal/i);
  expect(options[0]).toHaveAttribute('aria-selected', 'true');
  expect(options.at(-1)).toBe(document1);
  expect(screen.getByLabelText('Result preview')).toHaveTextContent('Highlight a document to preview it.');

  fireEvent.keyDown(input, { key: 'End' });
  await waitFor(() => expect(document1).toHaveAttribute('aria-selected', 'true'));
  expect(screen.getByLabelText('Result preview')).toHaveTextContent('Old-growth cedars');
});

it('highlights the document whose actions were left, until the reader moves on', async () => {
  const input = await searchForCanopy();
  fireEvent.keyDown(input, { key: 'ArrowDown' });
  await screen.findByRole('option', { selected: true, name: /fern.pages/ });
  fireEvent.keyDown(input, { key: 'Tab' });
  await screen.findByRole('option', { name: /Copy Path/ });
  fireEvent.keyDown(document, { key: 'Escape' });
  await screen.findByRole('option', { selected: true, name: /fern.pages/ });
  // Long enough for cmdk's own pick of the first row to have come and gone.
  await act(async () => { await new Promise((resolve) => setTimeout(resolve, 50)); });
  expect(screen.getByRole('option', { selected: true })).toHaveTextContent('fern.pages');

  fireEvent.keyDown(screen.getByPlaceholderText('Search, or type a command'), { key: 'ArrowUp' });
  await screen.findByRole('option', { selected: true, name: /canopy.pages/ });
});

it('tracks MRU/frecency in localStorage and promotes frequently used commands within their group', async () => {
  await openPalette();
  fireEvent.click(screen.getByRole('option', { name: /Settings/ }));
  await waitFor(() => expect(screen.queryByRole('dialog')).not.toBeInTheDocument());

  const stored = JSON.parse(localStorage.getItem(FRECENCY_STORAGE_KEY) ?? '{}');
  expect(stored['go.settings']).toMatchObject({ count: 1 });

  act(() => { window.dispatchEvent(new Event(OPEN_PALETTE_EVENT)); });
  const dialog = await screen.findByRole('dialog');
  const goToHeading = within(dialog)
    .getAllByText('Go to')
    .find((el) => el.hasAttribute('cmdk-group-heading'))!;
  const goToGroup = goToHeading.closest<HTMLElement>('[cmdk-group]')!;
  const options = within(goToGroup).getAllByRole('option');
  expect(options[0]).toHaveTextContent('Settings');
});
