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

/** Sanitize untrusted SVG markup into a safe SVG string (forbids `<use>`, `<animate>`, `<set>`, `href`, `xlink:href`). */
export function sanitizeSvg(markup: string): string {
  return DOMPurify.sanitize(markup, STRICT_SVG_SANITIZE_CONFIG);
}

/** Sanitize untrusted SVG markup into a DOM fragment using the strict SVG policy. */
export function sanitizeSvgFragment(markup: string): DocumentFragment {
  return (
    DOMPurify.sanitize(markup, {
      ...STRICT_SVG_SANITIZE_CONFIG,
      RETURN_DOM_FRAGMENT: true,
    }) ?? document.createDocumentFragment()
  );
}

/** Sanitize HTML for sandboxed reading previews (DOCX / archived pages). */
export function sanitizeReadingHtml(html: string): string {
  return DOMPurify.sanitize(html, READING_HTML_SANITIZE_CONFIG);
}
