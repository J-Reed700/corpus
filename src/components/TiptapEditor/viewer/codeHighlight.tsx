import { memo, useEffect, useMemo, useRef, useState, type ReactNode } from 'react';

import { highlightTree, tagHighlighter, tags as t } from '@lezer/highlight';

import '@/lib/code/code.css';
import { languageForFence, loadedLanguage, loadLanguage } from '@/lib/code/languages';
import { useArtifactStore } from '@/shared/artifacts/artifactStore';
import { toast } from '@/stores/toastStore';
import { copyText } from '@/utils/ui/clipboard';

import { MermaidFigure } from '../mermaid/MermaidFigure';

import type { LanguageSupport } from '@codemirror/language';

/**
 * Shared Lezer tag highlighter mapping grammar tags onto semantic CSS classes
 * styled by `--code-*` tokens (matching CodeMirror views with zero highlight.js
 * or lowlight bundles).
 */
export const markdownCodeHighlighter = tagHighlighter([
  { tag: t.keyword, class: 'code-tok-keyword' },
  { tag: [t.name, t.variableName], class: 'code-tok-identifier' },
  { tag: [t.propertyName, t.special(t.variableName)], class: 'code-tok-property' },
  { tag: [t.function(t.variableName), t.function(t.propertyName), t.standard(t.variableName)], class: 'code-tok-function' },
  { tag: [t.typeName, t.className, t.namespace], class: 'code-tok-type' },
  { tag: t.tagName, class: 'code-tok-tag' },
  { tag: [t.string, t.special(t.string), t.monospace], class: 'code-tok-string' },
  { tag: [t.number, t.bool, t.null, t.atom, t.unit, t.color], class: 'code-tok-number' },
  { tag: t.regexp, class: 'code-tok-regexp' },
  { tag: t.escape, class: 'code-tok-escape' },
  { tag: [t.meta, t.macroName, t.special(t.name)], class: 'code-tok-meta' },
  { tag: [t.comment, t.lineComment, t.blockComment], class: 'code-tok-comment' },
  { tag: [t.operator, t.punctuation, t.bracket, t.contentSeparator], class: 'code-tok-punctuation' },
  { tag: t.heading, class: 'code-tok-heading' },
  { tag: t.quote, class: 'code-tok-quote' },
  { tag: t.emphasis, class: 'code-tok-emphasis' },
  { tag: t.strong, class: 'code-tok-strong' },
  { tag: t.strikethrough, class: 'code-tok-strikethrough' },
  { tag: t.link, class: 'code-tok-link' },
  { tag: t.url, class: 'code-tok-url' },
  { tag: t.processingInstruction, class: 'code-tok-meta' },
  { tag: t.inserted, class: 'code-tok-inserted' },
  { tag: t.deleted, class: 'code-tok-deleted' },
  { tag: t.changed, class: 'code-tok-changed' },
  { tag: t.invalid, class: 'code-tok-invalid' },
]);

function renderHighlightedSpans(code: string, support: LanguageSupport): ReactNode[] {
  const tree = support.language.parser.parse(code);
  const nodes: ReactNode[] = [];
  let cursor = 0;

  highlightTree(tree, markdownCodeHighlighter, (from, to, classes) => {
    if (from > cursor) {
      nodes.push(code.slice(cursor, from));
    }
    if (to > from) {
      nodes.push(
        <span key={from} className={classes}>
          {code.slice(from, to)}
        </span>,
      );
    }
    cursor = Math.max(cursor, to);
  });

  if (cursor < code.length) {
    nodes.push(code.slice(cursor));
  }
  return nodes;
}

export const HighlightedCode = memo(({ code, language }: { code: string; language: string | null }) => {
  const resolved = useMemo(() => (language ? languageForFence(language) : null), [language]);
  const [loaded, setLoaded] = useState<{ id: string; support: LanguageSupport } | null>(() => {
    if (!resolved) return null;
    const ready = loadedLanguage(resolved);
    return ready ? { id: resolved.id, support: ready } : null;
  });

  useEffect(() => {
    if (!resolved) return;
    const ready = loadedLanguage(resolved);
    if (ready) {
      setLoaded((prev) => (prev?.id === resolved.id && prev.support === ready ? prev : { id: resolved.id, support: ready }));
      return;
    }
    let active = true;
    void loadLanguage(resolved).then(
      (support) => {
        if (active) setLoaded({ id: resolved.id, support });
      },
      () => {
        // Grammar load failed; leave plain text in place.
      },
    );
    return () => {
      active = false;
    };
  }, [resolved]);

  const activeSupport = resolved && loaded?.id === resolved.id
    ? loaded.support
    : resolved
      ? loadedLanguage(resolved)
      : undefined;

  const content = useMemo(
    () => (activeSupport && code.length > 0 ? renderHighlightedSpans(code, activeSupport) : code),
    [activeSupport, code],
  );

  return <>{content}</>;
});

HighlightedCode.displayName = 'HighlightedCode';

export interface MarkdownCodeBlockProps {
  code: string;
  language: string | null;
  sourceLines?: string;
  diagrams: boolean;
  streamingSuspended: boolean;
}

/**
 * Pure-React fenced code block for read-only Markdown views:
 * - Closed `mermaid` fences (when `diagrams` is enabled) render via `MermaidFigure`.
 * - Open streaming `mermaid` fences stay as `<pre data-streaming="true"><code>` until closed.
 * - All other code blocks render the framed header bar (language pill, Wrap, Pane, Copy)
 *   and lazily highlight syntax using `@lezer/highlight` + `src/lib/code/languages.ts`.
 */
export const MarkdownCodeBlock = memo(({
  code,
  language,
  sourceLines,
  diagrams,
  streamingSuspended,
}: MarkdownCodeBlockProps) => {
  const [wrapped, setWrapped] = useState(false);
  const [copied, setCopied] = useState(false);
  const copyTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);
  const paneBtnRef = useRef<HTMLButtonElement | null>(null);

  useEffect(() => {
    const syncPaneButton = (paneCount: number) => {
      if (paneBtnRef.current) {
        paneBtnRef.current.hidden = paneCount === 0;
      }
    };
    syncPaneButton(useArtifactStore.getState().paneCount);
    return useArtifactStore.subscribe((state) => {
      syncPaneButton(state.paneCount);
    });
  }, []);

  useEffect(() => () => {
    if (copyTimerRef.current !== null) {
      clearTimeout(copyTimerRef.current);
      copyTimerRef.current = null;
    }
  }, []);

  const normalizedLanguage = language?.trim() || null;

  if (normalizedLanguage === 'mermaid' && diagrams) {
    if (streamingSuspended) {
      return (
        <pre data-streaming="true" data-source-lines={sourceLines}>
          <code className="language-mermaid">{code}</code>
        </pre>
      );
    }
    return (
      <figure className="diagram-figure" data-source-lines={sourceLines}>
        <MermaidFigure source={code}>
          <code className="language-mermaid">{code}</code>
        </MermaidFigure>
      </figure>
    );
  }

  const handleCopy = () => {
    void copyText(code).then((ok) => {
      if (!ok) {
        toast.error("Couldn't copy the code");
        return;
      }
      setCopied(true);
      if (copyTimerRef.current !== null) clearTimeout(copyTimerRef.current);
      copyTimerRef.current = setTimeout(() => {
        setCopied(false);
        copyTimerRef.current = null;
      }, 1600);
    });
  };

  return (
    <div
      className="code-block-frame"
      data-language={normalizedLanguage ?? undefined}
      data-wrap={wrapped ? 'true' : undefined}
    >
      <div className="code-block-header">
        <span className="code-block-lang">{normalizedLanguage ?? 'text'}</span>
        <div className="code-block-actions">
          <button
            type="button"
            className="code-block-btn"
            aria-pressed={wrapped}
            onClick={(event) => {
              event.preventDefault();
              event.stopPropagation();
              setWrapped((value) => !value);
            }}
          >
            Wrap
          </button>
          <button
            ref={paneBtnRef}
            type="button"
            className="code-block-btn"
            aria-label="Open code in side pane"
            hidden={useArtifactStore.getState().paneCount === 0}
            onClick={(event) => {
              event.preventDefault();
              event.stopPropagation();
              useArtifactStore.getState().open({
                code,
                language: normalizedLanguage,
              });
            }}
          >
            Pane
          </button>
          <button
            type="button"
            className="code-block-btn code-block-btn--copy"
            aria-label="Copy code"
            data-copied={copied ? 'true' : undefined}
            onClick={(event) => {
              event.preventDefault();
              event.stopPropagation();
              handleCopy();
            }}
          >
            {copied ? 'Copied' : 'Copy'}
          </button>
        </div>
      </div>
      <pre data-source-lines={sourceLines}>
        <code className={normalizedLanguage ? `language-${normalizedLanguage}` : undefined}>
          <HighlightedCode code={code} language={normalizedLanguage} />
        </code>
      </pre>
    </div>
  );
});

MarkdownCodeBlock.displayName = 'MarkdownCodeBlock';
