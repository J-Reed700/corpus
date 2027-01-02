import { mergeAttributes, Node } from '@tiptap/core';

import { addMathSyntax, mathSource } from './mathSyntax';

import type { Node as ProseMirrorNode } from '@tiptap/pm/model';
import type { KatexOptions } from 'katex';
import type MarkdownIt from 'markdown-it';

/** What the math nodes ask of tiptap-markdown's serializer. */
interface MarkdownWriter {
  text(text: string, escape?: boolean): void;
  closeBlock(node: ProseMirrorNode): void;
}

interface KatexLike {
  render(tex: string, element: HTMLElement, options?: KatexOptions): void;
}

let loadedKatex: KatexLike | null = null;
let katexPromise: Promise<KatexLike> | null = null;

/**
 * Lazily loads `katex` and its stylesheet on first formula mount so routes
 * without math (like `/journals`) never pay the KaTeX JS/CSS boot cost.
 */
export function loadKatex(): Promise<KatexLike> {
  if (loadedKatex) return Promise.resolve(loadedKatex);
  if (!katexPromise) {
    katexPromise = Promise.all([
      import('katex'),
      import('katex/dist/katex.min.css'),
    ]).then(([mod]) => {
      const katex = (mod.default ?? mod) as unknown as KatexLike;
      loadedKatex = katex;
      return katex;
    }).catch((err) => {
      katexPromise = null;
      throw err;
    });
  }
  return katexPromise;
}

function renderFormulaInto(
  dom: HTMLElement,
  latex: string,
  displayMode: boolean,
  errorClass: string,
  katex: KatexLike,
  katexOptions: KatexOptions,
): void {
  dom.classList.remove(errorClass);
  try {
    katex.render(latex, dom, {
      displayMode,
      throwOnError: true,
      strict: false,
      ...katexOptions,
    });
  } catch {
    dom.classList.add(errorClass);
    dom.textContent = latex;
  }
}

function createMathNodeView(
  node: ProseMirrorNode,
  tag: 'span' | 'div',
  dataType: 'inline-math' | 'block-math',
  displayMode: boolean,
  errorClass: string,
  katexOptions: KatexOptions,
) {
  let currentLatex = String(node.attrs.latex ?? '');
  let currentDelimiter = String(node.attrs.delimiter ?? (displayMode ? '$$' : '$'));
  let destroyed = false;

  const dom = document.createElement(tag);
  dom.className = 'tiptap-mathematics-render';
  dom.dataset.type = dataType;
  dom.dataset.latex = currentLatex;
  dom.dataset.delimiter = currentDelimiter;

  const paint = () => {
    dom.dataset.latex = currentLatex;
    dom.dataset.delimiter = currentDelimiter;
    if (loadedKatex) {
      renderFormulaInto(dom, currentLatex, displayMode, errorClass, loadedKatex, katexOptions);
      return;
    }
    dom.textContent = currentLatex;
    const expectedLatex = currentLatex;
    void loadKatex().then((katex) => {
      if (destroyed || currentLatex !== expectedLatex) return;
      renderFormulaInto(dom, currentLatex, displayMode, errorClass, katex, katexOptions);
    }).catch(() => {
      if (destroyed) return;
      dom.classList.add(errorClass);
      dom.textContent = currentLatex;
    });
  };

  paint();

  return {
    dom,
    update(nextNode: ProseMirrorNode) {
      if (nextNode.type !== node.type) return false;
      const nextLatex = String(nextNode.attrs.latex ?? '');
      const nextDelimiter = String(nextNode.attrs.delimiter ?? (displayMode ? '$$' : '$'));
      if (nextLatex === currentLatex && nextDelimiter === currentDelimiter) return true;
      currentLatex = nextLatex;
      currentDelimiter = nextDelimiter;
      paint();
      return true;
    },
    ignoreMutation: () => true,
    destroy() {
      destroyed = true;
    },
  };
}

/** The opening delimiter it was written with, so it serialises back as written. */
const delimiterAttr = (written: string) => ({
  delimiter: {
    default: written,
    parseHTML: (element: HTMLElement) => element.getAttribute('data-delimiter') ?? written,
    renderHTML: (attributes: Record<string, unknown>) => ({ 'data-delimiter': attributes.delimiter }),
  },
});

const latexAttr = {
  latex: {
    default: '',
    parseHTML: (element: HTMLElement) => element.getAttribute('data-latex') ?? '',
    renderHTML: (attributes: Record<string, unknown>) => ({ 'data-latex': attributes.latex }),
  },
};

const source = (node: ProseMirrorNode) =>
  mathSource(String(node.attrs.latex ?? ''), String(node.attrs.delimiter ?? '$'));

interface ViewerMathNodeOptions {
  katexOptions: KatexOptions;
}

/**
 * A formula inside a line. Its text is its source, `$…$`, so copying,
 * `getText()` and the claim marks read the formula as it was written.
 */
const MathInline = Node.create<ViewerMathNodeOptions>({
  name: 'inlineMath',
  group: 'inline',
  inline: true,
  atom: true,

  addOptions() {
    return {
      katexOptions: { throwOnError: true, strict: false },
    };
  },

  addAttributes() {
    return { ...latexAttr, ...delimiterAttr('$') };
  },

  parseHTML() {
    return [{ tag: 'span[data-type="inline-math"]' }];
  },

  renderHTML({ HTMLAttributes }) {
    return [
      'span',
      mergeAttributes(HTMLAttributes, {
        'data-type': 'inline-math',
        class: 'tiptap-mathematics-render',
      }),
    ];
  },

  renderText({ node }) {
    return `$${String(node.attrs.latex ?? '')}$`;
  },

  addNodeView() {
    const { katexOptions } = this.options;
    return ({ node }) =>
      createMathNodeView(node, 'span', 'inline-math', false, 'inline-math-error', katexOptions);
  },

  addStorage() {
    return {
      markdown: {
        serialize(state: MarkdownWriter, node: ProseMirrorNode) {
          state.text(source(node), false);
        },
        parse: {
          setup(md: MarkdownIt) {
            addMathSyntax(md);
          },
        },
      },
    };
  },
});

/** A displayed formula on lines of its own; its text is `$$…$$`. */
const MathBlock = Node.create<ViewerMathNodeOptions>({
  name: 'blockMath',
  group: 'block',
  atom: true,

  addOptions() {
    return {
      katexOptions: { displayMode: true, throwOnError: true, strict: false },
    };
  },

  addAttributes() {
    return { ...latexAttr, ...delimiterAttr('$$') };
  },

  parseHTML() {
    return [{ tag: 'div[data-type="block-math"]' }];
  },

  renderHTML({ HTMLAttributes }) {
    return [
      'div',
      mergeAttributes(HTMLAttributes, {
        'data-type': 'block-math',
        class: 'tiptap-mathematics-render',
      }),
    ];
  },

  renderText({ node }) {
    return `$$${String(node.attrs.latex ?? '')}$$`;
  },

  addNodeView() {
    const { katexOptions } = this.options;
    return ({ node }) =>
      createMathNodeView(node, 'div', 'block-math', true, 'block-math-error', katexOptions);
  },

  addStorage() {
    return {
      markdown: {
        serialize(state: MarkdownWriter, node: ProseMirrorNode) {
          state.text(source(node), false);
          state.closeBlock(node);
        },
        parse: {
          setup(md: MarkdownIt) {
            addMathSyntax(md);
          },
        },
      },
    };
  },
});

/**
 * TeX math for the read-only viewer. Not for the note editor: re-serialising
 * a note would rewrite the dollars a user typed as prose.
 *
 * KaTeX throws on LaTeX it cannot read; the nodes catch it and show the
 * source instead (`.inline-math-error`, `.block-math-error`). `strict: false`
 * keeps Unicode symbols in a formula (∩, ≤) from warning in the console.
 * `trust` stays off, so a formula cannot load a link or a picture.
 */
export const ViewerMath = [
  MathInline.configure({ katexOptions: { throwOnError: true, strict: false } }),
  MathBlock.configure({ katexOptions: { displayMode: true, throwOnError: true, strict: false } }),
];

const FORMULA = '[data-type="inline-math"][data-latex], [data-type="block-math"][data-latex]';
const TEXT_BLOCKS = 'p, li, h1, h2, h3, h4, h5, h6, pre, blockquote, tr';

/**
 * The text of rendered markdown with each formula read as its source, or
 * null when it shows none (the caller's own reading is then exact). KaTeX
 * draws a formula twice, as MathML and as glyph boxes, so the page's own
 * text reads it three times over and never as it was written.
 */
export function textWithFormulas(root: Element | DocumentFragment): string | null {
  if (!root.querySelector(FORMULA)) return null;
  const copy = root.cloneNode(true) as Element | DocumentFragment;
  copy.querySelectorAll(FORMULA).forEach((formula) => formula.replaceWith(formulaSource(formula)));
  copy.querySelectorAll(TEXT_BLOCKS).forEach((block) => block.append('\n'));
  return copy.textContent ?? '';
}

/** {@link textWithFormulas} for a selection, which may lie inside one formula. */
export function selectedTextWithFormulas(range: Range): string | null {
  const container = range.commonAncestorContainer;
  const inside = (container instanceof Element ? container : container.parentElement)?.closest(FORMULA);
  return inside ? formulaSource(inside).trim() : textWithFormulas(range.cloneContents());
}

function formulaSource(formula: Element): string {
  const latex = formula.getAttribute('data-latex') ?? '';
  return formula.getAttribute('data-type') === 'block-math' ? `\n$$${latex}$$\n` : `$${latex}$`;
}
