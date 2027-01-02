import { highlightTree, tagHighlighter, tags as t } from '@lezer/highlight';

import { languageForFence, loadLanguage } from '@/lib/code/languages';

import { createWorkerClient } from './workerClient';

export interface HighlightTokenSpan {
  text: string;
  /** CSS class matching the shared `--code-*` syntax tokens, or undefined for plain text. */
  className?: string;
}

export interface SyntaxTokenizeRequest {
  code: string;
  language?: string | null;
}

export interface SyntaxTokenizeResponse {
  lines: HighlightTokenSpan[][];
  languageId: string | null;
}

/**
 * Shared Lezer tag -> CSS class mapper aligned with the `--code-*` token
 * palette in `src/lib/code/code.css` and `tiptap.css`.
 */
const lezerClassHighlighter = tagHighlighter([
  { tag: t.keyword, class: 'hljs-keyword' },
  { tag: [t.name, t.variableName], class: 'hljs-variable' },
  { tag: [t.propertyName, t.special(t.variableName)], class: 'hljs-property' },
  { tag: [t.function(t.variableName), t.function(t.propertyName), t.standard(t.variableName)], class: 'hljs-function' },
  { tag: [t.typeName, t.className, t.namespace], class: 'hljs-type' },
  { tag: t.tagName, class: 'hljs-tag' },
  { tag: [t.string, t.special(t.string), t.monospace], class: 'hljs-string' },
  { tag: [t.number, t.bool, t.null, t.atom, t.unit, t.color], class: 'hljs-number' },
  { tag: t.regexp, class: 'hljs-regexp' },
  { tag: [t.meta, t.macroName, t.special(t.name), t.processingInstruction], class: 'hljs-meta' },
  { tag: [t.comment, t.lineComment, t.blockComment, t.quote], class: 'hljs-comment' },
  { tag: [t.operator, t.punctuation, t.bracket, t.contentSeparator], class: 'hljs-punctuation' },
  { tag: t.heading, class: 'hljs-section' },
  { tag: t.inserted, class: 'hljs-addition' },
  { tag: t.deleted, class: 'hljs-deletion' },
]);

function pushMultilineSpan(
  lines: HighlightTokenSpan[][],
  text: string,
  className?: string,
): void {
  if (!text) return;
  let start = 0;
  let nl = text.indexOf('\n');
  while (nl !== -1) {
    const part = text.slice(start, nl);
    if (part) {
      lines[lines.length - 1]!.push(className ? { text: part, className } : { text: part });
    }
    lines.push([]);
    start = nl + 1;
    nl = text.indexOf('\n', start);
  }
  const rest = text.slice(start);
  if (rest) {
    lines[lines.length - 1]!.push(className ? { text: rest, className } : { text: rest });
  }
}

/**
 * Tokenizes `code` into per-line highlighted spans using the shared lazy
 * CodeMirror/Lezer grammar registry. Returns plain lines when no grammar
 * matches `language`.
 */
export async function tokenizeCode(request: SyntaxTokenizeRequest): Promise<SyntaxTokenizeResponse> {
  const { code, language } = request;
  const resolved = language ? languageForFence(language) : null;
  if (!resolved || !code) {
    const lines: HighlightTokenSpan[][] = [[]];
    pushMultilineSpan(lines, code);
    return { lines, languageId: resolved?.id ?? null };
  }

  const support = await loadLanguage(resolved);
  const tree = support.language.parser.parse(code);
  const lines: HighlightTokenSpan[][] = [[]];
  let cursor = 0;

  highlightTree(tree, lezerClassHighlighter, (from, to, classes) => {
    if (from > cursor) {
      pushMultilineSpan(lines, code.slice(cursor, from));
    }
    if (to > from) {
      pushMultilineSpan(lines, code.slice(from, to), classes || undefined);
    }
    cursor = to;
  });

  if (cursor < code.length) {
    pushMultilineSpan(lines, code.slice(cursor));
  }

  return { lines, languageId: resolved.id };
}

const syntaxWorkerClient = createWorkerClient<SyntaxTokenizeRequest, SyntaxTokenizeResponse>({
  createWorker: () => new Worker(new URL('./syntaxTokenize.worker.ts', import.meta.url), { type: 'module' }),
  fallback: tokenizeCode,
});

/**
 * Tokenizes code off the main thread in a dedicated Web Worker with lazy
 * Lezer grammars, degrading gracefully to main-thread async tokenization when
 * `Worker` is unavailable.
 */
export function tokenizeCodeOffThread(
  request: SyntaxTokenizeRequest,
  signal?: AbortSignal,
): Promise<SyntaxTokenizeResponse> {
  return syntaxWorkerClient.call(request, signal);
}

export function terminateSyntaxWorker(): void {
  syntaxWorkerClient.terminate();
}
