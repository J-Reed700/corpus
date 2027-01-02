#!/usr/bin/env node
/**
 * WCAG AA Contrast & Elevation Matrix Gate
 *
 * Zero-dependency ESM script that parses `src/index.css` across all 4×2
 * theme presets (`copper`, `obsidian`, `nordic`, `rosewood` × `light`, `dark`)
 * and verifies:
 *   1. Every foreground/surface text pair clears WCAG AA 4.5:1.
 *   2. `--text-tertiary` stays perceptually separated from `--text-muted`.
 *   3. Accent, action, and semantic state pairs (both muted & solid) clear 4.5:1.
 *   4. Non-text UI focus rings clear WCAG 1.4.11 (3.0:1).
 *   5. Dark elevation ladder is strictly monotonic:
 *      `--chrome < --surface-sunken < --bg < --surface < --surface-raised < --surface-overlay`.
 */

import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import process from 'node:process';

const CSS_PATH = resolve(import.meta.dirname, '../../src/index.css');
const css = readFileSync(CSS_PATH, 'utf8');

const PRESETS = ['copper', 'obsidian', 'nordic', 'rosewood'];
const MODES = ['light', 'dark'];

/** Strip CSS comments while keeping block structure intact. */
function stripComments(source) {
  return source.replace(/\/\*[\s\S]*?\*\//g, '');
}

/**
 * Extract all top-level and nested CSS declaration blocks with their selectors.
 * Handles `@layer base { ... }` cleanly without external parsers.
 */
function parseRuleBlocks(source) {
  const clean = stripComments(source);
  const blocks = [];
  let i = 0;
  const n = clean.length;

  function skipWhitespace() {
    while (i < n && /\s/.test(clean[i])) i += 1;
  }

  function parseContainer() {
    while (i < n) {
      skipWhitespace();
      if (i >= n || clean[i] === '}') {
        if (clean[i] === '}') i += 1;
        return;
      }

      const start = i;
      while (i < n && clean[i] !== '{' && clean[i] !== ';' && clean[i] !== '}') {
        i += 1;
      }
      if (i >= n) return;

      const header = clean.slice(start, i).trim();
      if (clean[i] === ';') {
        i += 1;
        continue;
      }
      if (clean[i] === '}') {
        i += 1;
        return;
      }

      // Consume '{'
      i += 1;

      if (header.startsWith('@layer') || header.startsWith('@media') || header.startsWith('@supports')) {
        parseContainer();
        continue;
      }

      // Read body up to matching '}'
      let depth = 1;
      const bodyStart = i;
      while (i < n && depth > 0) {
        if (clean[i] === '{') depth += 1;
        else if (clean[i] === '}') depth -= 1;
        i += 1;
      }
      const body = clean.slice(bodyStart, i - 1);
      if (header.startsWith('@')) continue;

      const vars = {};
      for (const decl of body.split(';')) {
        const colon = decl.indexOf(':');
        if (colon === -1) continue;
        const prop = decl.slice(0, colon).trim();
        const val = decl.slice(colon + 1).trim();
        if (prop.startsWith('--') && val) {
          vars[prop] = val;
        }
      }
      if (Object.keys(vars).length > 0) {
        blocks.push({
          selectors: header.split(',').map((s) => s.trim().replace(/\s+/g, ' ')),
          vars,
        });
      }
    }
  }

  parseContainer();
  return blocks;
}

/** Check whether a selector matches the given `(preset, mode)` root context. */
function selectorMatches(selector, preset, mode) {
  if (selector === ':root') return true;

  const isDarkSelector =
    selector === '.dark' ||
    selector === '[data-theme="dark"]' ||
    selector === "[data-theme='dark']";
  if (isDarkSelector) return mode === 'dark';

  const presetOnlyMatch = selector.match(/^\[data-preset=["']([a-z-]+)["']\]$/);
  if (presetOnlyMatch) {
    return presetOnlyMatch[1] === preset;
  }

  const darkPresetMatch = selector.match(
    /^(?:\.dark|\[data-theme=["']dark["']\])\[data-preset=["']([a-z-]+)["']\]$/,
  );
  if (darkPresetMatch) {
    return mode === 'dark' && darkPresetMatch[1] === preset;
  }

  return false;
}

function collectTokens(blocks, preset, mode) {
  const tokens = {};
  for (const block of blocks) {
    if (block.selectors.some((sel) => selectorMatches(sel, preset, mode))) {
      Object.assign(tokens, block.vars);
    }
  }
  return tokens;
}

/** Convert sRGB channel [0, 1] to linear light. */
function srgbToLinear(c) {
  const clamped = Math.max(0, Math.min(1, c));
  return clamped <= 0.04045 ? clamped / 12.92 : ((clamped + 0.055) / 1.055) ** 2.4;
}

/** Convert linear light to sRGB channel [0, 1]. */
function linearToSrgb(c) {
  const clamped = Math.max(0, Math.min(1, c));
  return clamped <= 0.0031308 ? 12.92 * clamped : 1.055 * clamped ** (1 / 2.4) - 0.055;
}

/** Convert HSL (h in deg, s in [0, 100], l in [0, 100]) to sRGB [0..1]. */
function hslToRgb(h, sPercent, lPercent) {
  const hue = ((h % 360) + 360) % 360;
  const s = Math.max(0, Math.min(100, sPercent)) / 100;
  const l = Math.max(0, Math.min(100, lPercent)) / 100;
  const c = (1 - Math.abs(2 * l - 1)) * s;
  const x = c * (1 - Math.abs(((hue / 60) % 2) - 1));
  const m = l - c / 2;

  let r1 = 0;
  let g1 = 0;
  let b1 = 0;
  if (hue < 60) [r1, g1, b1] = [c, x, 0];
  else if (hue < 120) [r1, g1, b1] = [x, c, 0];
  else if (hue < 180) [r1, g1, b1] = [0, c, x];
  else if (hue < 240) [r1, g1, b1] = [0, x, c];
  else if (hue < 300) [r1, g1, b1] = [x, 0, c];
  else [r1, g1, b1] = [c, 0, x];

  return { r: r1 + m, g: g1 + m, b: b1 + m };
}

/** Convert OKLCH (L in [0, 1], C >= 0, H in deg) to sRGB [0..1]. */
function oklchToRgb(L, C, H) {
  const rad = (H * Math.PI) / 180;
  const a = C * Math.cos(rad);
  const b = C * Math.sin(rad);

  const l_ = L + 0.3963377774 * a + 0.2158037573 * b;
  const m_ = L - 0.1055613458 * a - 0.0638541728 * b;
  const s_ = L - 0.0894841775 * a - 1.291485548 * b;

  const l = l_ ** 3;
  const m = m_ ** 3;
  const s = s_ ** 3;

  const rLin = +4.0767416621 * l - 3.3077115913 * m + 0.2309699292 * s;
  const gLin = -1.2684380046 * l + 2.6097574011 * m - 0.3413193965 * s;
  const bLin = -0.0041960863 * l - 0.7034186147 * m + 1.707614701 * s;

  return {
    r: linearToSrgb(rLin),
    g: linearToSrgb(gLin),
    b: linearToSrgb(bLin),
  };
}

/** Parse alpha string (`0.5` or `50%`) to [0, 1]. */
function parseAlpha(raw) {
  if (!raw) return 1;
  const trimmed = raw.trim();
  if (trimmed.endsWith('%')) return Math.max(0, Math.min(1, parseFloat(trimmed) / 100));
  return Math.max(0, Math.min(1, parseFloat(trimmed)));
}

/** Parse a CSS token value (bare HSL triplet, hsl(), oklch(), rgb(), or #hex). */
function parseColor(raw) {
  const value = raw.trim();

  // Bare HSL channel triplet: `30 12% 10%` or `30 18% 18% / 0.09`
  const bareHsl = value.match(
    /^(-?[\d.]+)(?:deg)?\s+([\d.]+)%\s+([\d.]+)%(?:\s*\/\s*([\d.]+%?))?$/,
  );
  if (bareHsl) {
    const rgb = hslToRgb(parseFloat(bareHsl[1]), parseFloat(bareHsl[2]), parseFloat(bareHsl[3]));
    return { ...rgb, a: parseAlpha(bareHsl[4]) };
  }

  // hsl(...)
  const hslFn = value.match(
    /^hsla?\(\s*(-?[\d.]+)(?:deg)?[\s,]+([\d.]+)%[\s,]+([\d.]+)%(?:\s*[/,]\s*([\d.]+%?))?\s*\)$/i,
  );
  if (hslFn) {
    const rgb = hslToRgb(parseFloat(hslFn[1]), parseFloat(hslFn[2]), parseFloat(hslFn[3]));
    return { ...rgb, a: parseAlpha(hslFn[4]) };
  }

  // oklch(...)
  const oklchFn = value.match(
    /^oklch\(\s*([\d.]+%?)\s+([\d.]+)\s+(-?[\d.]+)(?:deg)?(?:\s*\/\s*([\d.]+%?))?\s*\)$/i,
  );
  if (oklchFn) {
    const rawL = oklchFn[1];
    const L = rawL.endsWith('%') ? parseFloat(rawL) / 100 : parseFloat(rawL);
    const rgb = oklchToRgb(L, parseFloat(oklchFn[2]), parseFloat(oklchFn[3]));
    return { ...rgb, a: parseAlpha(oklchFn[4]) };
  }

  // rgb(...)
  const rgbFn = value.match(
    /^rgba?\(\s*([\d.]+)[\s,]+([\d.]+)[\s,]+([\d.]+)(?:\s*[/,]\s*([\d.]+%?))?\s*\)$/i,
  );
  if (rgbFn) {
    return {
      r: parseFloat(rgbFn[1]) / 255,
      g: parseFloat(rgbFn[2]) / 255,
      b: parseFloat(rgbFn[3]) / 255,
      a: parseAlpha(rgbFn[4]),
    };
  }

  // #rrggbb
  const hex = value.match(/^#([0-9a-f]{6})$/i);
  if (hex) {
    const num = parseInt(hex[1], 16);
    return {
      r: ((num >> 16) & 0xff) / 255,
      g: ((num >> 8) & 0xff) / 255,
      b: (num & 0xff) / 255,
      a: 1,
    };
  }

  throw new Error(`Unsupported color syntax: "${raw}"`);
}

function compositeOver(fg, bg) {
  if (fg.a >= 1) return fg;
  const a = fg.a;
  return {
    r: fg.r * a + bg.r * (1 - a),
    g: fg.g * a + bg.g * (1 - a),
    b: fg.b * a + bg.b * (1 - a),
    a: 1,
  };
}

function relativeLuminance(rgb) {
  return (
    0.2126 * srgbToLinear(rgb.r) +
    0.7152 * srgbToLinear(rgb.g) +
    0.0722 * srgbToLinear(rgb.b)
  );
}

function contrastRatio(fgRaw, bgRaw) {
  const bg = parseColor(bgRaw);
  const fg = compositeOver(parseColor(fgRaw), bg);
  const l1 = relativeLuminance(fg);
  const l2 = relativeLuminance(bg);
  const lighter = Math.max(l1, l2);
  const darker = Math.min(l1, l2);
  return (lighter + 0.05) / (darker + 0.05);
}

const blocks = parseRuleBlocks(css);
const failures = [];
let totalChecks = 0;

const TEXT_TOKENS = ['--text-primary', '--text-secondary', '--text-tertiary', '--text-muted'];
const SURFACE_TOKENS = [
  '--bg',
  '--surface',
  '--surface-raised',
  '--surface-overlay',
  '--chrome',
  '--surface-sunken',
];

const DARK_LADDER = [
  '--chrome',
  '--surface-sunken',
  '--bg',
  '--surface',
  '--surface-raised',
  '--surface-overlay',
];

function checkPair(label, tokens, fgName, bgName, minRatio) {
  totalChecks += 1;
  const fgVal = tokens[fgName];
  const bgVal = tokens[bgName];
  if (!fgVal || !bgVal) {
    failures.push(`[${label}] Missing token: ${!fgVal ? fgName : bgName}`);
    return;
  }
  const ratio = contrastRatio(fgVal, bgVal);
  if (ratio < minRatio) {
    failures.push(
      `[${label}] ${fgName} (${fgVal}) on ${bgName} (${bgVal}) = ${ratio.toFixed(2)}:1 (min ${minRatio.toFixed(1)}:1)`,
    );
  }
}

const summaryRows = [];

for (const preset of PRESETS) {
  for (const mode of MODES) {
    const label = `${preset}/${mode}`;
    const tokens = collectTokens(blocks, preset, mode);

    // 1. All 4 readable text registers on all 6 surfaces >= 4.5:1
    for (const fg of TEXT_TOKENS) {
      for (const bg of SURFACE_TOKENS) {
        checkPair(label, tokens, fg, bg, 4.5);
      }
    }

    // 2. Distinct hierarchy: --text-tertiary must clearly out-contrast --text-muted
    totalChecks += 1;
    const tertiaryRatio = contrastRatio(tokens['--text-tertiary'], tokens['--bg']);
    const mutedRatio = contrastRatio(tokens['--text-muted'], tokens['--bg']);
    if (tertiaryRatio - mutedRatio < 0.6) {
      failures.push(
        `[${label}] --text-tertiary (${tertiaryRatio.toFixed(2)}:1) and --text-muted (${mutedRatio.toFixed(2)}:1) are too close on --bg (min delta 0.6)`,
      );
    }

    // 3. Accent pairs
    checkPair(label, tokens, '--accent-fg', '--accent', 4.5);
    checkPair(label, tokens, '--accent-fg', '--accent-hover', 4.5);
    checkPair(label, tokens, '--accent', '--bg', 4.5);
    checkPair(label, tokens, '--accent', '--surface', 4.5);
    checkPair(label, tokens, '--accent', '--surface-raised', 4.5);
    checkPair(label, tokens, '--accent', '--accent-muted', 4.5);

    // 4. Primary action button
    checkPair(label, tokens, '--action-fg', '--action', 4.5);
    checkPair(label, tokens, '--action-fg', '--action-hover', 4.5);

    // 5. Semantic muted pairs & semantic fg on primary surfaces
    checkPair(label, tokens, '--success-fg', '--success-muted', 4.5);
    checkPair(label, tokens, '--warning-fg', '--warning-muted', 4.5);
    checkPair(label, tokens, '--danger-fg', '--danger-muted', 4.5);
    checkPair(label, tokens, '--success-fg', '--bg', 4.5);
    checkPair(label, tokens, '--warning-fg', '--bg', 4.5);
    checkPair(label, tokens, '--danger-fg', '--bg', 4.5);
    checkPair(label, tokens, '--success-fg', '--surface', 4.5);
    checkPair(label, tokens, '--warning-fg', '--surface', 4.5);
    checkPair(label, tokens, '--danger-fg', '--surface', 4.5);

    // 6. Semantic solid button ink (ConfirmDialog / destructive / warning / success CTAs)
    checkPair(label, tokens, '--accent-fg', '--success', 4.5);
    checkPair(label, tokens, '--accent-fg', '--warning', 4.5);
    checkPair(label, tokens, '--accent-fg', '--danger', 4.5);
    checkPair(label, tokens, '--success-on-solid', '--success', 4.5);
    checkPair(label, tokens, '--warning-on-solid', '--warning', 4.5);
    checkPair(label, tokens, '--danger-on-solid', '--danger', 4.5);

    // 7. Non-text UI focus ring >= 3.0:1 (WCAG 1.4.11)
    checkPair(label, tokens, '--ring', '--bg', 3.0);
    checkPair(label, tokens, '--ring', '--surface', 3.0);
    checkPair(label, tokens, '--ring', '--surface-raised', 3.0);

    // 8. Dark mode monotonic elevation ladder
    if (mode === 'dark') {
      totalChecks += 1;
      const luminances = DARK_LADDER.map((name) => ({
        name,
        val: tokens[name],
        lum: relativeLuminance(parseColor(tokens[name])),
      }));
      for (let idx = 1; idx < luminances.length; idx += 1) {
        const prev = luminances[idx - 1];
        const curr = luminances[idx];
        if (curr.lum <= prev.lum) {
          failures.push(
            `[${label}] Dark elevation ladder inverted: ${curr.name} (${curr.val}, Y=${curr.lum.toFixed(4)}) <= ${prev.name} (${prev.val}, Y=${prev.lum.toFixed(4)})`,
          );
        }
      }
    }

    const mutedMin = Math.min(
      ...SURFACE_TOKENS.map((bg) => contrastRatio(tokens['--text-muted'], tokens[bg])),
    );
    const warningSolid = contrastRatio(tokens['--warning-on-solid'], tokens['--warning']);
    summaryRows.push(
      `  ${label.padEnd(15)} muted(min)=${mutedMin.toFixed(2)}:1  tertiary(bg)=${tertiaryRatio.toFixed(2)}:1  warning-cta=${warningSolid.toFixed(2)}:1`,
    );
  }
}

if (failures.length > 0) {
  process.stderr.write(`WCAG contrast gate failed (${failures.length} of ${totalChecks} checks):\n`);
  for (const failure of failures) {
    process.stderr.write(`  ✗ ${failure}\n`);
  }
  process.exitCode = 1;
} else {
  process.stdout.write(`WCAG contrast gate passed (${totalChecks} checks across 4×2 presets):\n`);
  for (const row of summaryRows) {
    process.stdout.write(`${row}\n`);
  }
}
