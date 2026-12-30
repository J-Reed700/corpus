#!/usr/bin/env node
// Generates the Sourcework icon: five lines of text that read as an S. Pure
// geometry, no raster inputs. Writes crates/sourcework-desktop/icons/icon.svg
// (bundle source) and public/favicon.svg; see crates/sourcework-desktop/icons/README.md
// for the full regeneration steps. The one-colour mark inside the app is
// src/components/ui/display/AppMark.tsx.
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '../..');
const INK = 'hsl(30 8% 9%)';
const LONG = 'hsl(22 58% 72%)';
const SHORT = 'hsl(14 50% 47%)';

// Rows 2 and 4 are short, left then right, which turns the page into an S.
function lines({ x, y, w, h, gap, short }) {
  const rows = [[x, w, LONG], [x, short, SHORT], [x, w, LONG], [x + w - short, short, SHORT], [x, w, LONG]];
  return rows
    .map(([rx, rw, fill], i) => `<rect x="${rx}" y="${y + i * (h + gap)}" width="${rw}" height="${h}" rx="${h / 2}" fill="${fill}"/>`)
    .join('');
}
const svg = (size, body) => `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${size} ${size}">${body}</svg>\n`;

// App icon: macOS grid (824px body inside 1024, ~22% corner radius).
const icon = svg(1024, `<rect x="100" y="100" width="824" height="824" rx="185" fill="${INK}"/>` + lines({ x: 312, y: 246, w: 400, h: 76, gap: 38, short: 158 }));
// Favicon: full-bleed, drawn on a 16px grid so every line lands on whole pixels.
const favicon = svg(16, `<rect width="16" height="16" rx="3.2" fill="${INK}"/>` + lines({ x: 3, y: 1, w: 10, h: 2, gap: 1, short: 4 }));
fs.writeFileSync(path.join(ROOT, 'crates/sourcework-desktop/icons/icon.svg'), icon);
fs.writeFileSync(path.join(ROOT, 'public/favicon.svg'), favicon);
console.log('wrote crates/sourcework-desktop/icons/icon.svg, public/favicon.svg');
