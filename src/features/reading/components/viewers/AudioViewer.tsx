/**
 * AudioViewer
 *
 * Plays an indexed recording and lists the transcript passages a citation
 * pointed at. Clicking a row moves the playhead; opening from a citation starts
 * at the cited moment.
 */

import { type FC, useCallback, useEffect, useRef, useState } from 'react';

import { useVirtualizer } from '@tanstack/react-virtual';

import { useApi } from '@/contexts/ApiContext';
import {
  hasTauriAssetProtocol,
  isScopedAssetPath,
  readSourceBytes,
} from '@/features/reading/hooks/readSourceFile';
import { cn } from '@/lib/dom/utils';
import type { CorpusSourceRef } from '@/types/domain/corpus';
import { assetUrl } from '@/utils/files/assetUrl';
import { isRemoteFileSource, resolveLocalPathFromViewerSource } from '@/utils/files/fileSources';
import { createObserveElementRect } from '@/utils/ui/virtualizerRect';

/** One transcript passage, positioned in the recording. */
export interface AudioSegment {
  startMs: number;
  endMs: number;
  text: string;
  chunkId?: string;
}

interface AudioViewerProps {
  filePath: string;
  corpusRef?: CorpusSourceRef;
  mimeType?: string;
  segments?: AudioSegment[];
  seekToMs?: number;
}

/** How often the playhead updates the highlighted row (4 Hz). */
const HIGHLIGHT_INTERVAL_MS = 250;
const OBSERVE_TRANSCRIPT_RECT = createObserveElementRect({ width: 480, height: 600 });

/** `"12:40"` or `"1:02:40"`. Mirrors the backend's `format_timestamp`. */
export function formatTimestamp(ms: number): string {
  const totalSeconds = Math.max(0, Math.floor(ms / 1000));
  const seconds = totalSeconds % 60;
  const minutes = Math.floor(totalSeconds / 60) % 60;
  const hours = Math.floor(totalSeconds / 3600);

  const paddedSeconds = String(seconds).padStart(2, '0');
  if (hours > 0) {
    return `${hours}:${String(minutes).padStart(2, '0')}:${paddedSeconds}`;
  }
  return `${minutes}:${paddedSeconds}`;
}

function parseClock(clock: string): number | undefined {
  const parts = clock.split(':');
  if (parts.length < 2 || parts.length > 3) return undefined;

  let total = 0;
  for (const part of parts) {
    if (!/^\d+$/.test(part)) return undefined;
    total = total * 60 + Number(part);
  }
  return total * 1000;
}

/** `"12:40"` or `"1:02:40"` → 760000. Accepts the `"mm:ss–mm:ss"` section. */
export function parseSectionStartMs(section?: string): number | undefined {
  if (!section) return undefined;
  const [start] = section.split('–');
  return start ? parseClock(start.trim()) : undefined;
}

/** The end of a `"mm:ss–mm:ss"` section, when it has one. */
export function parseSectionEndMs(section?: string): number | undefined {
  if (!section) return undefined;
  const parts = section.split('–');
  return parts.length > 1 ? parseClock((parts[1] ?? '').trim()) : undefined;
}

/**
 * Build AudioViewer props from a citation source: the cited chunk excerpts
 * become the segment list (each carries its own `section`), and the top-level
 * `section` sets the seek.
 */
export function audioViewerPropsFromSource(source: {
  section?: string;
  content?: string;
  chunkExcerpts?: Array<{ chunkId: string; excerpt: string; section?: string }>;
}): { segments?: AudioSegment[]; seekToMs?: number } {
  const seekToMs = parseSectionStartMs(source.section);

  const fromExcerpts: AudioSegment[] = [];
  for (const excerpt of source.chunkExcerpts ?? []) {
    const startMs = parseSectionStartMs(excerpt.section);
    if (startMs === undefined) continue;
    fromExcerpts.push({
      startMs,
      endMs: parseSectionEndMs(excerpt.section) ?? startMs + 1,
      text: excerpt.excerpt,
      chunkId: excerpt.chunkId,
    });
  }
  fromExcerpts.sort((a, b) => a.startMs - b.startMs);

  if (fromExcerpts.length > 0) {
    return { segments: fromExcerpts, seekToMs };
  }

  if (seekToMs !== undefined && source.content) {
    return {
      segments: [
        {
          startMs: seekToMs,
          endMs: parseSectionEndMs(source.section) ?? seekToMs + 1,
          text: source.content,
        },
      ],
      seekToMs,
    };
  }

  return { seekToMs };
}

export const AudioViewer: FC<AudioViewerProps> = ({ filePath, corpusRef, mimeType, segments, seekToMs }) => {
  const api = useApi();
  const audioRef = useRef<HTMLAudioElement>(null);
  const transcriptScrollRef = useRef<HTMLDivElement>(null);
  const lastHighlightAt = useRef(0);
  const loadIdRef = useRef(0);
  const ownedObjectUrlRef = useRef<string | null>(null);
  const [currentMs, setCurrentMs] = useState(0);
  const [failed, setFailed] = useState(false);
  const [audioSrc, setAudioSrc] = useState<string | undefined>(undefined);
  const [usingAssetSrc, setUsingAssetSrc] = useState(false);
  const corpusSourceId = corpusRef?.sourceId;
  const corpusEntryPath = corpusRef?.entryPath;

  const revokeOwnedObjectUrl = useCallback(() => {
    if (ownedObjectUrlRef.current) {
      URL.revokeObjectURL(ownedObjectUrlRef.current);
      ownedObjectUrlRef.current = null;
    }
  }, []);

  const loadFromBytes = useCallback(
    async (
      resolvedPath: string,
      loadId: number,
      activeCorpusRef?: CorpusSourceRef,
      preferIpc = false,
    ) => {
      try {
        const result = activeCorpusRef
          ? await readSourceBytes(filePath, api, activeCorpusRef)
          : preferIpc
            ? await api.readFileBytes(resolvedPath)
            : await readSourceBytes(resolvedPath, api);
        if (loadIdRef.current !== loadId) return;
        if (!result.ok) {
          setFailed(true);
          return;
        }
        const bytes = result.data;
        const url = URL.createObjectURL(
          new Blob(
            [bytes.buffer.slice(bytes.byteOffset, bytes.byteOffset + bytes.byteLength) as ArrayBuffer],
            { type: mimeType || 'audio/mpeg' },
          ),
        );
        if (loadIdRef.current !== loadId) {
          URL.revokeObjectURL(url);
          return;
        }
        revokeOwnedObjectUrl();
        ownedObjectUrlRef.current = url;
        setUsingAssetSrc(false);
        setAudioSrc(url);
      } catch {
        if (loadIdRef.current === loadId) setFailed(true);
      }
    },
    [api, filePath, mimeType, revokeOwnedObjectUrl],
  );

  // The modal keeps one AudioViewer mounted and swaps `filePath` as the reader
  // travels citations, so a failure on one recording must not stick to the next.
  useEffect(() => {
    loadIdRef.current += 1;
    const loadId = loadIdRef.current;

    revokeOwnedObjectUrl();
    setFailed(false);
    setUsingAssetSrc(false);

    if (corpusSourceId && corpusEntryPath) {
      setAudioSrc(undefined);
      void loadFromBytes(filePath, loadId, { sourceId: corpusSourceId, entryPath: corpusEntryPath });
    } else if (isRemoteFileSource(filePath)) {
      setAudioSrc(filePath);
    } else {
      const resolvedPath = resolveLocalPathFromViewerSource(filePath);
      if (hasTauriAssetProtocol() && isScopedAssetPath(resolvedPath)) {
        setUsingAssetSrc(true);
        setAudioSrc(assetUrl(resolvedPath));
      } else {
        setAudioSrc(undefined);
        void loadFromBytes(resolvedPath, loadId);
      }
    }

    return () => {
      loadIdRef.current += 1;
      revokeOwnedObjectUrl();
    };
  }, [corpusEntryPath, corpusSourceId, filePath, loadFromBytes, revokeOwnedObjectUrl]);

  const handleAudioError = useCallback(() => {
    if (usingAssetSrc) {
      setUsingAssetSrc(false);
      void loadFromBytes(
        resolveLocalPathFromViewerSource(filePath),
        loadIdRef.current,
        undefined,
        true,
      );
      return;
    }
    setFailed(true);
  }, [filePath, loadFromBytes, usingAssetSrc]);

  useEffect(() => {
    const audio = audioRef.current;
    if (!audio || seekToMs === undefined) return;

    const seek = () => {
      audio.currentTime = seekToMs / 1000;
    };

    if (audio.readyState > 0) seek();
    audio.addEventListener('loadedmetadata', seek);
    return () => audio.removeEventListener('loadedmetadata', seek);
  }, [seekToMs, filePath, audioSrc]);

  const handleTimeUpdate = useCallback(() => {
    const now = Date.now();
    if (now - lastHighlightAt.current < HIGHLIGHT_INTERVAL_MS) return;
    lastHighlightAt.current = now;
    setCurrentMs((audioRef.current?.currentTime ?? 0) * 1000);
  }, []);

  const seekTo = useCallback((ms: number) => {
    const audio = audioRef.current;
    if (!audio) return;
    audio.currentTime = ms / 1000;
    setCurrentMs(ms);
  }, []);

  const segmentList = segments ?? [];
  const hasSegments = segmentList.length > 0;
  const segmentVirtualizer = useVirtualizer({
    count: segmentList.length,
    getScrollElement: () => transcriptScrollRef.current,
    estimateSize: () => 56,
    getItemKey: (index) => {
      const segment = segmentList[index];
      return segment ? (segment.chunkId ?? `${segment.startMs}-${segment.endMs}-${index}`) : index;
    },
    initialRect: { width: 480, height: 600 },
    observeElementRect: OBSERVE_TRANSCRIPT_RECT,
    overscan: 6,
    useAnimationFrameWithResizeObserver: true,
  });

  return (
    <div className="flex h-full min-h-0 flex-col gap-4 p-4">
      <audio
        ref={audioRef}
        controls
        preload="metadata"
        src={audioSrc}
        className="w-full shrink-0"
        aria-label="Recording playback"
        onTimeUpdate={handleTimeUpdate}
        onError={handleAudioError}
      />

      {failed && (
        <p className="text-sm text-danger-fg">Couldn&apos;t play this audio file.</p>
      )}

      {!hasSegments && seekToMs !== undefined && (
        <p className="text-sm text-text-muted">Cited at {formatTimestamp(seekToMs)}</p>
      )}

      {hasSegments && (
        <div className="flex min-h-0 flex-1 flex-col gap-2">
          <h3 className="shrink-0 text-sm font-medium text-text-primary">Transcript</h3>
          <div
            ref={transcriptScrollRef}
            className="min-h-0 flex-1 overflow-y-auto border-t border-border-subtle"
          >
            <ul
              style={{
                height: `${segmentVirtualizer.getTotalSize()}px`,
                position: 'relative',
                width: '100%',
              }}
            >
              {segmentVirtualizer.getVirtualItems().map((virtualRow) => {
                const segment = segmentList[virtualRow.index];
                if (!segment) return null;
                const isPlaying = currentMs >= segment.startMs && currentMs < segment.endMs;
                const isCited =
                  seekToMs !== undefined &&
                  seekToMs >= segment.startMs &&
                  seekToMs < Math.max(segment.endMs, segment.startMs + 1);

                return (
                  <li
                    key={virtualRow.key}
                    data-index={virtualRow.index}
                    ref={segmentVirtualizer.measureElement}
                    className="border-b border-border-subtle"
                    style={{
                      position: 'absolute',
                      top: 0,
                      left: 0,
                      width: '100%',
                      transform: `translateY(${virtualRow.start}px)`,
                    }}
                  >
                    <button
                      type="button"
                      onClick={() => seekTo(segment.startMs)}
                      title={segment.text}
                      className={cn(
                        'flex w-full items-start gap-3 px-2 py-2 text-left transition-colors duration-fast hover:bg-surface-raised',
                        isPlaying && 'bg-surface-raised'
                      )}
                    >
                      <span
                        className={cn(
                          'shrink-0 font-mono text-xs tabular-nums text-text-tertiary',
                          isCited && 'text-accent'
                        )}
                      >
                        {formatTimestamp(segment.startMs)}
                      </span>
                      <span className="line-clamp-2 text-sm text-text-secondary">{segment.text}</span>
                    </button>
                  </li>
                );
              })}
            </ul>
          </div>
        </div>
      )}
    </div>
  );
};
