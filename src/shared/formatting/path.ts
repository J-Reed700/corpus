/** Return the trailing filename segment for POSIX or Windows paths, falling back to the input. */
export function basename(path: string): string {
  const parts = path.split(/[\\/]/);
  return parts[parts.length - 1] || path;
}
