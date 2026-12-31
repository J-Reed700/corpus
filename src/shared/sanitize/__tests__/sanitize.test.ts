import { describe, expect, it } from 'vitest';

import { sanitizeReadingHtml, sanitizeSvg, sanitizeSvgFragment } from '../sanitize';

describe('shared sanitization', () => {
  it('strips SVG <use>, <animate>, <set>, href, and xlink:href vectors', () => {
    const payload = [
      '<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink">',
      '<defs><g id="a"><circle r="5" /></g></defs>',
      '<use href="#a" xlink:href="#a" />',
      '<animate attributeName="x" from="0" to="10" dur="1s" />',
      '<set attributeName="fill" to="red" />',
      '<a href="javascript:alert(1)" xlink:href="https://evil.example"><rect width="10" height="10" onclick="alert(1)" /></a>',
      '</svg>',
    ].join('');

    const clean = sanitizeSvg(payload);
    expect(clean).not.toMatch(/<use\b/i);
    expect(clean).not.toMatch(/<animate\b/i);
    expect(clean).not.toMatch(/<set\b/i);
    expect(clean).not.toMatch(/\bhref=/i);
    expect(clean).not.toMatch(/xlink:href=/i);
    expect(clean).not.toMatch(/onclick=/i);
    expect(clean).toContain('<rect');

    const fragment = sanitizeSvgFragment(payload);
    expect(fragment.querySelector('use')).toBeNull();
    expect(fragment.querySelector('animate')).toBeNull();
    expect(fragment.querySelector('set')).toBeNull();
    expect(fragment.querySelector('[href]')).toBeNull();
  });

  it('strips unsafe tags and inline style/link attributes in reading HTML', () => {
    const html = '<style>body{color:red}</style><p style="color:blue">Safe</p><a href="https://example.com">Link</a><form action="/x"></form>';
    const clean = sanitizeReadingHtml(html);
    expect(clean).not.toContain('<style');
    expect(clean).not.toContain('style=');
    expect(clean).not.toContain('href=');
    expect(clean).not.toContain('<form');
    expect(clean).toContain('<p>Safe</p>');
  });
});
