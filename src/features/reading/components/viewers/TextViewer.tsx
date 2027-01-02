import { type FC, useEffect, useMemo, useState } from 'react';

import { useEffectiveTheme } from '@/hooks/app/useApplyTheme';
import { highlightCodeLines, type HighlightedToken } from '@/lib/code/shikiHighlighter';

interface TextViewerProps {
  content: string;
  language?: string;
}

/**
 * Code and plain-text reader surface powered by Shiki's lazy pure-JS TextMate
 * engine with Atelier Obsidian (dark) and Archival Paper (light) themes.
 * Renders plain monospace lines synchronously on first paint and preserves
 * `.sourcework-line` on every row so PassageHighlighter can anchor citations.
 */
export const TextViewer: FC<TextViewerProps> = ({ content, language = 'text' }) => {
  const theme = useEffectiveTheme();
  const [tokenLines, setTokenLines] = useState<HighlightedToken[][] | null>(null);

  const plainLines = useMemo(() => content.split('\n'), [content]);

  useEffect(() => {
    let cancelled = false;
    setTokenLines(null);

    void highlightCodeLines(content, language, theme).then((lines) => {
      if (!cancelled) setTokenLines(lines);
    });

    return () => {
      cancelled = true;
    };
  }, [content, language, theme]);

  const lineCount = tokenLines ? tokenLines.length : plainLines.length;
  const gutterChars = Math.max(2, String(lineCount).length);

  return (
    <div className="overflow-hidden rounded-xl border border-border-subtle bg-surface-sunken shadow-sm">
      <pre className="m-0 overflow-x-auto py-3.5 font-mono text-ui leading-[1.65] text-text-primary">
        <code>
          {tokenLines
            ? tokenLines.map((tokens, lineIdx) => (
                <span key={lineIdx} className="sourcework-line flex px-4 hover:bg-[hsl(var(--text-primary)/0.03)]">
                  <span
                    aria-hidden="true"
                    className="mr-5 shrink-0 select-none text-right tabular-nums text-text-muted/60"
                    style={{ minWidth: `${gutterChars}ch` }}
                  >
                    {lineIdx + 1}
                  </span>
                  <span className="min-w-0 flex-1 whitespace-pre">
                    {tokens.length === 0 ? (
                      '\n'
                    ) : (
                      tokens.map((token, tokIdx) => (
                        <span
                          key={tokIdx}
                          style={{
                            color: token.color,
                            fontStyle: token.fontStyle && (token.fontStyle & 1) ? 'italic' : undefined,
                            fontWeight: token.fontStyle && (token.fontStyle & 2) ? 600 : undefined,
                          }}
                        >
                          {token.content}
                        </span>
                      ))
                    )}
                  </span>
                </span>
              ))
            : plainLines.map((line, lineIdx) => (
                <span key={lineIdx} className="sourcework-line flex px-4 hover:bg-[hsl(var(--text-primary)/0.03)]">
                  <span
                    aria-hidden="true"
                    className="mr-5 shrink-0 select-none text-right tabular-nums text-text-muted/60"
                    style={{ minWidth: `${gutterChars}ch` }}
                  >
                    {lineIdx + 1}
                  </span>
                  <span className="min-w-0 flex-1 whitespace-pre">{line || '\n'}</span>
                </span>
              ))}
        </code>
      </pre>
    </div>
  );
};
