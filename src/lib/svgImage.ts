import DOMPurify from 'dompurify';

/**
 * SVG markup as the `src` of an `<img>`, or null when there is no drawing in it.
 *
 * Always show SVG we did not write this way, never as markup in the page: a
 * `<style>` in the page restyles the whole app, while an image keeps its styles
 * to itself and can neither run scripts nor load other files.
 */
export function svgImageUrl(markup: string): string | null {
  const svg = DOMPurify.sanitize(markup, {
    USE_PROFILES: { svg: true, svgFilters: true },
    ADD_TAGS: ['use'],
    FORBID_TAGS: ['script', 'iframe', 'object', 'embed', 'foreignObject'],
    FORBID_ATTR: ['onerror', 'onload', 'onclick', 'onmouseover'],
    RETURN_DOM_FRAGMENT: true,
  })?.querySelector('svg');
  if (!svg) return null;
  // An image is read as XML, so it needs the namespace and closed tags that a
  // page does without.
  return `data:image/svg+xml;charset=utf-8,${encodeURIComponent(new XMLSerializer().serializeToString(svg))}`;
}
