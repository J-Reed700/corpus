import { describe, expect, it } from 'vitest';

import { sanitizeReadingHtml, sanitizeSvg, sanitizeSvgFragment } from '../sanitize';

describe('shared sanitization', () => {
  it('strips SVG <animate>, <set>, handlers, and links out of the drawing', () => {
    const payload = [
      '<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink">',
      '<defs><g id="a"><circle r="5" /></g></defs>',
      '<use href="https://evil.example/shapes.svg#a" />',
      '<image href="https://evil.example/pixel.png" />',
      '<image href="data:image/svg+xml,%3Csvg%3E%3C/svg%3E" />',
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

  it('keeps the text and pixels of a plotted figure', () => {
    // How matplotlib and pdf2svg write a label: each letter is a shape reused by id.
    const clean = sanitizeSvg([
      '<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink">',
      '<defs><path id="DejaVuSans-30" d="M0 0L1 1" /></defs>',
      '<g id="text_1"><use xlink:href="#DejaVuSans-30" x="4" /><use href="#DejaVuSans-30" /></g>',
      '<image xlink:href="data:image/png;base64,iVBORw0KGgo=" width="4" height="4" />',
      '</svg>',
    ].join(''));
    expect(clean.match(/<use\b/g)).toHaveLength(2);
    expect(clean).toContain('xlink:href="#DejaVuSans-30"');
    expect(clean).toContain('xlink:href="data:image/png;base64,iVBORw0KGgo="');
  });

  it('drops a <use> that would draw another one, or itself', () => {
    const fragment = sanitizeSvgFragment([
      '<svg xmlns="http://www.w3.org/2000/svg">',
      '<defs><g id="a"><path d="M0 0" /></g>',
      '<g id="b"><use href="#a" /><use href="#a" /></g>',
      '<g id="c"><use href="#b" /><use href="#b" /></g></defs>',
      '<g id="self"><use href="#self" /></g>',
      '<use href="#c" /><use href="#nowhere" />',
      '</svg>',
    ].join(''));
    expect([...fragment.querySelectorAll('use')].map((use) => use.getAttribute('href'))).not.toContain('#b');
    for (const use of fragment.querySelectorAll('use')) {
      const target = fragment.getElementById(use.getAttribute('href')!.slice(1));
      expect(target?.querySelector('use')).toBeNull();
    }
    expect(fragment.querySelector('#self use')).toBeNull();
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
