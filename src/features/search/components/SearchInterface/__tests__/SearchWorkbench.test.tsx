import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { MemoryRouter, useLocation } from 'react-router';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import type { SearchResult } from '@/types';

import { SearchInterface } from '../SearchInterface';

const h = vi.hoisted(() => ({
  searchHybrid: vi.fn(),
  searchDocuments: vi.fn(),
  openFileById: vi.fn(),
  openFile: vi.fn(),
}));

vi.mock('@/lib/api/api', () => ({
  VaultAPI: {
    searchHybrid: h.searchHybrid,
    searchDocuments: h.searchDocuments,
    openFileById: h.openFileById,
    openFile: h.openFile,
  },
  default: {
    searchHybrid: h.searchHybrid,
    searchDocuments: h.searchDocuments,
    openFileById: h.openFileById,
    openFile: h.openFile,
  },
}));

vi.mock('@/features/reading/components/FilePreviewModal', () => ({
  FilePreviewModal: ({ isOpen, onClose, source }: {
    isOpen: boolean;
    onClose: () => void;
    source: { filePath: string } | null;
  }) => isOpen && source ? (
    <div>
      <div aria-label="Opened file">{source.filePath}</div>
      <button type="button" onClick={onClose}>Close reader</button>
    </div>
  ) : null,
}));

const FIXTURE_RESULTS: SearchResult[] = [
  {
    id: 'chunk-plants',
    documentId: 'doc-plants',
    title: 'Plant biology notes.md',
    path: '/Users/test/Notes/Plant biology notes.md',
    content: 'Photosynthesis converts sunlight into chemical energy in chloroplasts.',
    score: 0.88,
    position: null,
    vectorScore: 0.84,
    bm25Score: 9.2,
    vectorRank: 0,
    bm25Rank: 0,
    metadata: {},
    highlights: [],
  },
  {
    id: 'chunk-botany',
    documentId: 'doc-botany',
    title: 'History of botany.pdf',
    path: '/Users/test/Archive/History of botany.pdf',
    content: 'Jan Ingenhousz discovered sunlight drives oxygen release in green plants.',
    score: 0.65,
    position: null,
    vectorScore: 0.61,
    bm25Score: 4.5,
    vectorRank: 1,
    bm25Rank: 1,
    metadata: {},
    highlights: [],
  },
  {
    id: 'chunk-web',
    documentId: 'doc-web',
    title: 'Light reactions overview',
    path: 'https://botany.example.org/light-reactions',
    content: 'Chlorophyll pigments absorb red and blue wavelengths during light reactions.',
    score: 0.76,
    position: null,
    vectorScore: 0.72,
    bm25Score: null,
    vectorRank: 2,
    bm25Rank: null,
    metadata: {},
    highlights: [],
  },
];

function LocationEcho() {
  const location = useLocation();
  return <div data-testid="location-echo">{`${location.pathname}${location.search}`}</div>;
}

function mockWideScreen(matches: boolean) {
  Object.defineProperty(window, 'matchMedia', {
    writable: true,
    configurable: true,
    value: vi.fn().mockImplementation((query: string) => ({
      matches,
      media: query,
      onchange: null,
      addEventListener: vi.fn(),
      removeEventListener: vi.fn(),
      addListener: vi.fn(),
      removeListener: vi.fn(),
      dispatchEvent: vi.fn(),
    })),
  });
}

function renderWorkbench(initialEntry = '/search?q=photosynthesis') {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false }, mutations: { retry: false } },
  });
  return render(
    <QueryClientProvider client={client}>
      <MemoryRouter initialEntries={[initialEntry]}>
        <LocationEcho />
        <SearchInterface />
      </MemoryRouter>
    </QueryClientProvider>,
  );
}

describe('SearchInterface workbench facets and quick preview', () => {
  const originalMatchMedia = window.matchMedia;

  beforeEach(() => {
    vi.clearAllMocks();
    h.searchHybrid.mockResolvedValue({ ok: true, data: FIXTURE_RESULTS });
    h.searchDocuments.mockResolvedValue({ ok: true, data: [] });
    h.openFileById.mockResolvedValue({ ok: true, data: { action: 'open_external' } });
  });

  afterEach(() => {
    Object.defineProperty(window, 'matchMedia', {
      writable: true,
      configurable: true,
      value: originalMatchMedia,
    });
  });

  it('derives live Type and Source filter chips and genuinely filters results', async () => {
    mockWideScreen(false);
    renderWorkbench();

    await screen.findByText('Plant biology notes.md');
    expect(screen.getByText('3 results')).toBeInTheDocument();

    const facetBar = screen.getByRole('group', { name: 'Filter search results' });
    const pdfChip = within(facetBar).getByRole('button', { name: /PDF/ });
    fireEvent.click(pdfChip);

    expect(screen.getByText('1 of 3 results')).toBeInTheDocument();
    expect(screen.getByText('History of botany.pdf')).toBeInTheDocument();
    expect(screen.queryByText('Plant biology notes.md')).not.toBeInTheDocument();
    expect(screen.queryByText('Light reactions overview')).not.toBeInTheDocument();

    // Combining with a mismatched folder shows an actionable reset state.
    const notesChip = within(facetBar).getByRole('button', { name: /Notes/ });
    fireEvent.click(notesChip);
    expect(screen.getByText('No results match the selected filters.')).toBeInTheDocument();

    fireEvent.click(screen.getByRole('button', { name: 'Reset filters' }));
    expect(screen.getByText('3 results')).toBeInTheDocument();
    expect(screen.getByText('Plant biology notes.md')).toBeInTheDocument();
  });

  it('shows the right-hand Quick Preview pane on wide screens with Open full reader and Ask in Chat', async () => {
    mockWideScreen(true);
    renderWorkbench();

    const preview = await screen.findByRole('complementary', { name: 'Quick preview' });
    expect(within(preview).getByRole('heading', { name: 'Plant biology notes.md' })).toBeInTheDocument();
    expect(preview).toHaveTextContent(/Photosynthesis converts sunlight/);

    // Grazing another row with the pointer must not hijack the active preview.
    const secondRowTitle = screen.getByText('History of botany.pdf');
    fireEvent.mouseEnter(secondRowTitle.closest('.group') as HTMLElement);
    expect(within(preview).getByRole('heading', { name: 'Plant biology notes.md' })).toBeInTheDocument();

    // Explicitly inspecting another result updates the quick preview without opening modals.
    const inspectButtons = screen.getAllByRole('button', { name: 'Inspect in quick preview' });
    fireEvent.click(inspectButtons[2]);
    expect(within(preview).getByRole('heading', { name: 'History of botany.pdf' })).toBeInTheDocument();

    // Open full reader shows the PDF in the app's own reader, not in another app.
    fireEvent.click(within(preview).getByRole('button', { name: 'Open full reader' }));
    await waitFor(() => {
      expect(screen.getByLabelText('Opened file')).toHaveTextContent('/Users/test/Archive/History of botany.pdf');
    });
    expect(h.openFileById).not.toHaveBeenCalled();

    // Ask in Chat routes to /chat with the selected documentId.
    fireEvent.click(within(preview).getByRole('button', { name: 'Ask in Chat' }));
    expect(screen.getByTestId('location-echo')).toHaveTextContent('/chat?new=1&documentId=doc-botany');
  });

  it('preserves all matched highlights past 3 in the Quick Preview pane', async () => {
    mockWideScreen(true);
    h.searchHybrid.mockResolvedValue({
      ok: true,
      data: Array.from({ length: 5 }, (_, i) => ({
        ...FIXTURE_RESULTS[0],
        id: `chunk-plants-${i + 1}`,
        documentId: 'doc-plants',
        content: `Distinct chloroplast passage number ${i + 1}.`,
        score: 0.9 - i * 0.05,
      })),
    });

    renderWorkbench();

    const preview = await screen.findByRole('complementary', { name: 'Quick preview' });
    expect(within(preview).getByText('5 excerpts')).toBeInTheDocument();
    expect(preview).toHaveTextContent('Distinct chloroplast passage number 5.');
  });

  it('supports ArrowDown/ArrowUp/j/k navigation, Enter to open, ⌘Enter to Ask in Chat, and Escape to focus/clear', async () => {
    mockWideScreen(true);
    renderWorkbench();

    const preview = await screen.findByRole('complementary', { name: 'Quick preview' });
    const input = screen.getByRole('textbox', { name: 'Search your documents' });
    expect(within(preview).getByRole('heading', { name: 'Plant biology notes.md' })).toBeInTheDocument();

    // ArrowDown from search input advances selection to second result (Light reactions overview, score 0.76).
    fireEvent.keyDown(input, { key: 'ArrowDown' });
    expect(within(preview).getByRole('heading', { name: 'Light reactions overview' })).toBeInTheDocument();

    // ArrowDown again selects third result (History of botany.pdf, score 0.65).
    fireEvent.keyDown(input, { key: 'ArrowDown' });
    expect(within(preview).getByRole('heading', { name: 'History of botany.pdf' })).toBeInTheDocument();

    // ArrowUp moves back to second result.
    fireEvent.keyDown(input, { key: 'ArrowUp' });
    expect(within(preview).getByRole('heading', { name: 'Light reactions overview' })).toBeInTheDocument();

    // Moving focus out of input enables Vim j/k navigation.
    input.blur();
    fireEvent.keyDown(document.body, { key: 'j' });
    expect(within(preview).getByRole('heading', { name: 'History of botany.pdf' })).toBeInTheDocument();

    // Enter opens the active result.
    fireEvent.keyDown(document.body, { key: 'Enter' });
    await waitFor(() => {
      expect(screen.getByLabelText('Opened file')).toHaveTextContent('/Users/test/Archive/History of botany.pdf');
    });

    // While the reader is open its keys are its own; the list takes them back once it closes.
    fireEvent.keyDown(document.body, { key: 'k' });
    expect(within(preview).getByRole('heading', { name: 'History of botany.pdf' })).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'Close reader' }));

    // k moves up; Escape outside input returns focus to search input.
    fireEvent.keyDown(document.body, { key: 'k' });
    expect(within(preview).getByRole('heading', { name: 'Light reactions overview' })).toBeInTheDocument();

    fireEvent.keyDown(document.body, { key: 'Escape' });
    expect(input).toHaveFocus();

    // ⌘Enter from the search input asks about the active result in Chat.
    fireEvent.keyDown(input, { key: 'Enter', metaKey: true });
    expect(screen.getByTestId('location-echo')).toHaveTextContent('/chat?new=1&documentId=doc-web');

    // Escape inside the input clears a typed query.
    fireEvent.change(input, { target: { value: 'chloroplast' } });
    expect(input).toHaveValue('chloroplast');
    fireEvent.keyDown(input, { key: 'Escape' });
    expect(input).toHaveValue('');
  });

  it('moves focus with the highlight, and starts a new query at its top result', async () => {
    mockWideScreen(true);
    renderWorkbench();
    await screen.findByRole('complementary', { name: 'Quick preview' });
    const row = (title: string) =>
      screen.getAllByText(title).map((el) => el.closest('button')).find((button) => button !== null)!;

    // Enter and Space belong to the focused row, so it has to be the highlighted one.
    act(() => row('Plant biology notes.md').focus());
    fireEvent.keyDown(row('Plant biology notes.md'), { key: 'j' });
    expect(row('Light reactions overview')).toHaveFocus();

    const input = screen.getByRole('textbox', { name: 'Search your documents' });
    fireEvent.change(input, { target: { value: 'chloroplast' } });
    // The pane goes away while the new query has no results yet, so it is looked up afresh.
    await waitFor(() => {
      const preview = screen.getByRole('complementary', { name: 'Quick preview' });
      expect(within(preview).getByRole('heading', { name: 'Plant biology notes.md' })).toBeInTheDocument();
    });
  });

  it('does not steal Escape from open popovers/listboxes or block bare Escape when search state is already empty', () => {
    mockWideScreen(false);
    renderWorkbench('/search');

    const input = screen.getByRole('textbox', { name: 'Search your documents' });
    input.blur();

    // When search has no query, filter, or selected result, bare Escape does not preventDefault.
    const emptyEsc = new KeyboardEvent('keydown', { key: 'Escape', cancelable: true, bubbles: true });
    document.body.dispatchEvent(emptyEsc);
    expect(emptyEsc.defaultPrevented).toBe(false);
    expect(input).not.toHaveFocus();

    // With an active query and an open listbox/popover, Escape must not steal focus to search input.
    fireEvent.change(input, { target: { value: 'photosynthesis' } });
    input.blur();
    const popover = document.createElement('div');
    popover.setAttribute('data-radix-popper-content-wrapper', '');
    popover.innerHTML = '<div data-state="open" role="listbox">Option</div>';
    document.body.appendChild(popover);
    try {
      const overlayEsc = new KeyboardEvent('keydown', { key: 'Escape', cancelable: true, bubbles: true });
      document.body.dispatchEvent(overlayEsc);
      expect(overlayEsc.defaultPrevented).toBe(false);
      expect(input).not.toHaveFocus();
    } finally {
      popover.remove();
    }
  });
});
