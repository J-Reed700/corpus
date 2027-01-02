import { useCallback, useEffect, useMemo, useRef, useState } from 'react';

import { useVirtualizer } from '@tanstack/react-virtual';
import { AlertCircle, Loader2 } from 'lucide-react';
import { Document, Page, pdfjs } from 'react-pdf';

import { useApi } from '@/contexts/ApiContext';
import {
  hasTauriAssetProtocol,
  isScopedAssetPath,
  readSourceBytes,
} from '@/features/reading/hooks/readSourceFile';
import {
  buildItemTextRenderer,
  buildPassageTextRenderer,
  findPassagePage,
} from '@/features/reading/model/pdfPassageSearch';
import type { ApiResult } from '@/types';
import type { PassageLocator, PassageMatchTier } from '@/types/domain/conversation';
import type { CorpusSourceRef } from '@/types/domain/corpus';
import { assetUrl } from '@/utils/files/assetUrl';
import { isRemoteFileSource, resolveLocalPathFromViewerSource } from '@/utils/files/fileSources';

import {
  PDFOutlineDrawer,
  PDFSearchBar,
  PDFViewerToolbar,
  type FitMode,
  type PdfOutlineNode,
  type ScrollMode,
} from './PDFViewerChrome';

import 'react-pdf/dist/Page/AnnotationLayer.css';
import 'react-pdf/dist/Page/TextLayer.css';
import '@/features/reading/components/reading.css';

// Configure PDF.js worker (bundled with app for CSP + offline support)
pdfjs.GlobalWorkerOptions.workerSrc = new URL(
  'pdfjs-dist/build/pdf.worker.min.mjs',
  import.meta.url,
).toString();

type DestroyablePdfProxy = Parameters<typeof findPassagePage>[0] & {
  destroy?: () => Promise<void> | void;
  getOutline?: () => Promise<PdfOutlineNode[] | null>;
  getDestination?: (_dest: string) => Promise<unknown[] | null>;
  getPageIndex?: (_ref: unknown) => Promise<number>;
};

const DEFAULT_PAGE_SIZE = { width: 612, height: 792 };
const PAGE_GAP = 24;

export interface PDFViewerProps {
  filePath: string;
  corpusRef?: CorpusSourceRef;
  title?: string;
  /** Optional custom byte loader (e.g. Explorer root-scoped binary IPC). */
  loadBytes?: () => Promise<ApiResult<Uint8Array>>;
  /**
   * A cited passage to land on. No extractor writes a page number into a
   * chunk, so the page is resolved here by scanning the loaded document — the
   * label is reported back through `onLocationResolved` once it is a fact.
   */
  highlight?: PassageLocator | null;
  onLocationResolved?: (_label: string) => void;
  onMatch?: (_tier: PassageMatchTier) => void;
}

export function PDFViewer({
  filePath,
  corpusRef,
  title: _title,
  loadBytes,
  highlight,
  onLocationResolved,
  onMatch,
}: PDFViewerProps) {
  const api = useApi();
  const [numPages, setNumPages] = useState<number>(0);
  const [pageNumber, setPageNumber] = useState(1);
  const [isEditingPage, setIsEditingPage] = useState(false);
  const [pageInput, setPageInput] = useState('1');
  const [scale, setScale] = useState(1.0);
  const [fitMode, setFitMode] = useState<FitMode>('custom');
  const [scrollMode, setScrollMode] = useState<ScrollMode>('single');
  const [pageBaseSize, setPageBaseSize] = useState(DEFAULT_PAGE_SIZE);
  const [containerSize, setContainerSize] = useState({ width: 0, height: 0 });
  const [isLoading, setIsLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [pdfBytes, setPdfBytes] = useState<Uint8Array | null>(null);
  const [assetSrc, setAssetSrc] = useState<string | null>(null);
  const [isResolvingPassage, setIsResolvingPassage] = useState(false);
  const [passageHit, setPassageHit] = useState<Awaited<ReturnType<typeof findPassagePage>>>(null);

  // Outline / TOC state
  const [outline, setOutline] = useState<PdfOutlineNode[]>([]);
  const [isOutlineOpen, setIsOutlineOpen] = useState(false);

  // In-PDF search state
  const [isSearchOpen, setIsSearchOpen] = useState(false);
  const [searchQuery, setSearchQuery] = useState('');
  const [searchMatches, setSearchMatches] = useState<number[]>([]);
  const [activeMatchIndex, setActiveMatchIndex] = useState(0);
  const [isSearchingText, setIsSearchingText] = useState(false);

  const pdfProxyRef = useRef<DestroyablePdfProxy | null>(null);
  const loadIdRef = useRef(0);
  const [proxyReadyAt, setProxyReadyAt] = useState(0);
  const containerRef = useRef<HTMLDivElement | null>(null);
  const searchInputRef = useRef<HTMLInputElement | null>(null);

  const onLocationResolvedRef = useRef(onLocationResolved);
  const onMatchRef = useRef(onMatch);
  const loadBytesRef = useRef(loadBytes);

  useEffect(() => {
    onLocationResolvedRef.current = onLocationResolved;
    onMatchRef.current = onMatch;
    loadBytesRef.current = loadBytes;
  }, [onLocationResolved, onMatch, loadBytes]);

  const hasCustomLoader = loadBytes !== undefined;
  const isRemoteSource = useMemo(() => isRemoteFileSource(filePath), [filePath]);
  const highlightText = highlight?.text ?? '';
  const highlightPage = highlight?.page;

  const effectiveScale = useMemo(() => {
    if (fitMode === 'width' && containerSize.width > 96) {
      const fitted = (containerSize.width - 64) / pageBaseSize.width;
      return Math.max(0.5, Math.min(3.0, Math.round(fitted * 100) / 100));
    }
    if (fitMode === 'page' && containerSize.width > 96 && containerSize.height > 96) {
      const widthRatio = (containerSize.width - 64) / pageBaseSize.width;
      const heightRatio = (containerSize.height - 64) / pageBaseSize.height;
      const fitted = Math.min(widthRatio, heightRatio);
      return Math.max(0.5, Math.min(3.0, Math.round(fitted * 100) / 100));
    }
    return scale;
  }, [containerSize.height, containerSize.width, fitMode, pageBaseSize.height, pageBaseSize.width, scale]);

  // Observe scroll container dimensions for Fit-to-Width / Fit-to-Page presets.
  useEffect(() => {
    const node = containerRef.current;
    if (!node) return;
    const syncSize = (width: number, height: number) => {
      setContainerSize((prev) =>
        prev.width === width && prev.height === height ? prev : { width, height },
      );
    };
    if (node.clientWidth > 0 || node.clientHeight > 0) {
      syncSize(node.clientWidth, node.clientHeight);
    }
    if (typeof ResizeObserver === 'undefined') return;
    const observer = new ResizeObserver((entries) => {
      const entry = entries[0];
      if (!entry) return;
      syncSize(Math.round(entry.contentRect.width), Math.round(entry.contentRect.height));
    });
    observer.observe(node);
    return () => observer.disconnect();
  }, []);

  const estimatedPageHeight = Math.round(pageBaseSize.height * effectiveScale) + PAGE_GAP;

  const pageVirtualizer = useVirtualizer({
    count: scrollMode === 'continuous' ? numPages : 0,
    getScrollElement: () => containerRef.current,
    getItemKey: (index) => `pdf-page-${index + 1}`,
    estimateSize: () => estimatedPageHeight,
    overscan: 2,
  });

  const jumpToPage = useCallback(
    (target: number) => {
      const upper = Math.max(1, numPages);
      const clamped = Math.max(1, Math.min(upper, Math.trunc(target)));
      setPageNumber(clamped);
      if (scrollMode === 'continuous' && numPages > 0) {
        pageVirtualizer.scrollToIndex(clamped - 1, { align: 'start' });
      }
    },
    [numPages, pageVirtualizer, scrollMode],
  );

  const destroyCurrentProxy = useCallback(() => {
    const proxy = pdfProxyRef.current;
    pdfProxyRef.current = null;
    if (proxy) {
      void Promise.resolve(proxy.destroy?.()).catch(() => {});
    }
  }, []);

  const corpusSourceId = corpusRef?.sourceId;
  const corpusEntryPath = corpusRef?.entryPath;
  const hasCorpusRef = Boolean(corpusSourceId && corpusEntryPath);

  const loadPdfBytes = useCallback(
    async (resolvedPath: string, loadId: number, preferIpc = false) => {
      try {
        const customLoader = loadBytesRef.current;
        const activeCorpusRef =
          corpusSourceId && corpusEntryPath
            ? { sourceId: corpusSourceId, entryPath: corpusEntryPath }
            : undefined;
        const fileResult = customLoader
          ? await customLoader()
          : activeCorpusRef
            ? await readSourceBytes(resolvedPath, api, activeCorpusRef)
            : preferIpc
              ? await api.readFileBytes(resolvedPath)
              : await readSourceBytes(resolvedPath, api);
        if (!fileResult.ok) {
          throw new Error(fileResult.error || 'Failed to read PDF bytes');
        }
        if (loadIdRef.current === loadId) {
          setPdfBytes(fileResult.data);
        }
      } catch (loadError: unknown) {
        if (loadIdRef.current === loadId) {
          setError(loadError instanceof Error ? loadError.message : 'Failed to load PDF bytes');
          setIsLoading(false);
        }
      }
    },
    [api, corpusEntryPath, corpusSourceId],
  );

  useEffect(() => {
    loadIdRef.current += 1;
    const loadId = loadIdRef.current;

    setIsLoading(true);
    setError(null);
    setNumPages(0);
    setPageNumber(1);
    setIsEditingPage(false);
    setPdfBytes(null);
    setAssetSrc(null);
    setOutline([]);
    setSearchMatches([]);
    setActiveMatchIndex(0);
    destroyCurrentProxy();
    setPassageHit(null);

    if (hasCustomLoader || hasCorpusRef) {
      void loadPdfBytes(filePath, loadId, !hasCustomLoader);
      return () => {
        loadIdRef.current += 1;
        destroyCurrentProxy();
      };
    }

    if (isRemoteSource) {
      return () => {
        loadIdRef.current += 1;
        destroyCurrentProxy();
      };
    }

    const resolvedPath = resolveLocalPathFromViewerSource(filePath);
    if (hasTauriAssetProtocol() && isScopedAssetPath(resolvedPath)) {
      setAssetSrc(assetUrl(resolvedPath));
    } else {
      void loadPdfBytes(resolvedPath, loadId);
    }

    return () => {
      loadIdRef.current += 1;
      destroyCurrentProxy();
    };
  }, [destroyCurrentProxy, filePath, hasCorpusRef, hasCustomLoader, isRemoteSource, loadPdfBytes]);

  const onDocumentLoadSuccess = useCallback((proxy: { numPages: number }) => {
    const nextProxy = proxy as DestroyablePdfProxy;
    if (pdfProxyRef.current && pdfProxyRef.current !== nextProxy) {
      void Promise.resolve(pdfProxyRef.current.destroy?.()).catch(() => {});
    }
    // Keep the proxy: passage resolution, outline, and in-PDF search need
    // `getPage`/`getTextContent`/`getOutline`, which only this object exposes.
    pdfProxyRef.current = nextProxy;
    setProxyReadyAt(Date.now());
    setNumPages(proxy.numPages);
    setIsLoading(false);
    setPageNumber((current) => (current > proxy.numPages ? 1 : current));

    if (typeof nextProxy.getPage === 'function') {
      void Promise.resolve(nextProxy.getPage(1))
        .then((page) => {
          const pageWithViewport = page as {
            getViewport?: (_opts: { scale: number }) => { width: number; height: number };
          };
          const vp = pageWithViewport.getViewport?.({ scale: 1 });
          if (vp && vp.width > 0 && vp.height > 0) {
            setPageBaseSize({ width: vp.width, height: vp.height });
          }
        })
        .catch(() => {});
    }

    if (typeof nextProxy.getOutline === 'function') {
      void Promise.resolve(nextProxy.getOutline())
        .then((items) => {
          if (pdfProxyRef.current === nextProxy) {
            setOutline(Array.isArray(items) ? items : []);
          }
        })
        .catch(() => {
          if (pdfProxyRef.current === nextProxy) {
            setOutline([]);
          }
        });
    } else {
      setOutline([]);
    }
  }, []);

  useEffect(() => {
    setPassageHit(null);
    setIsResolvingPassage(false);
    const proxy = pdfProxyRef.current;
    if (!proxy) return;

    const validHighlightPage =
      typeof highlightPage === 'number' &&
      Number.isInteger(highlightPage) &&
      highlightPage >= 1 &&
      highlightPage <= proxy.numPages
        ? highlightPage
        : null;

    if (!highlightText.trim()) {
      if (validHighlightPage !== null) {
        setPageNumber(validHighlightPage);
        onLocationResolvedRef.current?.(`p. ${validHighlightPage}`);
      }
      return;
    }

    const signal = { aborted: false };
    setIsResolvingPassage(true);
    void findPassagePage(proxy, highlightText, { signal, preferredPage: highlightPage })
      .then((hit) => {
        if (signal.aborted) return;
        if (hit) {
          setPageNumber(hit.page);
          setPassageHit(hit);
          onLocationResolvedRef.current?.(`p. ${hit.page}`);
          onMatchRef.current?.('exact');
          return;
        }
        // OCR'd PDFs have no selectable text layer, so fall back to the indexed
        // page number when one is available and within bounds.
        if (validHighlightPage !== null) {
          setPageNumber(validHighlightPage);
          onLocationResolvedRef.current?.(`p. ${validHighlightPage}`);
        }
        onMatchRef.current?.('none');
      })
      .catch(() => {
        if (!signal.aborted) {
          if (validHighlightPage !== null) {
            setPageNumber(validHighlightPage);
            onLocationResolvedRef.current?.(`p. ${validHighlightPage}`);
          }
          onMatchRef.current?.('none');
        }
      })
      .finally(() => {
        if (!signal.aborted) setIsResolvingPassage(false);
      });

    return () => {
      signal.aborted = true;
    };
  }, [proxyReadyAt, highlightText, highlightPage]);

  // In-PDF text search across all pages (abortable, no page cap).
  useEffect(() => {
    const trimmed = searchQuery.trim().toLowerCase();
    const proxy = pdfProxyRef.current;
    if (!isSearchOpen || !trimmed || !proxy) {
      setSearchMatches([]);
      setActiveMatchIndex(0);
      setIsSearchingText(false);
      return;
    }

    let cancelled = false;
    const timer = window.setTimeout(() => {
      setIsSearchingText(true);
      void (async () => {
        const matchedPages: number[] = [];
        for (let pageIdx = 1; pageIdx <= proxy.numPages; pageIdx += 1) {
          if (cancelled) return;
          try {
            const page = await proxy.getPage(pageIdx);
            const content = await page.getTextContent();
            const text = content.items.map((item) => item.str ?? '').join(' ').toLowerCase();
            page.cleanup?.();
            if (text.includes(trimmed)) {
              matchedPages.push(pageIdx);
            }
          } catch {
            // Skip unreadable page.
          }
        }
        if (cancelled) return;
        setSearchMatches(matchedPages);
        setActiveMatchIndex(0);
        setIsSearchingText(false);
        if (matchedPages.length > 0) {
          jumpToPage(matchedPages[0]!);
        }
      })();
    }, 180);

    return () => {
      cancelled = true;
      window.clearTimeout(timer);
    };
  }, [isSearchOpen, jumpToPage, proxyReadyAt, searchQuery]);

  const navigateToOutlineDest = useCallback(
    async (dest: string | unknown[] | null | undefined) => {
      const proxy = pdfProxyRef.current;
      if (!proxy || !dest) return;
      try {
        let resolved: unknown[] | null = null;
        if (typeof dest === 'string') {
          resolved = (await proxy.getDestination?.(dest)) ?? null;
        } else if (Array.isArray(dest)) {
          resolved = dest;
        }
        if (!resolved || resolved.length === 0) return;
        const ref = resolved[0];
        let targetPage: number | null = null;
        if (typeof ref === 'number') {
          targetPage = ref + 1;
        } else if (ref && typeof proxy.getPageIndex === 'function') {
          const idx = await proxy.getPageIndex(ref);
          targetPage = idx + 1;
        }
        if (targetPage !== null && targetPage >= 1 && targetPage <= proxy.numPages) {
          jumpToPage(targetPage);
        }
      } catch {
        // Ignore malformed outline destinations.
      }
    },
    [jumpToPage],
  );

  const searchTextRenderer = useMemo(() => {
    const trimmed = searchQuery.trim();
    if (!isSearchOpen || !trimmed) return undefined;
    return buildPassageTextRenderer(trimmed);
  }, [isSearchOpen, searchQuery]);

  const passageTextRenderer = useMemo(
    () => (passageHit?.needle ? buildItemTextRenderer(passageHit.marks) : undefined),
    [passageHit],
  );

  const getTextRendererForPage = useCallback(
    (page: number) => {
      if (searchTextRenderer && searchMatches.includes(page)) {
        return searchTextRenderer;
      }
      if (passageTextRenderer && passageHit?.page === page) {
        return passageTextRenderer;
      }
      return undefined;
    },
    [passageHit, passageTextRenderer, searchMatches, searchTextRenderer],
  );

  const scrollToMark = useCallback(() => {
    containerRef.current
      ?.querySelector('.sourcework-pdf-mark')
      ?.scrollIntoView?.({ block: 'center' });
  }, []);

  const onDocumentLoadError = useCallback(
    (loadError: Error) => {
      if (assetSrc) {
        setAssetSrc(null);
        setIsLoading(true);
        void loadPdfBytes(resolveLocalPathFromViewerSource(filePath), loadIdRef.current, true);
        return;
      }
      console.error('PDF load error:', loadError);
      setError(loadError.message);
      setIsLoading(false);
    },
    [assetSrc, filePath, loadPdfBytes],
  );

  const goToPrevPage = useCallback(() => jumpToPage(pageNumber - 1), [jumpToPage, pageNumber]);
  const goToNextPage = useCallback(() => jumpToPage(pageNumber + 1), [jumpToPage, pageNumber]);

  const zoomIn = useCallback(() => {
    setFitMode('custom');
    setScale((s) => Math.min(3.0, Math.round((s + 0.2) * 100) / 100));
  }, []);

  const zoomOut = useCallback(() => {
    setFitMode('custom');
    setScale((s) => Math.max(0.5, Math.round((s - 0.2) * 100) / 100));
  }, []);

  const resetZoom = useCallback(() => {
    setFitMode('custom');
    setScale(1.0);
  }, []);

  const stepSearchMatch = useCallback(
    (delta: number) => {
      if (searchMatches.length === 0) return;
      const nextIdx = (activeMatchIndex + delta + searchMatches.length) % searchMatches.length;
      setActiveMatchIndex(nextIdx);
      const targetPage = searchMatches[nextIdx];
      if (targetPage !== undefined) {
        jumpToPage(targetPage);
      }
    },
    [activeMatchIndex, jumpToPage, searchMatches],
  );

  const commitPageInput = useCallback(() => {
    const parsed = Number.parseInt(pageInput.trim(), 10);
    if (Number.isInteger(parsed) && parsed >= 1 && numPages > 0) {
      jumpToPage(parsed);
    }
    setIsEditingPage(false);
  }, [jumpToPage, numPages, pageInput]);

  // Keyboard navigation: ←/→, j/k, ⌘+/⌘-/⌘0, ⌘F.
  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.defaultPrevented) return;
      const mod = event.metaKey || event.ctrlKey;

      if (mod && !event.altKey && !event.shiftKey && event.key.toLowerCase() === 'f') {
        event.preventDefault();
        setIsSearchOpen(true);
        requestAnimationFrame(() => searchInputRef.current?.focus());
        return;
      }

      if (mod && !event.altKey) {
        if (event.key === '+' || event.key === '=') {
          event.preventDefault();
          zoomIn();
          return;
        }
        if (event.key === '-') {
          event.preventDefault();
          zoomOut();
          return;
        }
        if (event.key === '0') {
          event.preventDefault();
          resetZoom();
          return;
        }
      }

      if (mod || event.altKey) return;
      const target = event.target instanceof HTMLElement ? event.target : null;
      if (
        target &&
        (target.tagName === 'INPUT' ||
          target.tagName === 'TEXTAREA' ||
          target.tagName === 'SELECT' ||
          target.isContentEditable)
      ) {
        return;
      }

      if (event.key === 'ArrowLeft' || event.key === 'k') {
        event.preventDefault();
        goToPrevPage();
      } else if (event.key === 'ArrowRight' || event.key === 'j') {
        event.preventDefault();
        goToNextPage();
      }
    };

    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [goToNextPage, goToPrevPage, resetZoom, zoomIn, zoomOut]);

  // Track visible page while scrolling in continuous mode.
  const handleContinuousScroll = useCallback(() => {
    if (scrollMode !== 'continuous') return;
    const virtualItems = pageVirtualizer.getVirtualItems();
    const firstVisible = virtualItems[0];
    if (!firstVisible) return;
    const visiblePage = firstVisible.index + 1;
    setPageNumber((current) => (current === visiblePage ? current : visiblePage));
  }, [pageVirtualizer, scrollMode]);

  const pdfSource = useMemo(
    () =>
      !hasCustomLoader && !hasCorpusRef && isRemoteSource
        ? filePath
        : (assetSrc ?? (pdfBytes ? { data: pdfBytes } : null)),
    [assetSrc, filePath, hasCorpusRef, hasCustomLoader, isRemoteSource, pdfBytes],
  );

  if (error) {
    return (
      <div className="flex h-full items-center justify-center bg-[hsl(var(--surface))] p-8">
        <div className="space-y-2 text-center">
          <AlertCircle className="mx-auto h-12 w-12 text-[hsl(var(--danger-fg))]" />
          <p className="font-medium text-[hsl(var(--danger-fg))]">Failed to load PDF</p>
          <p className="text-sm text-[hsl(var(--text-secondary))]">{error}</p>
        </div>
      </div>
    );
  }

  const singlePageRenderer = getTextRendererForPage(pageNumber);

  return (
    <div className="flex h-full flex-col bg-surface">
      <PDFViewerToolbar
        isOutlineOpen={isOutlineOpen}
        onToggleOutline={() => setIsOutlineOpen((open) => !open)}
        scrollMode={scrollMode}
        onToggleScrollMode={() =>
          setScrollMode((mode) => (mode === 'single' ? 'continuous' : 'single'))
        }
        pageNumber={pageNumber}
        numPages={numPages}
        isResolvingPassage={isResolvingPassage}
        isEditingPage={isEditingPage}
        pageInput={pageInput}
        onPageInputFocus={() => {
          setPageInput(String(pageNumber));
          setIsEditingPage(true);
        }}
        onPageInputChange={setPageInput}
        onPageInputCommit={commitPageInput}
        onPageInputCancel={() => setIsEditingPage(false)}
        onPrevPage={goToPrevPage}
        onNextPage={goToNextPage}
        isSearchOpen={isSearchOpen}
        onToggleSearch={() => {
          setIsSearchOpen((open) => {
            const next = !open;
            if (next) {
              requestAnimationFrame(() => searchInputRef.current?.focus());
            }
            return next;
          });
        }}
        fitMode={fitMode}
        onToggleFitWidth={() => setFitMode((mode) => (mode === 'width' ? 'custom' : 'width'))}
        onToggleFitPage={() => setFitMode((mode) => (mode === 'page' ? 'custom' : 'page'))}
        effectiveScale={effectiveScale}
        onZoomOut={zoomOut}
        onResetZoom={resetZoom}
        onZoomIn={zoomIn}
      />

      {isSearchOpen ? (
        <PDFSearchBar
          inputRef={searchInputRef}
          query={searchQuery}
          onQueryChange={setSearchQuery}
          isSearching={isSearchingText}
          matchCount={searchMatches.length}
          activeMatchIndex={activeMatchIndex}
          onPrevMatch={() => stepSearchMatch(-1)}
          onNextMatch={() => stepSearchMatch(1)}
          onClose={() => {
            setIsSearchOpen(false);
            setSearchQuery('');
          }}
        />
      ) : null}

      {/* Main area: optional Outline drawer + PDF content */}
      <div className="flex min-h-0 flex-1 overflow-hidden">
        {isOutlineOpen ? (
          <PDFOutlineDrawer
            outline={outline}
            onSelectDest={(dest) => void navigateToOutlineDest(dest)}
            onClose={() => setIsOutlineOpen(false)}
          />
        ) : null}

        <div
          ref={containerRef}
          onScroll={handleContinuousScroll}
          className="relative flex flex-1 items-start justify-center overflow-auto p-8"
        >
          {isLoading && (
            <div className="absolute inset-0 flex items-center justify-center bg-[hsl(var(--surface))]/70">
              <Loader2 className="h-8 w-8 animate-spin text-[hsl(var(--accent))]" />
            </div>
          )}
          {pdfSource ? (
            <Document
              file={pdfSource}
              onLoadSuccess={onDocumentLoadSuccess}
              onLoadError={onDocumentLoadError}
              loading={
                <div className="flex items-center justify-center bg-[hsl(var(--bg))] p-12">
                  <Loader2 className="h-8 w-8 animate-spin text-[hsl(var(--accent))]" />
                </div>
              }
            >
              {scrollMode === 'continuous' && numPages > 0 ? (
                <div
                  style={{
                    height: `${pageVirtualizer.getTotalSize()}px`,
                    width: `${Math.round(pageBaseSize.width * effectiveScale)}px`,
                    position: 'relative',
                  }}
                >
                  {pageVirtualizer.getVirtualItems().map((virtualPage) => {
                    const currentPageNum = virtualPage.index + 1;
                    const renderer = getTextRendererForPage(currentPageNum);
                    return (
                      <div
                        key={virtualPage.key}
                        style={{
                          position: 'absolute',
                          top: 0,
                          left: 0,
                          width: '100%',
                          transform: `translateY(${virtualPage.start}px)`,
                        }}
                        className="flex justify-center pb-6"
                      >
                        <div className="overflow-hidden rounded-lg shadow-md">
                          <Page
                            pageNumber={currentPageNum}
                            scale={effectiveScale}
                            renderTextLayer
                            renderAnnotationLayer
                            customTextRenderer={renderer}
                            onRenderTextLayerSuccess={renderer ? scrollToMark : undefined}
                          />
                        </div>
                      </div>
                    );
                  })}
                </div>
              ) : (
                <div className="overflow-hidden rounded-lg shadow-md">
                  <Page
                    pageNumber={pageNumber}
                    scale={effectiveScale}
                    renderTextLayer
                    renderAnnotationLayer
                    customTextRenderer={singlePageRenderer}
                    onRenderTextLayerSuccess={singlePageRenderer ? scrollToMark : undefined}
                  />
                </div>
              )}
            </Document>
          ) : (
            <div className="flex items-center justify-center rounded-lg bg-[hsl(var(--bg))] p-12 shadow-md">
              <Loader2 className="h-8 w-8 animate-spin text-[hsl(var(--accent))]" />
            </div>
          )}
        </div>
      </div>
    </div>
  );
}
