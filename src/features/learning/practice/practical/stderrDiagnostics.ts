import { lintGutter, linter, type Diagnostic } from '@codemirror/lint';

import type { Extension } from '@codemirror/state';

export interface CodeDiagnostic {
  /** Parsed file path or filename, or null when stderr did not include a filename. */
  file: string | null;
  /** 1-based line number. */
  line: number;
  /** Optional 1-based column number. */
  column: number | null;
  severity: 'error' | 'warning';
  message: string;
  /** Raw source runtime label (python, node, rust, or stderr). */
  source: 'python' | 'node' | 'rust' | 'stderr';
}

const PYTHON_FILE_RE = /^\s*File\s+"([^"]+)",\s+line\s+(\d+)/;
const PYTHON_ERROR_RE = /^([A-Za-z_][\w.]*(?:Error|Exception|Warning)):\s*(.+)$/;
const PYTHON_CARET_RE = /^(\s*)\^+/;

const RUST_HEADER_RE = /^(error|warning)(?:\[([A-Z]\d+)\])?:\s*(.+)$/;
const RUST_LOC_RE = /^\s*-->\s+(.+?):(\d+):(\d+)\s*$/;

const TS_DIAG_RE = /^([^\s(]+)\((\d+),(\d+)\):\s*(error|warning)\s+([A-Z]+\d+):\s*(.+)$/;
const NODE_STACK_RE = /^\s*at\s+(?:.+?\s+\()?(.+?):(\d+):(\d+)\)?\s*$/;
const NODE_DIRECT_RE = /^([^\s:]+\.(?:[cm]?[jt]sx?|py|rs)):(\d+)(?::(\d+))?\s*$/;
const JS_ERROR_HEAD_RE = /^([A-Za-z_][\w$]*(?:Error|Exception)):\s*(.+)$/;

function normalizePath(path: string): string {
  return path.replace(/\\/g, '/').replace(/^\.\//, '').trim();
}

function basename(path: string): string {
  const normalized = normalizePath(path);
  const slash = normalized.lastIndexOf('/');
  return slash >= 0 ? normalized.slice(slash + 1) : normalized;
}

/**
 * Parses Python, Node/JS/TS, and Rust compiler/runtime stderr tracebacks into
 * structured line/column diagnostics suitable for `@codemirror/lint` and
 * clickable error pills.
 */
export function parseStderrDiagnostics(stderr: string | null | undefined): CodeDiagnostic[] {
  if (!stderr?.trim()) return [];
  const lines = stderr.replace(/\r\n?/g, '\n').split('\n');
  const results: CodeDiagnostic[] = [];
  const seen = new Set<string>();

  const push = (diag: CodeDiagnostic) => {
    if (!Number.isFinite(diag.line) || diag.line < 1) return;
    const key = `${diag.file ?? ''}:${diag.line}:${diag.column ?? ''}:${diag.message}`;
    if (seen.has(key)) return;
    seen.add(key);
    results.push(diag);
  };

  // 1. Rust compiler diagnostics (`error[E0382]: ...` followed by `--> path:line:col`)
  for (let i = 0; i < lines.length; i++) {
    const header = RUST_HEADER_RE.exec(lines[i]);
    if (!header) continue;
    const severity = header[1] === 'warning' ? 'warning' : 'error';
    const code = header[2] ? `[${header[2]}] ` : '';
    const message = `${code}${header[3].trim()}`;
    for (let j = i + 1; j < Math.min(lines.length, i + 5); j++) {
      const loc = RUST_LOC_RE.exec(lines[j]);
      if (loc) {
        push({
          file: normalizePath(loc[1]),
          line: Number(loc[2]),
          column: Number(loc[3]),
          severity,
          message,
          source: 'rust',
        });
        break;
      }
    }
  }

  // 2. Python tracebacks & SyntaxErrors (`File "main.py", line 12`)
  let lastPythonError: string | null = null;
  for (let i = lines.length - 1; i >= 0; i--) {
    const match = PYTHON_ERROR_RE.exec(lines[i].trim());
    if (match) {
      lastPythonError = `${match[1]}: ${match[2].trim()}`;
      break;
    }
  }
  for (let i = 0; i < lines.length; i++) {
    const match = PYTHON_FILE_RE.exec(lines[i]);
    if (!match) continue;
    const file = normalizePath(match[1]);
    const lineNum = Number(match[2]);
    let column: number | null = null;
    // Check for caret indicator two lines down (typical for SyntaxError)
    const caretLine = lines[i + 2];
    if (caretLine) {
      const caret = PYTHON_CARET_RE.exec(caretLine);
      if (caret) {
        const codeLine = lines[i + 1] ?? '';
        const leadingTrim = codeLine.length - codeLine.trimStart().length;
        column = Math.max(1, caret[1].length - leadingTrim + 1);
      }
    }
    push({
      file: file === '<stdin>' || file === '<string>' ? null : file,
      line: lineNum,
      column,
      severity: 'error',
      message: lastPythonError ?? `Error on line ${lineNum}`,
      source: 'python',
    });
  }

  // 3. TypeScript / tsc diagnostics (`file.ts(12,5): error TS2322: ...`)
  for (const rawLine of lines) {
    const ts = TS_DIAG_RE.exec(rawLine.trim());
    if (ts) {
      push({
        file: normalizePath(ts[1]),
        line: Number(ts[2]),
        column: Number(ts[3]),
        severity: ts[4] === 'warning' ? 'warning' : 'error',
        message: `${ts[5]}: ${ts[6].trim()}`,
        source: 'node',
      });
    }
  }

  // 4. Node / JS stack traces & direct `file.js:12` headers
  let currentJsError: string | null = null;
  for (let i = 0; i < lines.length; i++) {
    const trimmed = lines[i].trim();
    const head = JS_ERROR_HEAD_RE.exec(trimmed);
    if (head && !PYTHON_ERROR_RE.test(trimmed)) {
      currentJsError = `${head[1]}: ${head[2].trim()}`;
      continue;
    }
    // Check Python-style error headline too (TypeError, ReferenceError, SyntaxError are shared)
    const sharedHead = PYTHON_ERROR_RE.exec(trimmed);
    if (sharedHead) {
      currentJsError = `${sharedHead[1]}: ${sharedHead[2].trim()}`;
    }

    const direct = NODE_DIRECT_RE.exec(trimmed);
    if (direct && !lines[i].startsWith('  File ')) {
      const nextErr = lines
        .slice(i + 1, i + 6)
        .map((l) => l.trim())
        .find((l) => JS_ERROR_HEAD_RE.test(l) || PYTHON_ERROR_RE.test(l));
      push({
        file: normalizePath(direct[1]),
        line: Number(direct[2]),
        column: direct[3] ? Number(direct[3]) : null,
        severity: 'error',
        message: nextErr ?? currentJsError ?? `Error on line ${direct[2]}`,
        source: 'node',
      });
      continue;
    }

    const stack = NODE_STACK_RE.exec(lines[i]);
    if (stack) {
      const rawFile = normalizePath(stack[1]);
      if (rawFile.startsWith('node:') || rawFile.includes('node_modules/')) continue;
      push({
        file: rawFile,
        line: Number(stack[2]),
        column: Number(stack[3]),
        severity: 'error',
        message: currentJsError ?? `Error on line ${stack[2]}`,
        source: 'node',
      });
    }
  }

  return results;
}

/** Filters parsed diagnostics to those belonging to `filePath` (matching exact path, suffix, basename, or fileless stderr). */
export function diagnosticsForFile(
  diagnostics: readonly CodeDiagnostic[],
  filePath: string,
): CodeDiagnostic[] {
  if (diagnostics.length === 0) return [];
  const target = normalizePath(filePath);
  const targetBase = basename(target);
  return diagnostics.filter((diag) => {
    if (!diag.file) return true;
    const candidate = normalizePath(diag.file);
    if (candidate === target) return true;
    if (target && (candidate.endsWith(`/${target}`) || target.endsWith(`/${candidate}`))) return true;
    return targetBase !== '' && basename(candidate) === targetBase;
  });
}

/**
 * Builds a `@codemirror/lint` extension (squiggly range underlines + gutter markers)
 * from parsed diagnostics for the active editor file.
 */
export function createStderrLintExtension(diagnostics: readonly CodeDiagnostic[]): Extension | null {
  if (diagnostics.length === 0) return null;
  const source = linter(
    (view) => {
      const { doc } = view.state;
      if (doc.lines === 0) return [];
      const mapped: Diagnostic[] = [];
      for (const item of diagnostics) {
        const lineNum = Math.min(Math.max(1, item.line), doc.lines);
        const line = doc.line(lineNum);
        const colOffset = item.column != null ? Math.min(Math.max(0, item.column - 1), line.length) : 0;
        const from = line.from + colOffset;
        const to = line.to > from ? line.to : Math.min(doc.length, from + 1);
        mapped.push({
          from,
          to: Math.max(from, to),
          severity: item.severity,
          message: item.message,
          source: item.source,
        });
      }
      return mapped;
    },
    { delay: 0 },
  );
  return [source, lintGutter()];
}
