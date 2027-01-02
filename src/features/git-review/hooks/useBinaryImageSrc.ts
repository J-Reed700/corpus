import { useQuery } from '@tanstack/react-query';

import { useApi } from '@/contexts/ApiContext';

const IMAGE_EXTENSIONS: Readonly<Record<string, string>> = {
  png: 'image/png',
  jpg: 'image/jpeg',
  jpeg: 'image/jpeg',
  gif: 'image/gif',
  webp: 'image/webp',
  avif: 'image/avif',
  bmp: 'image/bmp',
  ico: 'image/x-icon',
  svg: 'image/svg+xml',
};

const BASE64_CHUNK_BYTES = 0x8000;

export function isImagePath(path: string): boolean {
  const dot = path.lastIndexOf('.');
  if (dot < 0) return false;
  return path.slice(dot + 1).toLowerCase() in IMAGE_EXTENSIONS;
}

function mimeForPath(path: string): string {
  const dot = path.lastIndexOf('.');
  const ext = dot >= 0 ? path.slice(dot + 1).toLowerCase() : '';
  return IMAGE_EXTENSIONS[ext] ?? 'application/octet-stream';
}

function bytesToBase64(bytes: Uint8Array): string {
  const chunks: string[] = [];
  for (let offset = 0; offset < bytes.length; offset += BASE64_CHUNK_BYTES) {
    chunks.push(String.fromCharCode(...bytes.subarray(offset, offset + BASE64_CHUNK_BYTES)));
  }
  return btoa(chunks.join(''));
}

/**
 * Loads raw image bytes from the working tree when a binary image is inspected
 * inside a local worktree review, returning a data URL for visual comparison.
 */
export function useWorktreeImageSrc(root: string | null, path: string, enabled: boolean): string | null {
  const api = useApi();
  const query = useQuery({
    queryKey: ['git-review', 'binary-image', root, path] as const,
    queryFn: async () => {
      if (!root) return null;
      const result = await api.explorerReadFileBytes(root, path);
      if (!result.ok) return null;
      return `data:${mimeForPath(path)};base64,${bytesToBase64(result.data)}`;
    },
    enabled: enabled && Boolean(root),
    retry: false,
    staleTime: 30_000,
  });
  return query.data ?? null;
}
