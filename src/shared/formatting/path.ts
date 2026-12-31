/** Return the trailing path segment for POSIX or Windows paths, falling back to the input. */
export function basename(path: string): string {
  const trimmed = path.replace(/[\\/]+$/, '');
  if (!trimmed) return path;
  const parts = trimmed.split(/[\\/]/);
  return parts[parts.length - 1] || path;
}
