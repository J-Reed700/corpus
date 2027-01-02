const CRLF_REGEX = /\r\n?/g;
const ZERO_WIDTH_REGEX = /[\u200B-\u200D\uFEFF]/g;
const NBSP_REGEX = /\u00A0/g;
const TRAILING_WS_REGEX = /[ \t]+$/;
const MULTI_NEWLINE_REGEX = /\n{3,}/g;
const BULLET_MARKER_REGEX = /^(\s{0,3})[•◦▪●○■□▸▹►‣⁃∙·]\s+/u;
const DASH_MARKER_REGEX = /^(\s{0,3})[–—−]\s+/u;
const PAREN_NUMBERED_LIST_REGEX = /^(\s*)(\d+)[)\uFF09]\s*/u;
const CODE_FENCE_REGEX = /^\s*```/;

/** Whether this line opens or closes a ``` fence, for the line-by-line walks below. */
function togglesFence(line: string): boolean {
  return CODE_FENCE_REGEX.test(line);
}

/**
 * True when the text ends inside a ``` fence that has not been closed yet.
 *
 * A streaming answer is cut at an arbitrary point, and markdown runs an
 * unclosed fence to the end of the document, so the viewer holds back
 * anything that would treat that last code block as finished (a diagram).
 */
export function hasUnclosedFence(content: string): boolean {
  if (!content.includes('```')) return false;
  let inCodeFence = false;
  let start = 0;
  const len = content.length;
  while (start <= len) {
    const nl = content.indexOf('\n', start);
    const end = nl === -1 ? len : nl;
    if (end - start >= 3 && togglesFence(content.slice(start, end))) {
      inCodeFence = !inCodeFence;
    }
    if (nl === -1) break;
    start = nl + 1;
  }
  return inCodeFence;
}

/**
 * Normalize assistant markdown into a stable, parser-friendly format.
 *
 * This standardizes common LLM formatting variants (unicode bullets, dash bullets,
 * and parenthesized numbered lists) before rendering.
 */
export function normalizeAssistantMarkdown(content: string): string {
  if (!content) return content;

  let normalized = content;
  if (normalized.includes('\r')) normalized = normalized.replace(CRLF_REGEX, '\n');
  if (ZERO_WIDTH_REGEX.test(normalized)) {
    ZERO_WIDTH_REGEX.lastIndex = 0;
    normalized = normalized.replace(ZERO_WIDTH_REGEX, '');
  }
  if (normalized.includes('\u00A0')) normalized = normalized.replace(NBSP_REGEX, ' ');

  const lines = normalized.split('\n');
  let inCodeFence = false;

  for (let i = 0; i < lines.length; i += 1) {
    let line = lines[i]!;
    if (line.length > 0) {
      const last = line.charCodeAt(line.length - 1);
      if (last === 32 || last === 9) {
        line = line.replace(TRAILING_WS_REGEX, '');
      }
    }

    if (line.length >= 3 && togglesFence(line)) {
      inCodeFence = !inCodeFence;
      lines[i] = line;
      continue;
    }

    if (inCodeFence) {
      lines[i] = line;
      continue;
    }

    lines[i] = line
      .replace(BULLET_MARKER_REGEX, '$1- ')
      .replace(DASH_MARKER_REGEX, '$1- ')
      .replace(PAREN_NUMBERED_LIST_REGEX, '$1$2. ');
  }

  return lines
    .join('\n')
    .replace(MULTI_NEWLINE_REGEX, '\n\n')
    .trimEnd();
}
