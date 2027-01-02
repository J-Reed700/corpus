import type { HighlighterCore, LanguageRegistration, ThemeRegistration, ThemedToken } from 'shiki/core';

/**
 * Custom TextMate themes tuned to Sourcework's Atelier Obsidian (dark) and
 * Archival Paper (light) palettes, matching `src/lib/code/code.css`.
 */
const ATELIER_DARK: ThemeRegistration = {
  name: 'sourcework-atelier-dark',
  type: 'dark',
  fg: '#ebe6de',
  bg: 'transparent',
  tokenColors: [
    { scope: ['comment', 'punctuation.definition.comment'], settings: { foreground: '#8c857d', fontStyle: 'italic' } },
    { scope: ['keyword', 'storage.type', 'storage.modifier'], settings: { foreground: '#e89c74' } },
    { scope: ['entity.name.function', 'support.function', 'meta.function-call'], settings: { foreground: '#e8ca8c' } },
    { scope: ['entity.name.type', 'entity.name.class', 'support.type', 'support.class', 'storage.type.primitive'], settings: { foreground: '#7ed4b6' } },
    { scope: ['variable.other.property', 'meta.object-literal.key', 'support.type.property-name'], settings: { foreground: '#80c9d8' } },
    { scope: ['entity.name.tag'], settings: { foreground: '#f09bb2' } },
    { scope: ['string', 'string.quoted'], settings: { foreground: '#a3d69c' } },
    { scope: ['constant.numeric', 'constant.language', 'constant.character'], settings: { foreground: '#d4a6e6' } },
    { scope: ['string.regexp'], settings: { foreground: '#f69d8a' } },
    { scope: ['punctuation', 'meta.brace'], settings: { foreground: '#9ea6b2' } },
  ],
};

const ATELIER_LIGHT: ThemeRegistration = {
  name: 'sourcework-atelier-light',
  type: 'light',
  fg: '#1c1916',
  bg: 'transparent',
  tokenColors: [
    { scope: ['comment', 'punctuation.definition.comment'], settings: { foreground: '#736c65', fontStyle: 'italic' } },
    { scope: ['keyword', 'storage.type', 'storage.modifier'], settings: { foreground: '#9e3f24' } },
    { scope: ['entity.name.function', 'support.function', 'meta.function-call'], settings: { foreground: '#2c5282' } },
    { scope: ['entity.name.type', 'entity.name.class', 'support.type', 'support.class', 'storage.type.primitive'], settings: { foreground: '#166b5b' } },
    { scope: ['variable.other.property', 'meta.object-literal.key', 'support.type.property-name'], settings: { foreground: '#1f6070' } },
    { scope: ['entity.name.tag'], settings: { foreground: '#9c2d58' } },
    { scope: ['string', 'string.quoted'], settings: { foreground: '#3b6b3e' } },
    { scope: ['constant.numeric', 'constant.language', 'constant.character'], settings: { foreground: '#7a428c' } },
    { scope: ['string.regexp'], settings: { foreground: '#ab3128' } },
    { scope: ['punctuation', 'meta.brace'], settings: { foreground: '#5b636e' } },
  ],
};

type LangLoader = () => Promise<{ default: LanguageRegistration | LanguageRegistration[] }>;

const LANG_LOADERS: Record<string, LangLoader> = {
  bash: () => import('@shikijs/langs/bash'),
  c: () => import('@shikijs/langs/c'),
  cpp: () => import('@shikijs/langs/cpp'),
  csharp: () => import('@shikijs/langs/csharp'),
  css: () => import('@shikijs/langs/css'),
  go: () => import('@shikijs/langs/go'),
  html: () => import('@shikijs/langs/html'),
  ini: () => import('@shikijs/langs/ini'),
  java: () => import('@shikijs/langs/java'),
  javascript: () => import('@shikijs/langs/javascript'),
  json: () => import('@shikijs/langs/json'),
  markdown: () => import('@shikijs/langs/markdown'),
  python: () => import('@shikijs/langs/python'),
  rust: () => import('@shikijs/langs/rust'),
  scss: () => import('@shikijs/langs/scss'),
  sql: () => import('@shikijs/langs/sql'),
  // Its own grammar: read as plain TypeScript, an apostrophe in JSX text opens a string.
  tsx: () => import('@shikijs/langs/tsx'),
  typescript: () => import('@shikijs/langs/typescript'),
  xml: () => import('@shikijs/langs/xml'),
  yaml: () => import('@shikijs/langs/yaml'),
};

const LANG_ALIASES: Record<string, string> = {
  sh: 'bash',
  shell: 'bash',
  zsh: 'bash',
  js: 'javascript',
  jsx: 'javascript',
  mjs: 'javascript',
  cjs: 'javascript',
  ts: 'typescript',
  py: 'python',
  rs: 'rust',
  md: 'markdown',
  cs: 'csharp',
  'c++': 'cpp',
  'c#': 'csharp',
  yml: 'yaml',
  toml: 'ini',
};

let highlighterPromise: Promise<HighlighterCore> | null = null;
const loadedLangs = new Set<string>();

function resolveLanguage(language: string | undefined): string | null {
  if (!language) return null;
  const normalized = language.trim().toLowerCase();
  const canonical = LANG_ALIASES[normalized] ?? normalized;
  return canonical in LANG_LOADERS ? canonical : null;
}

async function getHighlighter(): Promise<HighlighterCore> {
  if (!highlighterPromise) {
    highlighterPromise = (async () => {
      const [{ createHighlighterCore }, { createJavaScriptRegexEngine }] = await Promise.all([
        import('shiki/core'),
        import('shiki/engine/javascript'),
      ]);
      return createHighlighterCore({
        themes: [ATELIER_DARK, ATELIER_LIGHT],
        langs: [],
        engine: createJavaScriptRegexEngine(),
      });
    })();
  }
  return highlighterPromise;
}

export interface HighlightedToken {
  content: string;
  color?: string;
  fontStyle?: number;
}

/**
 * Tokenizes code into themed lines using Shiki's pure-JS engine with
 * on-demand grammar loading. Returns `null` when the language is unsupported
 * or highlighting fails, allowing callers to fall back to plain monospace lines.
 */
export async function highlightCodeLines(
  code: string,
  language: string | undefined,
  theme: 'dark' | 'light',
): Promise<HighlightedToken[][] | null> {
  const canonical = resolveLanguage(language);
  if (!canonical) return null;

  try {
    const highlighter = await getHighlighter();
    if (!loadedLangs.has(canonical)) {
      const loader = LANG_LOADERS[canonical];
      if (!loader) return null;
      const mod = await loader();
      await highlighter.loadLanguage(mod.default);
      loadedLangs.add(canonical);
    }

    const themeName = theme === 'dark' ? 'sourcework-atelier-dark' : 'sourcework-atelier-light';
    const { tokens } = highlighter.codeToTokens(code, {
      lang: canonical,
      theme: themeName,
    });
    return tokens.map((line: ThemedToken[]) =>
      line.map((tok) => ({
        content: tok.content,
        color: tok.color,
        fontStyle: tok.fontStyle,
      })),
    );
  } catch {
    return null;
  }
}
