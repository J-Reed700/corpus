import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { act, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { MemoryRouter, useLocation } from 'react-router';
import { beforeEach, expect, it, vi } from 'vitest';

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

beforeEach(() => {
  useToastStore.setState({ toasts: [] });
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

it('shows a live preview pane for search matches and lets the user ask about the document in Chat', async () => {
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

it('shows hybrid matches relative to the best one, as the Search page does', async () => {
  await searchForCanopy();
  expect(screen.getByLabelText('Result preview')).toHaveTextContent('100% relevance');
  expect(screen.getByText('0.50')).toBeInTheDocument();
});
