#!/usr/bin/env node
/**
 * Zero-dependency static site generator for the Sourcework project website and user docs.
 *
 * Usage:
 *   node docs/site/build.mjs [--base-path=/sourcework/] [--out=docs/site/_site] [--release-json=path]
 */

import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const repoRoot = path.resolve(__dirname, '..', '..');

const REPO_URL = 'https://github.com/J-Reed700/sourcework';
const SOLDER_URL = 'https://github.com/J-Reed700/solder';
const HOMEBREW_TAP_URL = 'https://github.com/J-Reed700/homebrew-tap';
const SITE_ORIGIN = 'https://j-reed700.github.io';

const DEFAULT_RELEASE = {
  tagName: 'app/v1.0.0-r19',
  name: 'Sourcework 1.0.0',
  version: '1.0.0',
  revision: '19',
  macosUrl: `${REPO_URL}/releases/latest`,
  windowsUrl: `${REPO_URL}/releases/latest`,
  linuxUrl: `${REPO_URL}/releases/latest`,
  checksumsUrl: `${REPO_URL}/releases/latest`,
  releaseUrl: `${REPO_URL}/releases/latest`,
};

const DOC_PAGES = [
  {
    file: 'index.md',
    slug: '',
    navTitle: 'Overview',
    summary: 'What Sourcework is, what stays local, and how the guides are organized.',
  },
  {
    file: 'getting-started.md',
    slug: 'getting-started',
    navTitle: 'Getting Started',
    summary: 'Supported systems, installing, first-run model setup, and power workflows.',
  },
  {
    file: 'user-manual.md',
    slug: 'user-manual',
    navTitle: 'User Manual',
    summary: 'Every view in the app, keyboard shortcuts, settings, backups, and data layout.',
  },
  {
    file: 'advanced-features.md',
    slug: 'advanced-features',
    navTitle: 'Advanced Features',
    summary: 'Retrieval tuning, steering chat turns, custom tools, and Markdown mirroring.',
  },
  {
    file: 'interview-prep.md',
    slug: 'interview-prep',
    navTitle: 'Interview Prep',
    summary: 'Using Studio for mock interviews, spaced-recall drills, and study plans.',
  },
  {
    file: 'faq.md',
    slug: 'faq',
    navTitle: 'FAQ',
    summary: 'Privacy boundaries, supported file types, offline behavior, and sync.',
  },
  {
    file: 'troubleshooting.md',
    slug: 'troubleshooting',
    navTitle: 'Troubleshooting',
    summary: 'Fixes for startup, local model loading, indexing, and database issues.',
  },
  {
    file: 'error-codes.md',
    slug: 'error-codes',
    navTitle: 'Error Codes',
    summary: 'Reference table for Sourcework error codes and recovery steps.',
  },
];

const SCREENSHOTS = [
  {
    id: 'chat',
    label: 'Cited Chat',
    file: 'chat.png',
    alt: 'Sourcework chat answering a question with clickable footnoted citations beside the highlighted source document',
    caption: 'Answers cite the exact passages they came from; clicking a footnote opens the highlighted source side-by-side.',
  },
  {
    id: 'review',
    label: 'Git Review',
    file: 'review.png',
    alt: 'Sourcework Review showing unified Git diffs, inline suggested changes, Lenses, and side-by-side AI chat',
    caption: 'Pure-Rust gix and imara-diff working-tree and PR/MR review with domain Lenses and inline edits.',
  },
  {
    id: 'explorer',
    label: 'Explorer',
    file: 'explorer.png',
    alt: 'Sourcework Explorer with a Rust folder tree, selected lines offering Ask a tangent, and side-by-side chat',
    caption: 'Browse a local repo, highlight any lines, and press T or right-click to open a grounded code tangent.',
  },
  {
    id: 'studio',
    label: 'Learning Studio',
    file: 'studio.png',
    alt: 'Sourcework Learning Studio showing an active course with spaced-recall warm-up, citations, and lesson outline',
    caption: 'Turn imported docs and notes into structured courses with exercises, quizzes, and spaced-recall decks.',
  },
  {
    id: 'journal',
    label: 'Journal',
    file: 'journal.png',
    alt: 'Sourcework Journal with rich notes, linked conversations, and side-by-side context rail',
    caption: 'Daily notes with optional plain Markdown mirroring, linked conversations, and saved passage references.',
  },
  {
    id: 'home',
    label: 'Home',
    file: 'dashboard.png',
    alt: 'Sourcework Home dashboard with library stats, spaces, today journal, and saved references',
    caption: 'Library status, spaces, recent notes, and saved references in a single local workspace.',
  },
];

function parseArgs(argv) {
  const opts = {
    basePath: '/sourcework/',
    outDir: path.join(__dirname, '_site'),
    releaseJson: null,
  };
  for (let i = 0; i < argv.length; i += 1) {
    const arg = argv[i];
    if (arg.startsWith('--base-path=')) {
      opts.basePath = arg.slice('--base-path='.length);
    } else if (arg === '--base-path' && argv[i + 1]) {
      opts.basePath = argv[++i];
    } else if (arg.startsWith('--out=')) {
      opts.outDir = path.resolve(argv[i].slice('--out='.length));
    } else if (arg === '--out' && argv[i + 1]) {
      opts.outDir = path.resolve(argv[++i]);
    } else if (arg.startsWith('--release-json=')) {
      opts.releaseJson = path.resolve(arg.slice('--release-json='.length));
    } else if (arg === '--release-json' && argv[i + 1]) {
      opts.releaseJson = path.resolve(argv[++i]);
    }
  }
  if (!opts.basePath.startsWith('/')) opts.basePath = `/${opts.basePath}`;
  if (!opts.basePath.endsWith('/')) opts.basePath = `${opts.basePath}/`;
  return opts;
}

function loadRelease(releaseJsonPath) {
  if (!releaseJsonPath || !fs.existsSync(releaseJsonPath)) {
    return DEFAULT_RELEASE;
  }
  const raw = JSON.parse(fs.readFileSync(releaseJsonPath, 'utf8'));
  const tagName = raw.tag_name || raw.tagName || DEFAULT_RELEASE.tagName;
  const assets = Array.isArray(raw.assets) ? raw.assets : [];
  const findAsset = (suffix) =>
    assets.find((a) => typeof a.name === 'string' && a.name.endsWith(suffix))?.browser_download_url ||
    assets.find((a) => typeof a.name === 'string' && a.name.endsWith(suffix))?.url;

  const match = tagName.match(/^app\/v(\d+\.\d+\.\d+)(?:-r(\d+))?$/);
  return {
    tagName,
    name: raw.name || (match ? `Sourcework ${match[1]}${match[2] ? ` (r${match[2]})` : ''}` : tagName),
    version: match ? match[1] : DEFAULT_RELEASE.version,
    revision: match?.[2] || DEFAULT_RELEASE.revision,
    macosUrl: findAsset('_aarch64.dmg') || DEFAULT_RELEASE.macosUrl,
    windowsUrl: findAsset('_x64-setup.exe') || DEFAULT_RELEASE.windowsUrl,
    linuxUrl: findAsset('_amd64.deb') || DEFAULT_RELEASE.linuxUrl,
    checksumsUrl: findAsset('SHA256SUMS.txt') || DEFAULT_RELEASE.checksumsUrl,
    releaseUrl: raw.html_url || raw.url || `${REPO_URL}/releases/tag/${tagName}`,
  };
}

function escapeHtml(str) {
  return String(str)
    .replace(/&/g, '&amp;')
    .replace(/</g, '&lt;')
    .replace(/>/g, '&gt;')
    .replace(/"/g, '&quot;');
}

function slugifyHeading(text, usedSlugs) {
  const plain = text
    .replace(/`([^`]+)`/g, '$1')
    .replace(/\[([^\]]+)\]\([^)]+\)/g, '$1')
    .replace(/[*_~]/g, '')
    .trim()
    .toLowerCase();

  let base = plain
    .replace(/[^\p{L}\p{N}\s-]/gu, '')
    .replace(/\s+/g, '-')
    .replace(/-+/g, '-')
    .replace(/^-|-$/g, '');

  if (!base) base = 'section';
  const count = usedSlugs.get(base) || 0;
  usedSlugs.set(base, count + 1);
  return count === 0 ? base : `${base}-${count}`;
}

function rewriteDocHref(rawHref, basePath) {
  const href = rawHref.trim();
  if (
    !href ||
    href.startsWith('#') ||
    href.startsWith('http://') ||
    href.startsWith('https://') ||
    href.startsWith('mailto:')
  ) {
    return href;
  }

  const hashIdx = href.indexOf('#');
  const filePart = hashIdx >= 0 ? href.slice(0, hashIdx) : href;
  const fragment = hashIdx >= 0 ? href.slice(hashIdx) : '';

  if (filePart.startsWith('../')) {
    const resolved = path.posix.normalize(path.posix.join('docs/user', filePart));
    return `${REPO_URL}/blob/main/${resolved}${fragment}`;
  }

  const matched = DOC_PAGES.find((p) => p.file === filePart || `./${p.file}` === filePart);
  if (matched) {
    return matched.slug
      ? `${basePath}docs/${matched.slug}/${fragment}`
      : `${basePath}docs/${fragment}`;
  }

  const fallback = path.posix.normalize(path.posix.join('docs/user', filePart));
  return `${REPO_URL}/blob/main/${fallback}${fragment}`;
}

function renderInline(text, basePath) {
  // Protect inline code spans first so formatting syntax inside code is untouched.
  const codeTokens = [];
  let work = text.replace(/`([^`\n]+)`/g, (_, code) => {
    const idx = codeTokens.length;
    codeTokens.push(`<code>${escapeHtml(code)}</code>`);
    return `\u0000CODE${idx}\u0000`;
  });

  work = escapeHtml(work);

  // Links: [label](url)
  work = work.replace(/\[([^\]]+)\]\(([^)\s]+(?:\s+"[^"]*")?)\)/g, (_, label, target) => {
    const urlPart = target.replace(/\s+"[^"]*"$/, '');
    const href = rewriteDocHref(urlPart, basePath);
    const isExternal = /^https?:\/\//.test(href);
    const extAttrs = isExternal ? ' target="_blank" rel="noopener noreferrer"' : '';
    return `<a href="${escapeHtml(href)}"${extAttrs}>${label}</a>`;
  });

  // Strong & emphasis
  work = work.replace(/\*\*([^*]+)\*\*/g, '<strong>$1</strong>');
  work = work.replace(/(^|[\s(])\*([^*\n]+)\*(?=$|[\s.,;:!?)\]])/g, '$1<em>$2</em>');
  work = work.replace(/~~([^~]+)~~/g, '<del>$1</del>');

  // Restore code tokens
  work = work.replace(/\u0000CODE(\d+)\u0000/g, (_, idx) => codeTokens[Number(idx)]);
  return work;
}

function splitTableRow(line) {
  let trimmed = line.trim();
  if (trimmed.startsWith('|')) trimmed = trimmed.slice(1);
  if (trimmed.endsWith('|')) trimmed = trimmed.slice(0, -1);
  const cells = [];
  let current = '';
  let inCode = false;
  for (let i = 0; i < trimmed.length; i += 1) {
    const ch = trimmed[i];
    if (ch === '\\' && trimmed[i + 1] === '|') {
      current += '|';
      i += 1;
      continue;
    }
    if (ch === '`') inCode = !inCode;
    if (ch === '|' && !inCode) {
      cells.push(current.trim());
      current = '';
    } else {
      current += ch;
    }
  }
  cells.push(current.trim());
  return cells;
}

function isTableSeparator(line) {
  const trimmed = line.trim();
  if (!trimmed.includes('|')) return false;
  const cells = splitTableRow(trimmed);
  return cells.length > 0 && cells.every((c) => /^:?-{3,}:?$/.test(c));
}

function renderMarkdown(mdSource, basePath) {
  const lines = mdSource.replace(/\r\n/g, '\n').split('\n');
  const usedSlugs = new Map();
  let pageTitle = 'Sourcework Documentation';
  let foundH1 = false;

  const isBlockStart = (idx) => {
    const line = lines[idx];
    if (line === undefined) return true;
    const t = line.trim();
    if (!t) return true;
    if (/^```/.test(t)) return true;
    if (/^#{1,6}\s+/.test(t)) return true;
    if (/^(-{3,}|\*{3,}|_{3,})$/.test(t)) return true;
    if (/^>\s?/.test(t)) return true;
    if (/^\s*([-*+]|\d+\.)\s+/.test(line)) return true;
    if (t.includes('|') && idx + 1 < lines.length && isTableSeparator(lines[idx + 1])) return true;
    return false;
  };

  function parseList(startIdx) {
    const firstMatch = lines[startIdx].match(/^(\s*)([-*+]|\d+\.)\s+(.*)$/);
    const baseIndent = firstMatch[1].length;
    const isOrdered = /^\d+\.$/.test(firstMatch[2]);
    const tag = isOrdered ? 'ol' : 'ul';
    const items = [];
    let i = startIdx;

    while (i < lines.length) {
      const line = lines[i];
      if (!line.trim()) {
        // Check if list continues after blank line at same or deeper indent.
        let look = i + 1;
        while (look < lines.length && !lines[look].trim()) look += 1;
        if (look >= lines.length) {
          i = look;
          break;
        }
        const nextMatch = lines[look].match(/^(\s*)([-*+]|\d+\.)\s+/);
        if (nextMatch && nextMatch[1].length === baseIndent && (/^\d+\.$/.test(nextMatch[2]) === isOrdered)) {
          i = look;
          continue;
        }
        break;
      }

      const itemMatch = line.match(/^(\s*)([-*+]|\d+\.)\s+(.*)$/);
      if (!itemMatch || itemMatch[1].length !== baseIndent || (/^\d+\.$/.test(itemMatch[2]) !== isOrdered)) {
        break;
      }

      const itemParts = [itemMatch[3].trim()];
      const nestedHtml = [];
      i += 1;

      while (i < lines.length) {
        const cont = lines[i];
        if (!cont.trim()) {
          // Blank line inside item? Look ahead for indented continuation or sublist.
          let look = i + 1;
          while (look < lines.length && !lines[look].trim()) look += 1;
          if (look < lines.length) {
            const nextIndent = contIndent(lines[look]);
            if (nextIndent > baseIndent) {
              i = look;
              continue;
            }
          }
          break;
        }

        const subListMatch = cont.match(/^(\s*)([-*+]|\d+\.)\s+/);
        if (subListMatch) {
          if (subListMatch[1].length > baseIndent) {
            const sub = parseList(i);
            nestedHtml.push(sub.html);
            i = sub.nextIdx;
            continue;
          }
          break;
        }

        if (contIndent(cont) > baseIndent) {
          // Indented fenced code inside list item
          if (/^\s*```/.test(cont)) {
            const lang = cont.trim().slice(3).trim();
            i += 1;
            const codeLines = [];
            while (i < lines.length && !/^\s*```/.test(lines[i])) {
              codeLines.push(lines[i].replace(new RegExp(`^ {0,${baseIndent + 2}}`), ''));
              i += 1;
            }
            if (i < lines.length) i += 1;
            const cls = lang ? ` class="language-${escapeHtml(lang)}"` : '';
            nestedHtml.push(`<pre><code${cls}>${escapeHtml(codeLines.join('\n'))}</code></pre>`);
            continue;
          }
          itemParts.push(cont.trim());
          i += 1;
          continue;
        }

        // Plain soft-wrapped continuation line (common in manually wrapped docs)
        if (!isBlockStart(i)) {
          itemParts.push(cont.trim());
          i += 1;
          continue;
        }

        break;
      }

      const mainText = renderInline(itemParts.join(' '), basePath);
      items.push(`<li>${mainText}${nestedHtml.length ? `\n${nestedHtml.join('\n')}` : ''}</li>`);
    }

    return { html: `<${tag}>\n${items.join('\n')}\n</${tag}>`, nextIdx: i };
  }

  function contIndent(line) {
    const m = line.match(/^(\s*)/);
    return m ? m[1].length : 0;
  }

  const blocks = [];
  let i = 0;

  while (i < lines.length) {
    const line = lines[i];
    const trimmed = line.trim();

    if (!trimmed) {
      i += 1;
      continue;
    }

    // Fenced code block
    if (/^```/.test(trimmed)) {
      const lang = trimmed.slice(3).trim();
      i += 1;
      const codeLines = [];
      while (i < lines.length && !/^```/.test(lines[i].trim())) {
        codeLines.push(lines[i]);
        i += 1;
      }
      if (i < lines.length) i += 1;
      const cls = lang ? ` class="language-${escapeHtml(lang)}"` : '';
      blocks.push(`<pre><code${cls}>${escapeHtml(codeLines.join('\n'))}</code></pre>`);
      continue;
    }

    // Heading
    const headingMatch = trimmed.match(/^(#{1,6})\s+(.*)$/);
    if (headingMatch) {
      const level = headingMatch[1].length;
      const rawText = headingMatch[2].replace(/\s+#+\s*$/, '').trim();
      const id = slugifyHeading(rawText, usedSlugs);
      if (level === 1 && !foundH1) {
        pageTitle = rawText.replace(/`([^`]+)`/g, '$1');
        foundH1 = true;
      }
      const rendered = renderInline(rawText, basePath);
      if (level === 1) {
        blocks.push(`<h1 id="${id}">${rendered}</h1>`);
      } else {
        blocks.push(
          `<h${level} id="${id}">${rendered}<a class="heading-anchor" href="#${id}" aria-label="Link to section">#</a></h${level}>`,
        );
      }
      i += 1;
      continue;
    }

    // Horizontal rule
    if (/^(-{3,}|\*{3,}|_{3,})$/.test(trimmed)) {
      blocks.push('<hr>');
      i += 1;
      continue;
    }

    // Blockquote
    if (/^>\s?/.test(trimmed)) {
      const quoteLines = [];
      while (i < lines.length && /^>\s?/.test(lines[i].trim())) {
        quoteLines.push(lines[i].trim().replace(/^>\s?/, ''));
        i += 1;
      }
      const inner = renderMarkdown(quoteLines.join('\n'), basePath).html;
      blocks.push(`<blockquote>${inner}</blockquote>`);
      continue;
    }

    // GFM Table
    if (trimmed.includes('|') && i + 1 < lines.length && isTableSeparator(lines[i + 1])) {
      const headers = splitTableRow(trimmed);
      i += 2;
      const rows = [];
      while (i < lines.length && lines[i].trim() && lines[i].includes('|')) {
        rows.push(splitTableRow(lines[i]));
        i += 1;
      }
      const thead = `<thead><tr>${headers.map((h) => `<th>${renderInline(h, basePath)}</th>`).join('')}</tr></thead>`;
      const tbody = `<tbody>${rows
        .map((row) => `<tr>${row.map((c) => `<td>${renderInline(c, basePath)}</td>`).join('')}</tr>`)
        .join('')}</tbody>`;
      blocks.push(`<div class="table-wrap"><table class="data-table">${thead}${tbody}</table></div>`);
      continue;
    }

    // List
    if (/^\s*([-*+]|\d+\.)\s+/.test(line)) {
      const list = parseList(i);
      blocks.push(list.html);
      i = list.nextIdx;
      continue;
    }

    // Paragraph
    const paraLines = [trimmed];
    i += 1;
    while (i < lines.length && !isBlockStart(i)) {
      paraLines.push(lines[i].trim());
      i += 1;
    }
    blocks.push(`<p>${renderInline(paraLines.join(' '), basePath)}</p>`);
  }

  return { title: pageTitle, html: blocks.join('\n') };
}

function themeBootstrapScript() {
  return `<script>(function(){try{var s=localStorage.getItem('sourcework-site-theme');var t=s||(window.matchMedia('(prefers-color-scheme: dark)').matches?'dark':'light');document.documentElement.dataset.theme=t;}catch(e){}})();</script>`;
}

function renderLayout({ title, description, canonicalPath, basePath, activeNav, body }) {
  const canonical = `${SITE_ORIGIN}${basePath}${canonicalPath.replace(/^\//, '')}`;
  const ogImage = `${SITE_ORIGIN}${basePath}assets/screenshots/chat.png`;

  return `<!doctype html>
<html lang="en">
<head>
  <meta charset="utf-8">
  <meta name="viewport" content="width=device-width, initial-scale=1">
  <title>${escapeHtml(title)}</title>
  <meta name="description" content="${escapeHtml(description)}">
  <link rel="canonical" href="${escapeHtml(canonical)}">
  <link rel="icon" type="image/svg+xml" href="${basePath}assets/favicon.svg">
  <meta property="og:type" content="website">
  <meta property="og:title" content="${escapeHtml(title)}">
  <meta property="og:description" content="${escapeHtml(description)}">
  <meta property="og:url" content="${escapeHtml(canonical)}">
  <meta property="og:image" content="${escapeHtml(ogImage)}">
  <meta name="twitter:card" content="summary_large_image">
  ${themeBootstrapScript()}
  <link rel="stylesheet" href="${basePath}assets/styles.css">
</head>
<body>
  <header class="site-header">
    <div class="container header-inner">
      <a class="brand" href="${basePath}">
        <img class="brand-mark" src="${basePath}assets/favicon.svg" alt="" width="24" height="24">
        <span>Sourcework</span>
      </a>
      <nav class="nav-links" aria-label="Primary">
        <a href="${basePath}#install" class="nav-hide-sm">Install</a>
        <a href="${basePath}#screenshots" class="nav-hide-sm">Screenshots</a>
        <a href="${basePath}#architecture" class="nav-hide-sm">Architecture</a>
        <a href="${basePath}docs/"${activeNav === 'docs' ? ' aria-current="page"' : ''}>Docs</a>
        <a href="${REPO_URL}" target="_blank" rel="noopener noreferrer">GitHub</a>
        <button class="theme-toggle" type="button" data-theme-toggle aria-label="Toggle color theme">Dark</button>
      </nav>
    </div>
  </header>
  <main>
${body}
  </main>
  <footer class="site-footer">
    <div class="container">
      <div class="footer-grid">
        <div>Sourcework &middot; MIT License &middot; No account, no product telemetry.</div>
        <div class="footer-links">
          <a href="${REPO_URL}" target="_blank" rel="noopener noreferrer">Source</a>
          <a href="${REPO_URL}/releases" target="_blank" rel="noopener noreferrer">Releases</a>
          <a href="${basePath}docs/">Documentation</a>
          <a href="${REPO_URL}/discussions" target="_blank" rel="noopener noreferrer">Discussions</a>
          <a href="${REPO_URL}/issues" target="_blank" rel="noopener noreferrer">Issues</a>
        </div>
      </div>
      <div class="footer-sister">
        Also open source: <a href="${SOLDER_URL}" target="_blank" rel="noopener noreferrer">Solder</a> — a terminal coding agent in Rust for local models and hosted APIs.
      </div>
    </div>
  </footer>
  <script src="${basePath}assets/site.js" defer></script>
</body>
</html>
`;
}

function renderHomePage(basePath, release, hasDemoVideo) {
  const brewCmd = 'brew tap j-reed700/tap && brew install --cask j-reed700/tap/sourcework';
  const debFile = release.linuxUrl.endsWith('.deb')
    ? path.posix.basename(new URL(release.linuxUrl).pathname)
    : `Sourcework_${release.version}_amd64.deb`;
  const debCmd = `sudo apt install ./${debFile}`;
  const sourceCmd = `git clone ${REPO_URL}.git && cd sourcework && ./scripts/setup/setup.sh`;

  const mediaItems = [];
  if (hasDemoVideo) {
    mediaItems.push({
      id: 'demo',
      label: 'Demo',
      isVideo: true,
      file: 'demo.mp4',
      caption: 'Short screen capture of cited search, branching tangents, and Git diff review running locally.',
    });
  }
  for (const shot of SCREENSHOTS) {
    mediaItems.push({ ...shot, isVideo: false });
  }

  const tabsHtml = mediaItems
    .map(
      (item, idx) =>
        `<button class="showcase-tab" type="button" role="tab" data-shot-tab="${item.id}" aria-selected="${idx === 0 ? 'true' : 'false'}" tabindex="${idx === 0 ? '0' : '-1'}">${escapeHtml(item.label)}</button>`,
    )
    .join('\n          ');

  const panelsHtml = mediaItems
    .map((item, idx) => {
      if (item.isVideo) {
        return `<div class="showcase-panel" role="tabpanel" data-shot-panel="${item.id}"${idx === 0 ? '' : ' hidden'}>
            <video controls muted playsinline preload="metadata" poster="${basePath}assets/screenshots/chat.png">
              <source src="${basePath}assets/screenshots/${item.file}" type="video/mp4">
            </video>
            <div class="showcase-caption">
              <span>${escapeHtml(item.caption)}</span>
            </div>
          </div>`;
      }
      const src = `${basePath}assets/screenshots/${item.file}`;
      return `<div class="showcase-panel" role="tabpanel" data-shot-panel="${item.id}"${idx === 0 ? '' : ' hidden'}>
            <button class="showcase-trigger" type="button" data-zoom-src="${src}" data-zoom-alt="${escapeHtml(item.alt)}" data-zoom-caption="${escapeHtml(item.caption)}" aria-label="View ${escapeHtml(item.label)} full size">
              <img src="${src}" alt="${escapeHtml(item.alt)}" width="2400" height="1600"${idx === 0 ? '' : ' loading="lazy"'}>
            </button>
            <div class="showcase-caption">
              <span>${escapeHtml(item.caption)}</span>
              <span class="showcase-caption-hint">Click image to enlarge</span>
            </div>
          </div>`;
    })
    .join('\n          ');

  const docCardsHtml = DOC_PAGES.filter((p) => p.slug !== '')
    .slice(0, 6)
    .map(
      (p) => `<a class="doc-card" href="${basePath}docs/${p.slug}/">
          <strong>${escapeHtml(p.navTitle)}</strong>
          <span>${escapeHtml(p.summary)}</span>
        </a>`,
    )
    .join('\n        ');

  const body = `    <section class="hero" id="install">
      <div class="container">
        <p class="eyebrow">MIT License &middot; Rust + Tauri &middot; Offline by default</p>
        <h1>An offline knowledge base, cited chat, and code workbench.</h1>
        <p class="hero-lead">
          Sourcework indexes your documents, notes, audio, and code on your own machine with SQLite FTS5 and USearch HNSW.
          Ask questions with clickable passage citations, branch follow-up questions into tangents without derailing your main thread,
          review Git diffs, or turn your material into study courses — using bundled <code>llama.cpp</code> or your own API keys.
        </p>

        <div class="download-box" aria-label="Download Sourcework">
          <div class="os-tabs" role="tablist" aria-label="Operating system">
            <button class="os-tab" type="button" role="tab" data-os-tab="macos" aria-selected="true">macOS (Apple Silicon)</button>
            <button class="os-tab" type="button" role="tab" data-os-tab="windows" aria-selected="false" tabindex="-1">Windows 10/11 (x64)</button>
            <button class="os-tab" type="button" role="tab" data-os-tab="linux" aria-selected="false" tabindex="-1">Ubuntu 24.04 (x64)</button>
            <button class="os-tab" type="button" role="tab" data-os-tab="source" aria-selected="false" tabindex="-1">Build from source</button>
          </div>

          <div class="os-panel" role="tabpanel" data-os-panel="macos">
            <div class="download-row">
              <a class="btn-primary" href="${escapeHtml(release.macosUrl)}">Download .dmg (macOS 13.3+)</a>
              <a class="btn-secondary" href="${escapeHtml(release.releaseUrl)}" target="_blank" rel="noopener noreferrer">${escapeHtml(release.name)}</a>
              <span class="release-meta"><a href="${escapeHtml(release.checksumsUrl)}" target="_blank" rel="noopener noreferrer">SHA256SUMS.txt</a></span>
            </div>
            <div class="cmd-block">
              <code>${escapeHtml(brewCmd)}</code>
              <button class="copy-btn" type="button" data-copy-text="${escapeHtml(brewCmd)}">Copy</button>
            </div>
            <p class="download-note">
              Pre-release builds are not Apple-notarized yet; if macOS blocks first launch, open System Settings &rarr; Privacy &amp; Security &rarr; Open Anyway
              (<a href="${HOMEBREW_TAP_URL}" target="_blank" rel="noopener noreferrer">Homebrew tap</a>, <a href="${basePath}docs/getting-started/#installation">install guide</a>).
            </p>
          </div>

          <div class="os-panel" role="tabpanel" data-os-panel="windows" hidden>
            <div class="download-row">
              <a class="btn-primary" href="${escapeHtml(release.windowsUrl)}">Download Windows Installer (.exe)</a>
              <a class="btn-secondary" href="${escapeHtml(release.releaseUrl)}" target="_blank" rel="noopener noreferrer">${escapeHtml(release.name)}</a>
              <span class="release-meta"><a href="${escapeHtml(release.checksumsUrl)}" target="_blank" rel="noopener noreferrer">SHA256SUMS.txt</a></span>
            </div>
            <p class="download-note">
              Pre-release builds are not code-signed yet; if Windows SmartScreen warns you, click More info &rarr; Run anyway. No admin rights required.
              See <a href="${basePath}docs/getting-started/#installation">Getting Started</a>.
            </p>
          </div>

          <div class="os-panel" role="tabpanel" data-os-panel="linux" hidden>
            <div class="download-row">
              <a class="btn-primary" href="${escapeHtml(release.linuxUrl)}">Download .deb (Ubuntu 24.04 x64)</a>
              <a class="btn-secondary" href="${escapeHtml(release.releaseUrl)}" target="_blank" rel="noopener noreferrer">${escapeHtml(release.name)}</a>
              <span class="release-meta"><a href="${escapeHtml(release.checksumsUrl)}" target="_blank" rel="noopener noreferrer">SHA256SUMS.txt</a></span>
            </div>
            <div class="cmd-block">
              <code>${escapeHtml(debCmd)}</code>
              <button class="copy-btn" type="button" data-copy-text="${escapeHtml(debCmd)}">Copy</button>
            </div>
            <p class="download-note">
              Prebuilt package targets Ubuntu 24.04 LTS (x64). On other Linux distributions, use the Build from source tab.
            </p>
          </div>

          <div class="os-panel" role="tabpanel" data-os-panel="source" hidden>
            <div class="cmd-block" style="margin-top:0">
              <code>${escapeHtml(sourceCmd)}</code>
              <button class="copy-btn" type="button" data-copy-text="${escapeHtml(sourceCmd)}">Copy</button>
            </div>
            <p class="download-note">
              Installs prerequisites, fetches the matching <code>llama-server</code> sidecar, builds Sourcework, and launches it (~10&ndash;15 min on first build; Windows: double-click <code>scripts\\setup\\setup.cmd</code>).
            </p>
          </div>
        </div>
      </div>
    </section>

    <section class="showcase" id="screenshots" aria-label="Application screenshots">
      <div class="container">
        <div class="showcase-tabs" role="tablist" aria-label="Workspace views">
          ${tabsHtml}
        </div>
        <div class="showcase-frame">
          ${panelsHtml}
        </div>
      </div>
    </section>

    <section class="section" id="workflows">
      <div class="container">
        <div class="section-head">
          <p class="section-label">Core workflows</p>
          <h2>Built around local files, verifiable sources, and uninterrupted reading.</h2>
          <p class="section-intro">
            Everything stays in a single local SQLite database and file library on your machine. No account, no cloud sync required, and no product telemetry.
          </p>
        </div>

        <div class="workflow-grid">
          <article class="workflow-item">
            <p class="workflow-num">01</p>
            <h3>Cited search &amp; branching tangents</h3>
            <p>
              Import PDFs, Markdown, Office docs, web snapshots, audio transcripts, or folders. Hybrid USearch HNSW + SQLite FTS5 retrieval grounds replies with clickable citations. Highlight any phrase in a reply — or lines in Explorer — and press <code>T</code> to open a side tangent without derailing the main thread.
            </p>
          </article>
          <article class="workflow-item">
            <p class="workflow-num">02</p>
            <h3>Code Explorer &amp; Git Review</h3>
            <p>
              Index local repositories without arbitrary file caps, inspect working-tree diffs or GitHub/GitLab pull requests with pure-Rust <code>gix</code> and <code>imara-diff</code>, apply domain Lenses, edit files inline, and discuss specific hunks with a diff-grounded assistant.
            </p>
          </article>
          <article class="workflow-item">
            <p class="workflow-num">03</p>
            <h3>Local inference or your own providers</h3>
            <p>
              Runs fully offline with a bundled <code>llama-server</code> sidecar (Metal, Vulkan, CUDA, or CPU) plus on-device Whisper transcription and Kokoro speech via <code>candle</code>. Or connect to Ollama, a self-hosted <code>llama.cpp</code> server, Anthropic Claude, OpenAI, or Google Gemini.
            </p>
          </article>
          <article class="workflow-item">
            <p class="workflow-num">04</p>
            <h3>Learning Studio &amp; Journal</h3>
            <p>
              Generate structured courses, coding exercises (run in Wasmtime/QuickJS sandboxes), spaced-recall flashcards, and mock interviews directly from your own documents. Keep daily notes in Journal with optional plain Markdown mirroring to disk.
            </p>
          </article>
        </div>
      </div>
    </section>

    <section class="section" id="compare">
      <div class="container">
        <div class="section-head">
          <p class="section-label">Where it fits</p>
          <h2>How Sourcework compares</h2>
          <p class="section-intro">
            Sourcework is not trying to replace a full IDE or Obsidian&rsquo;s plugin ecosystem. It focuses on local hybrid retrieval with verifiable citations, side-by-side reading and code review, and zero-Python/zero-Docker offline setup.
          </p>
        </div>

        <div class="table-wrap">
          <table class="data-table">
            <thead>
              <tr>
                <th>Capability</th>
                <th>Sourcework</th>
                <th>NotebookLM</th>
                <th>Obsidian</th>
                <th>AnythingLLM</th>
              </tr>
            </thead>
            <tbody>
              <tr>
                <th>Runs fully offline, no account</th>
                <td class="col-sourcework">Yes (default)</td>
                <td>No (cloud only)</td>
                <td>Yes (notes); AI via plugins</td>
                <td>Yes</td>
              </tr>
              <tr>
                <th>Runtime footprint</th>
                <td class="col-sourcework">Native Rust + Tauri + llama-server</td>
                <td>Web app</td>
                <td>Electron</td>
                <td>Electron / Docker + Node</td>
              </tr>
              <tr>
                <th>Hybrid vector + FTS5 with clickable citations</th>
                <td class="col-sourcework">Built in</td>
                <td>Cloud citations</td>
                <td>Third-party plugins</td>
                <td>Built in</td>
              </tr>
              <tr>
                <th>Branching tangents from replies &amp; code lines</th>
                <td class="col-sourcework">Built in</td>
                <td>No</td>
                <td>No</td>
                <td>No</td>
              </tr>
              <tr>
                <th>Git diff &amp; PR/MR review + inline edit</th>
                <td class="col-sourcework">Built in (gix + imara-diff)</td>
                <td>No</td>
                <td>No</td>
                <td>No</td>
              </tr>
              <tr>
                <th>License</th>
                <td class="col-sourcework">MIT (open source)</td>
                <td>Proprietary</td>
                <td>Proprietary (free personal)</td>
                <td>MIT</td>
              </tr>
            </tbody>
          </table>
        </div>
      </div>
    </section>

    <section class="section" id="architecture">
      <div class="container">
        <div class="section-head">
          <p class="section-label">Under the hood</p>
          <h2>Architecture &amp; stack</h2>
          <p class="section-intro">
            In development for about two years, structured as a 19-crate Rust workspace with strict layer boundaries enforced by a custom <code>syn</code> AST checker and a reproducible retrieval evaluation harness.
          </p>
        </div>

        <dl class="spec-list">
          <div class="spec-row">
            <dt>Desktop shell &amp; UI</dt>
            <dd>Rust + Tauri v2, React 19, TypeScript, CodeMirror 6</dd>
          </div>
          <div class="spec-row">
            <dt>Storage &amp; hybrid retrieval</dt>
            <dd>SQLite FTS5 + USearch HNSW + reranking, evaluated in <code>evals/</code></dd>
          </div>
          <div class="spec-row">
            <dt>Local LLM &amp; embeddings</dt>
            <dd>Bundled <code>llama-server</code> (Metal / Vulkan / CUDA / CPU) + OpenAI-compatible remote servers</dd>
          </div>
          <div class="spec-row">
            <dt>On-device audio</dt>
            <dd>Whisper speech-to-text and Kokoro text-to-speech via Rust <code>candle</code></dd>
          </div>
          <div class="spec-row">
            <dt>Git &amp; diff engine</dt>
            <dd>Pure-Rust <code>gix</code> and <code>imara-diff</code> (no libgit2, no shelling out)</dd>
          </div>
          <div class="spec-row">
            <dt>Sandboxed exercises &amp; sync</dt>
            <dd>Wasmtime / QuickJS sandboxes for Studio; standalone E2EE <code>sourcework-sync</code> crate</dd>
          </div>
        </dl>

        <p class="download-note" style="margin-top:16px">
          Want to inspect the code or pick up a starter task? Check
          <a href="${REPO_URL}/blob/main/CONTRIBUTING.md" target="_blank" rel="noopener noreferrer">CONTRIBUTING.md</a>,
          browse <a href="${REPO_URL}/labels/good%20first%20issue" target="_blank" rel="noopener noreferrer">good first issues</a>,
          or see the <a href="${basePath}docs/faq/#what-leaves-my-computer">privacy FAQ</a> for a complete list of every networked feature.
        </p>
      </div>
    </section>

    <section class="section" id="docs">
      <div class="container">
        <div class="section-head">
          <p class="section-label">Documentation</p>
          <h2>User guides</h2>
          <p class="section-intro">
            Built directly from <code>docs/user/</code> in the repository so the website and repo docs never drift apart.
          </p>
        </div>

        <div class="docs-cards">
          ${docCardsHtml}
        </div>
      </div>
    </section>

    <div class="lightbox" data-lightbox hidden role="dialog" aria-modal="true" aria-label="Full-size screenshot">
      <div class="lightbox-inner">
        <img alt="" data-lightbox-img>
        <div class="lightbox-bar">
          <span data-lightbox-caption></span>
          <button class="lightbox-close" type="button" data-lightbox-close>Close (Esc)</button>
        </div>
      </div>
    </div>`;

  return renderLayout({
    title: 'Sourcework — Local-first AI knowledge base and code workbench',
    description:
      'Open-source (MIT) offline desktop knowledge base, cited chat with branching tangents, Git diff review, and Learning Studio in Rust & Tauri.',
    canonicalPath: '',
    basePath,
    activeNav: 'home',
    body,
  });
}

function renderDocPage(page, index, basePath) {
  const mdPath = path.join(repoRoot, 'docs', 'user', page.file);
  const raw = fs.readFileSync(mdPath, 'utf8');
  const { title, html } = renderMarkdown(raw, basePath);

  const sidebarItems = DOC_PAGES.map((p) => {
    const href = p.slug ? `${basePath}docs/${p.slug}/` : `${basePath}docs/`;
    const current = p.file === page.file ? ' aria-current="page"' : '';
    return `<li><a href="${href}"${current}>${escapeHtml(p.navTitle)}</a></li>`;
  }).join('\n          ');

  const prev = index > 0 ? DOC_PAGES[index - 1] : null;
  const next = index < DOC_PAGES.length - 1 ? DOC_PAGES[index + 1] : null;
  const docHref = (p) => (p.slug ? `${basePath}docs/${p.slug}/` : `${basePath}docs/`);

  const body = `    <div class="container docs-shell">
      <aside class="docs-sidebar" aria-label="Documentation navigation">
        <p class="docs-sidebar-title">User Docs</p>
        <ul class="docs-nav">
          ${sidebarItems}
        </ul>
      </aside>
      <article class="prose">
${html}
        <nav class="docs-pager" aria-label="Adjacent pages">
          <div>${prev ? `<a href="${docHref(prev)}">&larr; ${escapeHtml(prev.navTitle)}</a>` : ''}</div>
          <div>${next ? `<a href="${docHref(next)}">${escapeHtml(next.navTitle)} &rarr;</a>` : ''}</div>
        </nav>
        <p class="docs-edit">
          Source: <a href="${REPO_URL}/blob/main/docs/user/${page.file}" target="_blank" rel="noopener noreferrer">docs/user/${page.file}</a>
        </p>
      </article>
    </div>`;

  const canonicalPath = page.slug ? `docs/${page.slug}/` : 'docs/';
  return renderLayout({
    title: `${title} — Sourcework Docs`,
    description: page.summary,
    canonicalPath,
    basePath,
    activeNav: 'docs',
    body,
  });
}

function renderNotFoundPage(basePath) {
  const body = `    <section class="hero">
      <div class="container">
        <p class="eyebrow">404</p>
        <h1>Page not found.</h1>
        <p class="hero-lead">The page you requested does not exist on this site.</p>
        <div class="download-row">
          <a class="btn-primary" href="${basePath}">Back to Sourcework</a>
          <a class="btn-secondary" href="${basePath}docs/">Browse Docs</a>
        </div>
      </div>
    </section>`;

  return renderLayout({
    title: 'Page not found — Sourcework',
    description: 'Page not found on the Sourcework documentation site.',
    canonicalPath: '404.html',
    basePath,
    activeNav: '',
    body,
  });
}

function verifyBuiltSite(outDir, basePath) {
  const htmlFiles = [];
  const walk = (dir) => {
    for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
      const full = path.join(dir, entry.name);
      if (entry.isDirectory()) walk(full);
      else if (entry.name.endsWith('.html')) htmlFiles.push(full);
    }
  };
  walk(outDir);

  const idsByFile = new Map();
  for (const file of htmlFiles) {
    const content = fs.readFileSync(file, 'utf8');
    const ids = new Set();
    for (const m of content.matchAll(/\bid="([^"]+)"/g)) {
      ids.add(m[1]);
    }
    idsByFile.set(file, ids);
  }

  const errors = [];
  const resolveLocal = (fromFile, target) => {
    const clean = target.split('?')[0];
    const [pathPart, hashPart] = clean.split('#');
    let targetFile = fromFile;
    if (pathPart) {
      let rel;
      if (pathPart.startsWith(basePath)) {
        rel = pathPart.slice(basePath.length);
      } else if (pathPart.startsWith('/')) {
        errors.push(`${path.relative(outDir, fromFile)}: root-relative link outside basePath "${target}"`);
        return;
      } else {
        rel = path.posix.normalize(path.posix.join(path.relative(outDir, path.dirname(fromFile)), pathPart));
      }
      const candidate = path.join(outDir, rel);
      if (fs.existsSync(candidate) && fs.statSync(candidate).isFile()) {
        targetFile = candidate;
      } else if (fs.existsSync(path.join(candidate, 'index.html'))) {
        targetFile = path.join(candidate, 'index.html');
      } else {
        errors.push(`${path.relative(outDir, fromFile)}: broken local target "${target}"`);
        return;
      }
    }
    if (hashPart) {
      const ids = idsByFile.get(targetFile);
      if (!ids || !ids.has(hashPart)) {
        errors.push(
          `${path.relative(outDir, fromFile)}: missing anchor "#${hashPart}" in ${path.relative(outDir, targetFile)}`,
        );
      }
    }
  };

  for (const file of htmlFiles) {
    const content = fs.readFileSync(file, 'utf8');
    for (const m of content.matchAll(/\b(?:href|src|data-zoom-src)="([^"]*)"/g)) {
      const target = m[1].trim();
      if (!target || target.startsWith('http://') || target.startsWith('https://') || target.startsWith('mailto:')) {
        continue;
      }
      resolveLocal(file, target);
    }
  }

  return { pageCount: htmlFiles.length, errors };
}

function main() {
  const opts = parseArgs(process.argv.slice(2));
  const release = loadRelease(opts.releaseJson);

  fs.rmSync(opts.outDir, { recursive: true, force: true });
  fs.mkdirSync(path.join(opts.outDir, 'assets', 'screenshots'), { recursive: true });

  // Copy static assets
  fs.copyFileSync(path.join(repoRoot, 'public', 'favicon.svg'), path.join(opts.outDir, 'assets', 'favicon.svg'));
  fs.copyFileSync(path.join(__dirname, 'src', 'styles.css'), path.join(opts.outDir, 'assets', 'styles.css'));
  fs.copyFileSync(path.join(__dirname, 'src', 'site.js'), path.join(opts.outDir, 'assets', 'site.js'));

  const screenshotsDir = path.join(repoRoot, 'docs', 'screenshots');
  for (const shot of SCREENSHOTS) {
    fs.copyFileSync(
      path.join(screenshotsDir, shot.file),
      path.join(opts.outDir, 'assets', 'screenshots', shot.file),
    );
  }

  const demoVideoPath = path.join(screenshotsDir, 'demo.mp4');
  const hasDemoVideo = fs.existsSync(demoVideoPath);
  if (hasDemoVideo) {
    fs.copyFileSync(demoVideoPath, path.join(opts.outDir, 'assets', 'screenshots', 'demo.mp4'));
  }

  // Prevent GitHub Pages Jekyll processing
  fs.writeFileSync(path.join(opts.outDir, '.nojekyll'), '');

  // Render landing page & 404
  fs.writeFileSync(path.join(opts.outDir, 'index.html'), renderHomePage(opts.basePath, release, hasDemoVideo));
  fs.writeFileSync(path.join(opts.outDir, '404.html'), renderNotFoundPage(opts.basePath));

  // Render docs pages
  DOC_PAGES.forEach((page, index) => {
    const destDir = page.slug ? path.join(opts.outDir, 'docs', page.slug) : path.join(opts.outDir, 'docs');
    fs.mkdirSync(destDir, { recursive: true });
    fs.writeFileSync(path.join(destDir, 'index.html'), renderDocPage(page, index, opts.basePath));
  });

  const { pageCount, errors } = verifyBuiltSite(opts.outDir, opts.basePath);
  if (errors.length > 0) {
    console.error(`Site link verification failed (${errors.length} error(s)):`);
    for (const err of errors) console.error(`  - ${err}`);
    process.exit(1);
  }

  console.log(
    `Built Sourcework site (${pageCount} HTML pages, release ${release.tagName}, basePath=${opts.basePath}) -> ${path.relative(repoRoot, opts.outDir)}`,
  );
}

main();
