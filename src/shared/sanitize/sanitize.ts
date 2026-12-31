import DOMPurify from 'dompurify';

import {
  READING_HTML_SANITIZE_CONFIG,
  STRICT_SVG_SANITIZE_CONFIG,
} from './config';

export {
  MERMAID_SVG_SANITIZE_CONFIG,
  READING_HTML_SANITIZE_CONFIG,
  STRICT_SVG_SANITIZE_CONFIG,
} from './config';

/** SVG elements that reuse another part of the same drawing, by `#id`. */
const REUSES_BY_ID = new Set([
  'use',
  'lineargradient',
  'radialgradient',
  'pattern',
  'textpath',
]);

/** Pixels stored in the file. Not `image/svg+xml`: a drawing in a drawing would go unchecked. */
const EMBEDDED_PIXELS = /^data:image\/(?:png|jpe?g|gif|webp|avif|bmp)[;,]/i;

function referencesOf(element: Element): string[] {
  return ['href', 'xlink:href']
    .map((name) => element.getAttribute(name))
    .filter((value): value is string => value !== null);
}

/** Drops each reference to anything but another part of the drawing or pixels stored in it. */
function dropOutsideReferences(fragment: DocumentFragment): void {
  for (const element of fragment.querySelectorAll('*')) {
    const tag = element.localName.toLowerCase();
    const allowed = (value: string) =>
      REUSES_BY_ID.has(tag) ? value.startsWith('#') : tag === 'image' && EMBEDDED_PIXELS.test(value);
    if (referencesOf(element).every(allowed)) continue;
    element.removeAttribute('href');
    element.removeAttribute('xlink:href');
  }
}

/**
 * Drops each `<use>` that would draw another one. A few lines of them, each
 * drawing the previous one ten times, expand to billions of shapes and hang the
 * window; without nesting, a drawing grows no faster than its own text does.
 */
function dropNestedReuse(fragment: DocumentFragment): void {
  for (const use of fragment.querySelectorAll('use')) {
    const targets = referencesOf(use).map((value) => fragment.getElementById(value.slice(1)));
    const drawsShapesOnly = (target: Element | null) =>
      target !== null && !target.matches('use') && target.querySelector('use') === null;
    if (targets.length === 0 || !targets.every(drawsShapesOnly)) use.remove();
  }
}

/**
 * Sanitize untrusted SVG markup into a DOM fragment using the strict SVG
 * policy: no scripts, handlers, animation or embedded pages, and no reference
 * that leaves the drawing.
 */
export function sanitizeSvgFragment(markup: string): DocumentFragment {
  const fragment = DOMPurify.sanitize(markup, {
    ...STRICT_SVG_SANITIZE_CONFIG,
    RETURN_DOM_FRAGMENT: true,
  }) ?? document.createDocumentFragment();
  dropOutsideReferences(fragment);
  dropNestedReuse(fragment);
  return fragment;
}

/** Sanitize untrusted SVG markup into a safe SVG string, by the same policy. */
export function sanitizeSvg(markup: string): string {
  const holder = document.createElement('div');
  holder.append(sanitizeSvgFragment(markup));
  return holder.innerHTML;
}

/** Sanitize HTML for sandboxed reading previews (DOCX / archived pages). */
export function sanitizeReadingHtml(html: string): string {
  return DOMPurify.sanitize(html, READING_HTML_SANITIZE_CONFIG);
}
