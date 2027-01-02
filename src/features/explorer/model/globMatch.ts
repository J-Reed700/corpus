/**
 * Lightweight path glob matcher supporting `*`, `**`, `?`, and plain directory
 * prefixes (e.g. `src/`, `*.test.ts`, `src/**\/*.tsx`) for Explorer search filters.
 */
function globToRegExp(raw: string): RegExp {
  const pattern = raw.trim().replace(/^\/+/, '');
  let normalized = pattern;
  // A bare directory prefix like `src/` matches everything under it.
  if (normalized.endsWith('/')) normalized = `${normalized}**`;
  // A filename pattern without `/` (e.g. `*.ts`) matches at any depth.
  if (!normalized.includes('/')) normalized = `**/${normalized}`;

  let regex = '^';
  for (let i = 0; i < normalized.length; i += 1) {
    const ch = normalized[i]!;
    if (ch === '*') {
      if (normalized[i + 1] === '*') {
        if (normalized[i + 2] === '/') {
          regex += '(?:.*/)?';
          i += 2;
        } else {
          regex += '.*';
          i += 1;
        }
      } else {
        regex += '[^/]*';
      }
    } else if (ch === '?') {
      regex += '[^/]';
    } else if ('\\^$.|+()[]{}'.includes(ch)) {
      regex += `\\${ch}`;
    } else {
      regex += ch;
    }
  }
  regex += '$';
  return new RegExp(regex, 'i');
}

export function matchesGlob(path: string, glob: string): boolean {
  const cleaned = glob.trim();
  if (!cleaned) return true;
  const normalizedPath = path.replace(/\\/g, '/').replace(/^\/+/, '');
  return globToRegExp(cleaned).test(normalizedPath);
}

/**
 * Returns `true` when `path` satisfies all include globs (if any) and none of
 * the exclude globs.
 */
export function matchesGlobFilters(
  path: string,
  includeGlobs: readonly string[],
  excludeGlobs: readonly string[],
): boolean {
  if (includeGlobs.length > 0 && !includeGlobs.some((glob) => matchesGlob(path, glob))) {
    return false;
  }
  if (excludeGlobs.length > 0 && excludeGlobs.some((glob) => matchesGlob(path, glob))) {
    return false;
  }
  return true;
}

/**
 * Extracts a safe static directory prefix from include globs when all include
 * globs share one non-wildcard leading directory (for narrowing backend scans).
 */
export function commonIncludePrefix(includeGlobs: readonly string[]): string | null {
  if (includeGlobs.length !== 1) return null;
  const pattern = includeGlobs[0]?.trim().replace(/^\/+/, '') ?? '';
  if (!pattern || /[*?[\]{}]/.test(pattern.split('/')[0] ?? '')) return null;
  const wildcardAt = pattern.search(/[*?[\]{}]/);
  if (wildcardAt < 0) return pattern.replace(/\/+$/, '') || null;
  const beforeWildcard = pattern.slice(0, wildcardAt);
  const lastSlash = beforeWildcard.lastIndexOf('/');
  return lastSlash > 0 ? beforeWildcard.slice(0, lastSlash) : null;
}
