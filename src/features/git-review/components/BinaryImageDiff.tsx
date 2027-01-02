import { useMemo, useState } from 'react';

import { Columns2, Image as ImageIcon, Layers, SlidersHorizontal } from 'lucide-react';

import type * as Wire from '@/lib/bindings';
import { svgImageUrl } from '@/lib/dom/svgImage';
import { cn } from '@/lib/dom/utils';
import { formatBytes } from '@/utils/formatting/formatters';

import { useReviewColumnContext } from './ReviewColumnContext';
import { useWorktreeImageSrc } from '../hooks/useBinaryImageSrc';

type ImageDiffMode = 'side-by-side' | 'swipe' | 'onion';

export interface BinaryImageDiffProps {
  file: Wire.FileChangeDto;
  base: Wire.FileSideDto | null;
  head: Wire.FileSideDto | null;
}

const shortId = (id: string | null): string => (id ? id.slice(0, 10) : 'none');

function formatDelta(baseSize: number | null, headSize: number | null): string | null {
  if (baseSize === null || headSize === null) return null;
  const delta = headSize - baseSize;
  if (delta === 0) return '0 B';
  return `${delta > 0 ? '+' : '−'}${formatBytes(Math.abs(delta))}`;
}

function ImageSlot({
  label,
  src,
  size,
  blob,
  tone,
}: {
  label: string;
  src: string | null;
  size: number | null;
  blob: string | null;
  tone: 'base' | 'head';
}) {
  return (
    <div className="flex min-w-0 flex-1 flex-col overflow-hidden rounded-md border border-border-subtle bg-surface">
      <div className="flex items-center justify-between gap-2 border-b border-border-subtle px-2.5 py-1 text-xxs">
        <span
          className={cn(
            'font-mono tabular-nums',
            tone === 'head' ? 'text-success-fg' : 'text-danger-fg',
          )}
        >
          {label}: {size !== null ? formatBytes(size) : '—'}
          {blob ? ` · ${shortId(blob)}` : ''}
        </span>
      </div>
      <div className="flex min-h-[180px] flex-1 items-center justify-center bg-[repeating-conic-gradient(hsl(var(--text-primary)/0.04)_0%_25%,transparent_0%_50%)] bg-[length:14px_14px] p-4">
        {src ? (
          <img
            src={src}
            alt={`${label}: ${blob ?? ''}`}
            className="max-h-[340px] max-w-full rounded-sm border border-border-subtle object-contain"
          />
        ) : (
          <div className="flex flex-col items-center gap-1.5 text-center text-xs text-text-muted">
            <ImageIcon className="h-5 w-5 opacity-60" strokeWidth={1.5} aria-hidden="true" />
            <span>{size === null ? 'Not present in this version' : 'Binary blob preview unavailable'}</span>
          </div>
        )}
      </div>
    </div>
  );
}

/**
 * Visual image comparison surface for binary/image files in Git Review.
 * Supports Side-by-side, Swipe slider, and Onion-skin opacity modes alongside
 * exact byte counts, blob IDs, and size delta.
 */
export function BinaryImageDiff({ file, base, head }: BinaryImageDiffProps) {
  const { root, round } = useReviewColumnContext();
  const [mode, setMode] = useState<ImageDiffMode>('side-by-side');
  const [swipePercent, setSwipePercent] = useState(50);
  const [opacityPercent, setOpacityPercent] = useState(50);

  const isSvg = file.path.toLowerCase().endsWith('.svg');
  const canReadWorktreeHead = head !== null && !isSvg && round.headKind === 'worktree' && root !== null;
  const worktreeHeadSrc = useWorktreeImageSrc(root, file.path, canReadWorktreeHead);

  const baseSrc = useMemo(() => (isSvg && base?.text ? svgImageUrl(base.text) : null), [base?.text, isSvg]);
  const headSrc = useMemo(
    () => (isSvg && head?.text ? svgImageUrl(head.text) : worktreeHeadSrc),
    [head?.text, isSvg, worktreeHeadSrc],
  );

  const hasBothVisuals = Boolean(baseSrc && headSrc);
  const delta = formatDelta(base?.size ?? null, head?.size ?? null);

  return (
    <div className="flex h-full min-h-0 flex-col bg-bg" data-testid="binary-image-diff">
      <div className="flex flex-wrap items-center justify-between gap-2 border-b border-border-subtle bg-surface/60 px-3 py-1.5">
        <div className="flex items-center gap-2 text-xs text-text-secondary">
          <span className="font-medium text-text-primary">Image diff</span>
          {delta && <span className="font-mono text-xxs text-text-muted tabular-nums">({delta})</span>}
        </div>
        <div
          role="tablist"
          aria-label="Image diff mode"
          className="inline-flex items-center gap-0.5 rounded-md bg-[hsl(var(--text-primary)/0.06)] p-0.5"
        >
          {(
            [
              { id: 'side-by-side', label: 'Side-by-side', Icon: Columns2 },
              { id: 'swipe', label: 'Swipe', Icon: SlidersHorizontal },
              { id: 'onion', label: 'Onion-skin', Icon: Layers },
            ] as const
          ).map(({ id, label, Icon }) => (
            <button
              key={id}
              type="button"
              role="tab"
              aria-selected={mode === id}
              onClick={() => setMode(id)}
              className={cn(
                'inline-flex h-6 items-center gap-1 rounded-[4px] px-2 text-xxs font-medium transition-colors duration-fast focus-visible:outline-hidden focus-visible:ring-1 focus-visible:ring-ring',
                mode === id ? 'bg-surface text-text-primary shadow-control' : 'text-text-secondary hover:text-text-primary',
              )}
            >
              <Icon className="h-3 w-3" aria-hidden="true" />
              <span>{label}</span>
            </button>
          ))}
        </div>
      </div>

      <div className="min-h-0 flex-1 overflow-auto p-4">
        {mode === 'side-by-side' && (
          <div className="grid grid-cols-1 gap-3 md:grid-cols-2">
            {base && <ImageSlot label="Old" src={baseSrc} size={base.size} blob={file.oldBlob} tone="base" />}
            {head && <ImageSlot label="New" src={headSrc} size={head.size} blob={file.newBlob} tone="head" />}
          </div>
        )}

        {mode === 'swipe' && (
          <div className="mx-auto flex max-w-3xl flex-col gap-3">
            <div className="relative flex min-h-[240px] items-center justify-center overflow-hidden rounded-md border border-border-subtle bg-[repeating-conic-gradient(hsl(var(--text-primary)/0.04)_0%_25%,transparent_0%_50%)] bg-[length:14px_14px] p-4">
              {hasBothVisuals ? (
                <div className="relative inline-block max-w-full">
                  <img
                    src={baseSrc!}
                    alt={`Old: ${file.path}`}
                    className="block max-h-[360px] max-w-full object-contain"
                  />
                  <div
                    className="pointer-events-none absolute inset-0 overflow-hidden"
                    style={{ clipPath: `inset(0 ${100 - swipePercent}% 0 0)` }}
                  >
                    <img
                      src={headSrc!}
                      alt={`New: ${file.path}`}
                      className="block h-full w-full object-contain"
                    />
                  </div>
                  <div
                    aria-hidden="true"
                    className="pointer-events-none absolute top-0 bottom-0 w-px bg-accent"
                    style={{ left: `${swipePercent}%` }}
                  />
                </div>
              ) : headSrc || baseSrc ? (
                <img
                  src={(headSrc ?? baseSrc)!}
                  alt={file.path}
                  className="max-h-[360px] max-w-full object-contain"
                />
              ) : (
                <p className="text-xs text-text-muted">Both image versions are required for swipe comparison.</p>
              )}
            </div>
            <label className="flex items-center gap-3 text-xs text-text-secondary">
              <span className="shrink-0 font-mono text-xxs text-danger-fg">Old</span>
              <input
                type="range"
                min={0}
                max={100}
                value={swipePercent}
                aria-label="Swipe split position"
                onChange={(event) => setSwipePercent(Number(event.target.value))}
                className="flex-1 accent-[hsl(var(--accent))]"
              />
              <span className="shrink-0 font-mono text-xxs text-success-fg">New ({swipePercent}%)</span>
            </label>
          </div>
        )}

        {mode === 'onion' && (
          <div className="mx-auto flex max-w-3xl flex-col gap-3">
            <div className="relative flex min-h-[240px] items-center justify-center overflow-hidden rounded-md border border-border-subtle bg-[repeating-conic-gradient(hsl(var(--text-primary)/0.04)_0%_25%,transparent_0%_50%)] bg-[length:14px_14px] p-4">
              {hasBothVisuals ? (
                <div className="relative inline-block max-w-full">
                  <img
                    src={baseSrc!}
                    alt={`Old: ${file.path}`}
                    className="block max-h-[360px] max-w-full object-contain"
                  />
                  <img
                    src={headSrc!}
                    alt={`New: ${file.path}`}
                    style={{ opacity: opacityPercent / 100 }}
                    className="pointer-events-none absolute inset-0 block h-full w-full object-contain"
                  />
                </div>
              ) : headSrc || baseSrc ? (
                <img
                  src={(headSrc ?? baseSrc)!}
                  alt={file.path}
                  style={{ opacity: opacityPercent / 100 }}
                  className="max-h-[360px] max-w-full object-contain"
                />
              ) : (
                <p className="text-xs text-text-muted">Image pixels unavailable for onion-skin overlay.</p>
              )}
            </div>
            <label className="flex items-center gap-3 text-xs text-text-secondary">
              <span className="shrink-0 font-mono text-xxs text-text-muted">Opacity</span>
              <input
                type="range"
                min={0}
                max={100}
                value={opacityPercent}
                aria-label="Onion-skin opacity"
                onChange={(event) => setOpacityPercent(Number(event.target.value))}
                className="flex-1 accent-[hsl(var(--accent))]"
              />
              <span className="w-10 shrink-0 text-right font-mono text-xxs tabular-nums text-text-primary">
                {opacityPercent}%
              </span>
            </label>
          </div>
        )}
      </div>
    </div>
  );
}
