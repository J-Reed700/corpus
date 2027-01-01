import { type FC, useCallback, useEffect, useRef, useState } from 'react';

import { useApi } from '@/contexts/ApiContext';
import {
  hasTauriAssetProtocol,
  isScopedAssetPath,
  readSourceBytes,
} from '@/features/reading/hooks/readSourceFile';
import { sanitizeSvg } from '@/shared/sanitize/sanitize';
import type { CorpusSourceRef } from '@/types/domain/corpus';
import { assetUrl } from '@/utils/files/assetUrl';
import { isRemoteFileSource, resolveLocalPathFromViewerSource } from '@/utils/files/fileSources';

interface ImageViewerProps {
  filePath: string;
  corpusRef?: CorpusSourceRef;
  mimeType?: string;
}

function sanitizeSvgToObjectUrl(svgText: string): string {
  const clean = sanitizeSvg(svgText);
  const blob = new Blob([clean], { type: 'image/svg+xml' });
  return URL.createObjectURL(blob);
}

export const ImageViewer: FC<ImageViewerProps> = ({ filePath, corpusRef, mimeType }) => {
  const api = useApi();
  const [safeSrc, setSafeSrc] = useState<string>('');
  const [usingAssetSrc, setUsingAssetSrc] = useState(false);
  const [isLoading, setIsLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const loadIdRef = useRef(0);
  const ownedObjectUrlRef = useRef<string | null>(null);

  const isSVG = filePath.toLowerCase().endsWith('.svg') || mimeType === 'image/svg+xml';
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
          setError(result.error || (isSVG ? 'Failed to load SVG' : 'Failed to load image'));
          setIsLoading(false);
          return;
        }
        const bytes = result.data;
        const url = isSVG
          ? sanitizeSvgToObjectUrl(new TextDecoder().decode(bytes))
          : URL.createObjectURL(
              new Blob(
                [bytes.buffer.slice(bytes.byteOffset, bytes.byteOffset + bytes.byteLength) as ArrayBuffer],
                { type: mimeType || 'application/octet-stream' },
              ),
            );
        if (loadIdRef.current !== loadId) {
          URL.revokeObjectURL(url);
          return;
        }
        revokeOwnedObjectUrl();
        ownedObjectUrlRef.current = url;
        setUsingAssetSrc(false);
        setSafeSrc(url);
        setIsLoading(false);
      } catch (err) {
        if (loadIdRef.current !== loadId) return;
        console.error('[ImageViewer] Image byte load failed:', err);
        setError(isSVG ? 'Failed to load SVG' : 'Failed to load image');
        setIsLoading(false);
      }
    },
    [api, filePath, isSVG, mimeType, revokeOwnedObjectUrl],
  );

  useEffect(() => {
    const abortController = new AbortController();
    loadIdRef.current += 1;
    const loadId = loadIdRef.current;

    revokeOwnedObjectUrl();
    setError(null);
    setUsingAssetSrc(false);

    if (corpusSourceId && corpusEntryPath) {
      setIsLoading(true);
      setSafeSrc('');
      void loadFromBytes(filePath, loadId, { sourceId: corpusSourceId, entryPath: corpusEntryPath });
    } else if (isRemoteFileSource(filePath)) {
      if (!isSVG) {
        setSafeSrc(filePath);
        setIsLoading(false);
      } else {
        setIsLoading(true);
        setSafeSrc('');
        fetch(filePath, { signal: abortController.signal })
          .then((response) => {
            if ('ok' in response && !response.ok) {
              throw new Error(`HTTP ${response.status}`);
            }
            return response.text();
          })
          .then((svgText) => sanitizeSvgToObjectUrl(svgText))
          .then((url) => {
            if (loadIdRef.current !== loadId) {
              URL.revokeObjectURL(url);
              return;
            }
            revokeOwnedObjectUrl();
            ownedObjectUrlRef.current = url;
            setSafeSrc(url);
            setIsLoading(false);
          })
          .catch((err) => {
            if (loadIdRef.current !== loadId || abortController.signal.aborted) return;
            console.error('[ImageViewer] SVG sanitization failed:', err);
            setError('Failed to load SVG');
            setIsLoading(false);
          });
      }
    } else {
      const resolvedPath = resolveLocalPathFromViewerSource(filePath);
      const canUseAsset = hasTauriAssetProtocol() && isScopedAssetPath(resolvedPath);
      if (!canUseAsset) {
        setIsLoading(true);
        setSafeSrc('');
        void loadFromBytes(resolvedPath, loadId);
      } else if (!isSVG) {
        // Non-SVG images inside assetProtocol scope can load directly, with IPC
        // fallback in `onError` if the asset protocol rejects the path.
        setUsingAssetSrc(true);
        setSafeSrc(assetUrl(resolvedPath));
        setIsLoading(false);
      } else {
        // SVG requires sanitization
        setIsLoading(true);
        setSafeSrc('');
        fetch(assetUrl(resolvedPath), { signal: abortController.signal })
          .then((response) => {
            if ('ok' in response && !response.ok) {
              throw new Error(`HTTP ${response.status}`);
            }
            return response.text();
          })
          .then((svgText) => sanitizeSvgToObjectUrl(svgText))
          .then((url) => {
            if (loadIdRef.current !== loadId) {
              URL.revokeObjectURL(url);
              return;
            }
            revokeOwnedObjectUrl();
            ownedObjectUrlRef.current = url;
            setSafeSrc(url);
            setIsLoading(false);
          })
          .catch((err) => {
            if (loadIdRef.current !== loadId || abortController.signal.aborted) return;
            console.warn('[ImageViewer] Asset SVG fetch failed, falling back to IPC:', err);
            void loadFromBytes(resolvedPath, loadId, undefined, true);
          });
      }
    }

    return () => {
      loadIdRef.current += 1;
      abortController.abort();
      revokeOwnedObjectUrl();
    };
  }, [corpusEntryPath, corpusSourceId, filePath, isSVG, loadFromBytes, revokeOwnedObjectUrl]);

  const handleImageError = useCallback(() => {
    if (usingAssetSrc) {
      setUsingAssetSrc(false);
      setIsLoading(true);
      void loadFromBytes(
        resolveLocalPathFromViewerSource(filePath),
        loadIdRef.current,
        undefined,
        true,
      );
      return;
    }
    setError('Failed to load image');
  }, [filePath, loadFromBytes, usingAssetSrc]);

  if (isLoading) {
    return (
      <div className="flex items-center justify-center p-8">
        <div className="h-8 w-8 animate-spin rounded-full border-b-2 border-accent" />
        <span className="ml-2.5 text-sm text-text-secondary">Loading image...</span>
      </div>
    );
  }

  if (error) {
    return (
      <div className="flex items-center justify-center p-8">
        <p className="text-[hsl(var(--danger-fg))]">{error}</p>
      </div>
    );
  }

  return (
    <div className="flex justify-center items-center p-4">
      <img
        src={safeSrc}
        alt="Preview"
        className="max-w-full max-h-[60vh] object-contain rounded-lg"
        onError={handleImageError}
      />
    </div>
  );
};
