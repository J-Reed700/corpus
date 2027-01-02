import { describe, expect, it } from 'vitest';

import { highlightCodeLines } from '../shikiHighlighter';

describe('highlightCodeLines', () => {
  it('tokenizes supported languages with Atelier dark and light palettes', async () => {
    const darkLines = await highlightCodeLines('pub struct HybridRanker {\n  pub k: f32,\n}', 'rs', 'dark');
    expect(darkLines).not.toBeNull();
    expect(darkLines).toHaveLength(3);
    const firstLineTokens = darkLines?.[0] ?? [];
    expect(firstLineTokens.map((t) => t.content).join('')).toBe('pub struct HybridRanker {');
    expect(firstLineTokens.some((t) => t.color?.toLowerCase() === '#e89c74')).toBe(true);
    expect(firstLineTokens.some((t) => t.color?.toLowerCase() === '#7ed4b6')).toBe(true);

    const lightLines = await highlightCodeLines('const ttl = 900;', 'ts', 'light');
    expect(lightLines).not.toBeNull();
    expect(lightLines?.[0]?.some((t) => t.color?.toLowerCase() === '#9e3f24')).toBe(true);
  });

  it('returns null for unknown or empty languages so callers fall back cleanly', async () => {
    expect(await highlightCodeLines('hello world', 'plaintext', 'dark')).toBeNull();
    expect(await highlightCodeLines('hello world', undefined, 'light')).toBeNull();
  });
});
