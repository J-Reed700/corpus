import { describe, expect, it } from 'vitest';

import { svgImageUrl } from '../dom/svgImage';

function drawing(url: string | null) {
  const xml = decodeURIComponent(url!.slice(url!.indexOf(',') + 1));
  const parsed = new DOMParser().parseFromString(xml, 'image/svg+xml');
  expect(parsed.querySelector('parsererror')).toBeNull();
  return parsed.documentElement;
}

describe('svgImageUrl', () => {
  it('drops scripts and handlers and keeps the drawing with its own styles', () => {
    const svg = drawing(svgImageUrl(
      '<svg xmlns="http://www.w3.org/2000/svg" onload="alert(1)"><script>alert(2)</script><style>circle{fill:red}</style><circle r="4"/></svg>',
    ));
    expect(svg.querySelector('circle')).not.toBeNull();
    expect(svg.querySelector('style')?.textContent).toBe('circle{fill:red}');
    expect(svg.querySelector('script')).toBeNull();
    expect(svg.hasAttribute('onload')).toBe(false);
  });

  it('completes markup a page would accept and an image would not', () => {
    const svg = drawing(svgImageUrl('<svg viewBox="0 0 9 9"><circle r="4"><text>a&nbsp;b</text></svg>'));
    expect(svg.namespaceURI).toBe('http://www.w3.org/2000/svg');
    expect(svg.querySelector('text')).not.toBeNull();
  });

  it('has nothing to show for text without a drawing', () => {
    expect(svgImageUrl('fn main() {}')).toBeNull();
    expect(svgImageUrl('')).toBeNull();
  });
});
