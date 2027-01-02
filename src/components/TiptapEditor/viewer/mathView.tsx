import { memo, useMemo } from 'react';

import katex from 'katex';
import 'katex/dist/katex.min.css';

export interface MathViewProps {
  latex: string;
  delimiter: string;
  displayMode: boolean;
}

/**
 * Pure-React KaTeX renderer matching the DOM contract of `extensions/math.ts`
 * so `textWithFormulas()`, `selectedTextWithFormulas()`, and `tiptap.css`
 * behave identically without ProseMirror nodes.
 */
export const MathView = memo(({ latex, delimiter, displayMode }: MathViewProps) => {
  const rendered = useMemo(() => {
    try {
      const html = katex.renderToString(latex, {
        displayMode,
        throwOnError: true,
        strict: false,
        trust: false,
      });
      return { ok: true as const, html };
    } catch {
      return { ok: false as const };
    }
  }, [displayMode, latex]);

  if (displayMode) {
    if (!rendered.ok) {
      return (
        <div
          className="tiptap-mathematics-render block-math-error"
          data-type="block-math"
          data-latex={latex}
          data-delimiter={delimiter}
        >
          {latex}
        </div>
      );
    }
    return (
      <div
        className="tiptap-mathematics-render"
        data-type="block-math"
        data-latex={latex}
        data-delimiter={delimiter}
        dangerouslySetInnerHTML={{ __html: rendered.html }}
      />
    );
  }

  if (!rendered.ok) {
    return (
      <span
        className="tiptap-mathematics-render inline-math-error"
        data-type="inline-math"
        data-latex={latex}
        data-delimiter={delimiter}
      >
        {latex}
      </span>
    );
  }

  return (
    <span
      className="tiptap-mathematics-render"
      data-type="inline-math"
      data-latex={latex}
      data-delimiter={delimiter}
      dangerouslySetInnerHTML={{ __html: rendered.html }}
    />
  );
});

MathView.displayName = 'MathView';
