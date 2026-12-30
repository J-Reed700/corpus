import { useCallback, useEffect, useMemo, useRef, useState, type KeyboardEvent as ReactKeyboardEvent } from 'react';

import { Check, Code2, Copy, Eye, WrapText, X } from 'lucide-react';

import { useSplitDrag } from '@/components/ui/layout/useSplitDrag';
import { useReaderStore } from '@/features/reading';
import { svgImageUrl } from '@/lib/dom/svgImage';
import { cn } from '@/lib/dom/utils';
import {
  ARTIFACT_DEFAULT_WIDTH,
  ARTIFACT_MAX_WIDTH,
  ARTIFACT_MIN_CHAT_WIDTH,
  ARTIFACT_MIN_WIDTH,
  useArtifactStore,
} from '@/shared/artifacts/artifactStore';
import { toast } from '@/stores/toastStore';
import { copyText } from '@/utils/ui/clipboard';

const KEY_STEP = 16;

export interface ArtifactPaneProps {
  rowWidth: number;
  availableWidth: number;
  resetKey: string | null;
}

/**
 * Docked split-pane beside Chat for inspecting long code blocks, SVG graphics,
 * or markdown snippets without losing sight of the conversation. Coordinates
 * cleanly with `ReaderPane` so only one right-hand pane is open at a time.
 */
export function ArtifactPane({ rowWidth, availableWidth, resetKey }: ArtifactPaneProps) {
  const artifact = useArtifactStore((state) => state.artifact);
  const storedWidth = useArtifactStore((state) => state.width);
  const setStoredWidth = useArtifactStore((state) => state.setWidth);
  const close = useArtifactStore((state) => state.close);
  const registerPane = useArtifactStore((state) => state.registerPane);
  const readerOpen = useReaderStore((state) => state.session !== null);
  const closeReader = useReaderStore((state) => state.close);

  const [tab, setTab] = useState<'code' | 'preview'>('code');
  const [wrap, setWrap] = useState(false);
  const [copied, setCopied] = useState(false);
  const paneRef = useRef<HTMLElement | null>(null);

  useEffect(() => registerPane(), [registerPane]);
  useEffect(() => {
    close();
  }, [resetKey, close]);
  useEffect(() => close, [close]);

  // One right-hand pane at a time, and whichever was opened last stays: opening
  // a citation closes the artifact, and opening an artifact closes the reader.
  const readerWasOpen = useRef(readerOpen);
  useEffect(() => {
    const readerJustOpened = readerOpen && !readerWasOpen.current;
    readerWasOpen.current = readerOpen;
    if (!readerOpen || !artifact) return;
    if (readerJustOpened) close();
    else closeReader();
  }, [readerOpen, artifact, close, closeReader]);

  useEffect(() => {
    if (!artifact) return;
    setTab(artifact.kind === 'svg' ? 'preview' : 'code');
    setCopied(false);
  }, [artifact]);

  const maxWidth = useMemo(
    () =>
      Math.max(
        ARTIFACT_MIN_WIDTH,
        Math.min(ARTIFACT_MAX_WIDTH, rowWidth * 0.6, availableWidth - ARTIFACT_MIN_CHAT_WIDTH),
      ),
    [rowWidth, availableWidth],
  );
  const paneWidth = Math.min(storedWidth, maxWidth);

  const applyWidth = useCallback(
    (px: number) => {
      setStoredWidth(Math.min(maxWidth, Math.max(ARTIFACT_MIN_WIDTH, px)));
    },
    [maxWidth, setStoredWidth],
  );

  const { dragging: isDragging, pointerProps } = useSplitDrag({
    width: paneWidth,
    min: ARTIFACT_MIN_WIDTH,
    max: maxWidth,
    side: -1,
    onMove: applyWidth,
  });

  useEffect(() => {
    if (!artifact) return;
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key !== 'Escape') return;
      const target = event.target;
      if (
        target instanceof Element
        && target.closest('input, textarea, select, [contenteditable="true"]')
      ) {
        return;
      }
      event.preventDefault();
      close();
    };
    document.addEventListener('keydown', onKeyDown);
    return () => document.removeEventListener('keydown', onKeyDown);
  }, [artifact, close]);

  const handleHandleKeyDown = (event: ReactKeyboardEvent<HTMLDivElement>) => {
    if (event.key === 'ArrowLeft') {
      event.preventDefault();
      applyWidth(paneWidth + KEY_STEP);
    } else if (event.key === 'ArrowRight') {
      event.preventDefault();
      applyWidth(paneWidth - KEY_STEP);
    }
  };

  const handleCopy = () => {
    if (!artifact) return;
    void copyText(artifact.code).then((done) => {
      if (!done) {
        toast.error("Couldn't copy the code");
        return;
      }
      setCopied(true);
      setTimeout(() => setCopied(false), 1600);
    });
  };

  const drawing = useMemo(() => (artifact?.kind === 'svg' ? svgImageUrl(artifact.code) : null), [artifact]);

  const lines = useMemo(() => (artifact ? artifact.code.split('\n') : []), [artifact]);

  if (!artifact) return null;

  const supportsPreview = artifact.kind === 'svg';

  return (
    <aside
      ref={paneRef}
      tabIndex={-1}
      aria-label="Artifact inspector"
      className={`reader-pane${isDragging ? ' reader-pane--dragging' : ''}`}
      style={{ width: `${paneWidth}px` }}
    >
      <div
        role="separator"
        aria-orientation="vertical"
        aria-label="Resize artifact pane"
        aria-valuenow={Math.round(paneWidth)}
        aria-valuemin={ARTIFACT_MIN_WIDTH}
        aria-valuemax={Math.round(maxWidth)}
        tabIndex={0}
        className="reader-pane-handle"
        {...pointerProps}
        onDoubleClick={() => applyWidth(ARTIFACT_DEFAULT_WIDTH)}
        onKeyDown={handleHandleKeyDown}
      />

      <header className="flex shrink-0 items-center justify-between gap-2 border-b border-border-subtle bg-surface px-4 py-2.5">
        <div className="flex min-w-0 items-center gap-2">
          <span className="inline-flex shrink-0 items-center rounded bg-accent-muted px-1.5 py-0.5 font-mono text-xxs font-medium text-accent">
            {artifact.language}
          </span>
          <h2 className="truncate text-ui font-semibold text-text-primary">{artifact.title}</h2>
          <span className="shrink-0 font-mono text-xxs tabular-nums text-text-muted">
            {lines.length} {lines.length === 1 ? 'line' : 'lines'}
          </span>
        </div>

        <div className="flex shrink-0 items-center gap-1">
          {supportsPreview && (
            <div
              role="tablist"
              aria-label="Artifact view"
              className="mr-1 inline-flex rounded-md border border-border-subtle bg-surface-sunken p-0.5"
            >
              <button
                type="button"
                role="tab"
                aria-selected={tab === 'preview'}
                onClick={() => setTab('preview')}
                className={cn(
                  'inline-flex items-center gap-1 rounded px-2 py-0.5 text-xxs font-medium transition-colors duration-fast',
                  tab === 'preview' ? 'bg-surface text-text-primary shadow-sm' : 'text-text-tertiary hover:text-text-primary',
                )}
              >
                <Eye className="h-3 w-3" aria-hidden="true" />
                Preview
              </button>
              <button
                type="button"
                role="tab"
                aria-selected={tab === 'code'}
                onClick={() => setTab('code')}
                className={cn(
                  'inline-flex items-center gap-1 rounded px-2 py-0.5 text-xxs font-medium transition-colors duration-fast',
                  tab === 'code' ? 'bg-surface text-text-primary shadow-sm' : 'text-text-tertiary hover:text-text-primary',
                )}
              >
                <Code2 className="h-3 w-3" aria-hidden="true" />
                Code
              </button>
            </div>
          )}

          {tab === 'code' && (
            <button
              type="button"
              onClick={() => setWrap((value) => !value)}
              aria-pressed={wrap}
              aria-label="Toggle line wrap"
              title="Toggle line wrap"
              className={cn(
                'inline-flex h-7 w-7 items-center justify-center rounded-md text-text-tertiary transition-colors duration-fast hover:bg-surface-raised hover:text-text-primary',
                wrap && 'bg-surface-raised text-text-primary',
              )}
            >
              <WrapText className="h-3.5 w-3.5" aria-hidden="true" />
            </button>
          )}

          <button
            type="button"
            onClick={handleCopy}
            aria-label={copied ? 'Copied' : 'Copy artifact'}
            className={cn(
              'inline-flex h-7 items-center gap-1 rounded-md px-2 text-xs font-medium transition-colors duration-fast',
              copied
                ? 'bg-success-muted text-success-fg'
                : 'text-text-secondary hover:bg-surface-raised hover:text-text-primary',
            )}
          >
            {copied ? <Check className="h-3.5 w-3.5" aria-hidden="true" /> : <Copy className="h-3.5 w-3.5" aria-hidden="true" />}
            <span>{copied ? 'Copied' : 'Copy'}</span>
          </button>

          <button
            type="button"
            onClick={close}
            aria-label="Close artifact pane"
            className="inline-flex h-7 w-7 items-center justify-center rounded-md text-text-tertiary transition-colors duration-fast hover:bg-surface-raised hover:text-text-primary"
          >
            <X className="h-4 w-4" aria-hidden="true" />
          </button>
        </div>
      </header>

      <div className="min-h-0 flex-1 overflow-auto bg-surface-sunken">
        {tab === 'preview' && supportsPreview ? (
          <div className="flex min-h-full items-center justify-center p-6">
            {drawing ? (
              <img src={drawing} alt={artifact.title} className="max-w-full object-contain" />
            ) : (
              <p className="text-sm text-text-secondary">This drawing can&apos;t be shown.</p>
            )}
          </div>
        ) : (
          <div className="p-4 font-mono text-xs leading-relaxed">
            <table className="w-full border-collapse">
              <tbody>
                {lines.map((line, idx) => (
                  <tr key={idx}>
                    <td className="w-10 select-none pr-3 text-right align-top text-xxs tabular-nums text-text-muted">
                      {idx + 1}
                    </td>
                    <td
                      className={cn(
                        'align-top text-text-primary',
                        wrap ? 'whitespace-pre-wrap break-words' : 'whitespace-pre',
                      )}
                    >
                      {line || '\u00A0'}
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        )}
      </div>
    </aside>
  );
}
