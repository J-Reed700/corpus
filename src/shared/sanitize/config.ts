import type { Config as DomPurifyConfig } from 'dompurify';

/**
 * Shared DOMPurify configurations.
 *
 * Kept in a zero-runtime-dependency module so lazy consumers (such as Mermaid
 * rendering) can import the exact security policy without eagerly pulling
 * `dompurify` into the initial JS bundle.
 */

const SHARED_SVG_FORBID_TAGS = [
  'script',
  'iframe',
  'object',
  'embed',
  'foreignObject',
  // SMIL animation elements.
  'animate',
  'set',
] as const;

const SHARED_SVG_FORBID_ATTR = [
  'onerror',
  'onload',
  'onclick',
  'onmouseover',
] as const;

const REFERENCE_ATTR = ['href', 'xlink:href'] as const;

/**
 * Strict SVG policy for user-supplied and viewer-rendered SVGs. It lets
 * references through, because plotting and PDF tools draw their text and
 * markers with `<use>`; `sanitizeSvgFragment` then drops every reference that
 * leaves the drawing or could multiply. Never use it on its own.
 */
export const STRICT_SVG_SANITIZE_CONFIG = {
  USE_PROFILES: { svg: true, svgFilters: true },
  ADD_TAGS: ['use'],
  ADD_ATTR: [...REFERENCE_ATTR],
  FORBID_TAGS: [...SHARED_SVG_FORBID_TAGS],
  FORBID_ATTR: [...SHARED_SVG_FORBID_ATTR],
} satisfies DomPurifyConfig;

/** Strict SVG policy for Mermaid diagrams (allows scoped `<style>`, forbids `<a>`, `<use>` and references). */
export const MERMAID_SVG_SANITIZE_CONFIG = {
  USE_PROFILES: { svg: true, svgFilters: true },
  ADD_TAGS: ['style'],
  FORBID_TAGS: [...SHARED_SVG_FORBID_TAGS, 'a', 'use'],
  FORBID_ATTR: [...SHARED_SVG_FORBID_ATTR, ...REFERENCE_ATTR],
} satisfies DomPurifyConfig;

/** Strict HTML policy for sandboxed reading views (DOCX / archived HTML). */
export const READING_HTML_SANITIZE_CONFIG = {
  USE_PROFILES: { html: true },
  FORBID_TAGS: ['style', 'link', 'meta', 'form', 'base'],
  FORBID_ATTR: ['style', 'color', 'bgcolor', 'background', 'href', 'xlink:href', 'formaction'],
} satisfies DomPurifyConfig;
