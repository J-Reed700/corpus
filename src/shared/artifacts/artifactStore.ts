import { create } from 'zustand';

export type ArtifactKind = 'code' | 'svg' | 'markdown';

export interface ChatArtifact {
  id: string;
  title: string;
  language: string;
  code: string;
  kind: ArtifactKind;
}

export const ARTIFACT_DEFAULT_WIDTH = 500;
export const ARTIFACT_MIN_WIDTH = 360;
export const ARTIFACT_MAX_WIDTH = 860;
export const ARTIFACT_MIN_CHAT_WIDTH = 480;

const WIDTH_STORAGE_KEY = 'chat.artifactPane.width';

function readStoredWidth(): number {
  try {
    const parsed = Number(localStorage.getItem(WIDTH_STORAGE_KEY));
    if (Number.isFinite(parsed) && parsed >= ARTIFACT_MIN_WIDTH && parsed <= ARTIFACT_MAX_WIDTH) {
      return parsed;
    }
  } catch {
    // Preference only.
  }
  return ARTIFACT_DEFAULT_WIDTH;
}

function writeStoredWidth(width: number): void {
  try {
    localStorage.setItem(WIDTH_STORAGE_KEY, String(Math.round(width)));
  } catch {
    // Preference only.
  }
}

export function inferArtifactKind(language: string | null | undefined, code: string): ArtifactKind {
  const normalized = (language ?? '').trim().toLowerCase();
  if (normalized === 'svg' || (normalized === 'xml' && /<svg[\s>]/i.test(code))) {
    return 'svg';
  }
  if (normalized === 'md' || normalized === 'markdown') {
    return 'markdown';
  }
  return 'code';
}

export function defaultArtifactTitle(language: string | null | undefined): string {
  const normalized = (language ?? '').trim().toLowerCase();
  if (!normalized) return 'Code snippet';
  const labels: Record<string, string> = {
    rs: 'Rust snippet',
    rust: 'Rust snippet',
    ts: 'TypeScript snippet',
    tsx: 'TSX snippet',
    typescript: 'TypeScript snippet',
    js: 'JavaScript snippet',
    jsx: 'JSX snippet',
    javascript: 'JavaScript snippet',
    py: 'Python snippet',
    python: 'Python snippet',
    sql: 'SQL query',
    json: 'JSON document',
    yaml: 'YAML config',
    yml: 'YAML config',
    toml: 'TOML config',
    sh: 'Shell script',
    bash: 'Shell script',
    css: 'Stylesheet',
    html: 'HTML snippet',
    svg: 'SVG graphic',
    md: 'Markdown note',
    markdown: 'Markdown note',
  };
  return labels[normalized] ?? `${normalized.toUpperCase()} snippet`;
}

interface ArtifactState {
  artifact: ChatArtifact | null;
  width: number;
  paneCount: number;
  open: (input: { code: string; language?: string | null; title?: string }) => void;
  close: () => void;
  setWidth: (width: number) => void;
  registerPane: () => () => void;
}

let artifactSeq = 0;

export const useArtifactStore = create<ArtifactState>((set) => ({
  artifact: null,
  width: readStoredWidth(),
  paneCount: 0,

  open: ({ code, language, title }) => {
    const normalizedLang = (language ?? '').trim().toLowerCase() || 'text';
    artifactSeq += 1;
    set({
      artifact: {
        id: `artifact-${artifactSeq}`,
        title: title?.trim() || defaultArtifactTitle(language),
        language: normalizedLang,
        code,
        kind: inferArtifactKind(language, code),
      },
    });
  },

  close: () => set({ artifact: null }),

  setWidth: (width) => {
    const clamped = Math.min(ARTIFACT_MAX_WIDTH, Math.max(ARTIFACT_MIN_WIDTH, width));
    writeStoredWidth(clamped);
    set({ width: clamped });
  },

  registerPane: () => {
    set((state) => ({ paneCount: state.paneCount + 1 }));
    return () => {
      set((state) => ({ paneCount: Math.max(0, state.paneCount - 1) }));
    };
  },
}));
