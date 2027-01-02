import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';

import { PDFViewer } from '../PDFViewer';

const { items, proxy, readFileBytes, corpusReadEntryBytes, seenFiles } = vi.hoisted(() => {
  const items = ['Unrelated heading', 'This cited passage', 'continues on another line', 'and must be highlighted.', 'Unrelated footer'];
  return {
    items,
    proxy: {
      numPages: 2,
      getPage: vi.fn(async () => ({
        getTextContent: async () => ({ items: items.map(str => ({ str })) }),
        getViewport: () => ({ width: 612, height: 792 }),
      })),
      getOutline: vi.fn(async () => [
        { title: 'Chapter 1', dest: [0] },
        { title: 'Chapter 2', dest: [1] },
      ]),
    },
    readFileBytes: vi.fn(async () => ({ ok: true as const, data: new Uint8Array([1]) })),
    corpusReadEntryBytes: vi.fn(async () => ({ ok: true as const, data: new Uint8Array([2, 3]) })),
    seenFiles: [] as unknown[],
  };
});
vi.mock('@/lib/api/api', () => ({
  default: {
    readFileBytes,
    corpusReadEntryBytes,
  },
}));
vi.mock('react-pdf', async () => {
  const { useEffect } = await import('react');
  return {
    pdfjs: { GlobalWorkerOptions: {} },
    Document: ({ file, onLoadSuccess, children }: { file?: unknown; onLoadSuccess: (_proxy: typeof proxy) => void; children: React.ReactNode }) => {
      seenFiles.push(file);
      useEffect(() => { onLoadSuccess(proxy); }, [onLoadSuccess]);
      return children;
    },
    Page: ({ customTextRenderer, pageNumber }: { customTextRenderer?: (_item: { str: string; itemIndex: number }) => string; pageNumber: number }) => (
      <div data-testid="pdf-text" data-page={pageNumber}>
        {items.map((str, itemIndex) => <span key={itemIndex} dangerouslySetInnerHTML={{ __html: customTextRenderer?.({ str, itemIndex }) ?? str }} />)}
      </div>
    ),
  };
});

describe('PDF citation navigation', () => {
  beforeEach(() => {
    vi.clearAllMocks();
    seenFiles.length = 0;
  });

  it('highlights across lines even with a known page, then clears marks for an unmatched citation', async () => {
    const onMatch = vi.fn();
    const { rerender } = render(<PDFViewer filePath="/test.pdf" highlight={{ text: items.slice(1, 4).join(' '), page: 2 }} onMatch={onMatch} />);
    await waitFor(() => expect(screen.getByTestId('pdf-text').querySelectorAll('mark')).toHaveLength(3), { timeout: 5000 });
    expect(screen.getByTestId('pdf-text')).toHaveAttribute('data-page', '2');
    expect(onMatch).toHaveBeenLastCalledWith('exact');
    rerender(<PDFViewer filePath="/test.pdf" highlight={{ text: 'A completely different passage absent from this PDF', page: 1 }} onMatch={onMatch} />);
    await waitFor(() => expect(onMatch).toHaveBeenLastCalledWith('none'));
    expect(screen.getByTestId('pdf-text').querySelectorAll('mark')).toHaveLength(0);
    expect(screen.getByTestId('pdf-text')).toHaveAttribute('data-page', '1');
  });

  it('jumps to highlight.page and reports location when text layer has no match (OCR fallback)', async () => {
    const onMatch = vi.fn();
    const onLocationResolved = vi.fn();
    render(
      <PDFViewer
        filePath="/ocr-scan.pdf"
        highlight={{ text: 'OCR passage absent from PDF text layer', page: 2 }}
        onMatch={onMatch}
        onLocationResolved={onLocationResolved}
      />,
    );
    await waitFor(() => expect(onMatch).toHaveBeenCalledWith('none'));
    expect(screen.getByTestId('pdf-text')).toHaveAttribute('data-page', '2');
    expect(onLocationResolved).toHaveBeenCalledWith('p. 2');
  });

  it('prefers custom loadBytes over corpusRef and falls back to corpusRef when loadBytes is absent', async () => {
    const customBytes = new Uint8Array([9, 8, 7]);
    const loadBytes = vi.fn(async () => ({ ok: true as const, data: customBytes }));
    const corpusRef = { sourceId: 'explorer:abc', entryPath: 'papers/paper.pdf' };

    const first = render(
      <PDFViewer filePath="/repo/papers/paper.pdf" corpusRef={corpusRef} loadBytes={loadBytes} />,
    );
    await waitFor(() => expect(loadBytes).toHaveBeenCalledTimes(1));
    await waitFor(() => {
      expect(seenFiles).toContainEqual({ data: customBytes });
    });
    expect(corpusReadEntryBytes).not.toHaveBeenCalled();
    expect(readFileBytes).not.toHaveBeenCalled();
    first.unmount();

    seenFiles.length = 0;
    const corpusBytes = new Uint8Array([4, 5, 6]);
    corpusReadEntryBytes.mockResolvedValueOnce({ ok: true as const, data: corpusBytes });

    render(<PDFViewer filePath="/repo/papers/paper.pdf" corpusRef={corpusRef} />);
    await waitFor(() => {
      expect(corpusReadEntryBytes).toHaveBeenCalledWith('explorer:abc', 'papers/paper.pdf');
    });
    await waitFor(() => {
      expect(seenFiles).toContainEqual({ data: corpusBytes });
    });
    expect(readFileBytes).not.toHaveBeenCalled();
  });

  it('supports editable page jump, outline navigation, keyboard navigation, and Cmd+F search', async () => {
    render(<PDFViewer filePath="/test.pdf" />);
    await waitFor(() => expect(screen.getByTestId('pdf-text')).toHaveAttribute('data-page', '1'));

    // Editable page input jumps to page 2.
    const pageInput = screen.getByRole('textbox', { name: 'Page number' });
    fireEvent.focus(pageInput);
    fireEvent.change(pageInput, { target: { value: '2' } });
    fireEvent.keyDown(pageInput, { key: 'Enter' });
    expect(screen.getByTestId('pdf-text')).toHaveAttribute('data-page', '2');

    // Keyboard navigation (k / ArrowLeft returns to page 1).
    fireEvent.keyDown(window, { key: 'k' });
    expect(screen.getByTestId('pdf-text')).toHaveAttribute('data-page', '1');

    // Outline drawer jumps to Chapter 2 (page 2).
    fireEvent.click(screen.getByRole('button', { name: 'Toggle outline' }));
    const chapter2 = await screen.findByRole('button', { name: 'Chapter 2' });
    fireEvent.click(chapter2);
    await waitFor(() => expect(screen.getByTestId('pdf-text')).toHaveAttribute('data-page', '2'));

    // Cmd+F opens in-PDF search and highlights matches.
    fireEvent.keyDown(window, { key: 'f', metaKey: true });
    const searchInput = await screen.findByRole('textbox', { name: 'Find in PDF' });
    fireEvent.change(searchInput, { target: { value: 'cited passage' } });
    await waitFor(() => expect(screen.getByText('1 / 2')).toBeInTheDocument());
  });
});
