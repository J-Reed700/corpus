import { foldedRanges, unfoldEffect } from '@codemirror/language';
import { EditorSelection, StateEffect, StateField, type Extension } from '@codemirror/state';
import { EditorView, keymap, showPanel, type Panel, type ViewUpdate } from '@codemirror/view';

import { icon, icons } from './icons';

export interface LineTarget {
  line: number;
  col: number;
}

/**
 * Parses a Go-to-Line input such as `"42"` or `"42:10"` into a clamped
 * 1-based `{ line, col }` target. Returns `null` when the input is empty or malformed.
 */
export function parseLineTarget(raw: string, maxLine: number): LineTarget | null {
  const trimmed = raw.trim();
  if (!trimmed) return null;
  const match = /^(\d+)(?::(\d+))?$/.exec(trimmed);
  if (!match) return null;
  const parsedLine = Number.parseInt(match[1] ?? '', 10);
  const parsedCol = match[2] ? Number.parseInt(match[2], 10) : 1;
  if (!Number.isFinite(parsedLine) || parsedLine < 1) return null;
  const clampedLine = Math.max(1, Math.min(parsedLine, Math.max(1, maxLine)));
  const clampedCol = Number.isFinite(parsedCol) && parsedCol >= 1 ? parsedCol : 1;
  return { line: clampedLine, col: clampedCol };
}

const setGotoLineOpen = StateEffect.define<boolean>();

const gotoLineOpenField = StateField.define<boolean>({
  create: () => false,
  update(open, tr) {
    for (const effect of tr.effects) {
      if (effect.is(setGotoLineOpen)) return effect.value;
    }
    return open;
  },
  provide: (field) =>
    showPanel.from(field, (open) => (open ? (view) => new GotoLineBar(view) : null)),
});

/** Opens the Go-to-Line bar (`⌘G` / `Ctrl+G`) and focuses its input. */
export function openGotoLine(view: EditorView): boolean {
  if (!view.state.field(gotoLineOpenField, false)) {
    view.dispatch({ effects: setGotoLineOpen.of(true) });
  }
  const input = view.dom.querySelector<HTMLInputElement>('.cm-goto-line-input');
  input?.focus();
  input?.select();
  return true;
}

/** Closes the Go-to-Line bar and returns focus to the editor. */
export function closeGotoLine(view: EditorView): boolean {
  if (!view.state.field(gotoLineOpenField, false)) return false;
  view.dispatch({ effects: setGotoLineOpen.of(false) });
  view.focus();
  return true;
}

function jumpToTarget(view: EditorView, target: LineTarget): void {
  const line = view.state.doc.line(Math.max(1, Math.min(target.line, view.state.doc.lines)));
  const pos = Math.min(line.from + Math.max(0, target.col - 1), line.to);
  const effects: StateEffect<unknown>[] = [EditorView.scrollIntoView(pos, { y: 'center' })];

  // Unfold any collapsed code fold that hides the destination position.
  foldedRanges(view.state).between(pos, pos, (from, to) => {
    effects.push(unfoldEffect.of({ from, to }));
  });

  view.dispatch({
    selection: EditorSelection.cursor(pos),
    effects: [...effects, setGotoLineOpen.of(false)],
  });
  view.focus();
}

class GotoLineBar implements Panel {
  readonly dom: HTMLElement;
  readonly top = true;
  private readonly field: HTMLElement;
  private readonly input: HTMLInputElement;
  private readonly hint: HTMLElement;

  constructor(private readonly view: EditorView) {
    const currentLine = view.state.doc.lineAt(view.state.selection.main.head).number;

    this.input = document.createElement('input');
    this.input.className = 'cm-find-input cm-goto-line-input';
    this.input.type = 'text';
    this.input.inputMode = 'numeric';
    this.input.placeholder = `Line[:col] (1–${view.state.doc.lines})`;
    this.input.value = String(currentLine);
    this.input.spellcheck = false;
    this.input.setAttribute('aria-label', 'Go to line');
    this.input.addEventListener('input', () => this.render());

    this.hint = document.createElement('span');
    this.hint.className = 'cm-goto-line-hint';

    this.field = document.createElement('label');
    this.field.className = 'cm-find-field cm-goto-line-field';
    this.field.append(icon(icons.hash, 13), this.input);

    const goButton = document.createElement('button');
    goButton.type = 'button';
    goButton.className = 'cm-find-action';
    goButton.textContent = 'Go';
    goButton.addEventListener('mousedown', (event) => event.preventDefault());
    goButton.addEventListener('click', () => this.submit());

    const closeButton = document.createElement('button');
    closeButton.type = 'button';
    closeButton.className = 'cm-find-button';
    closeButton.title = 'Close (Esc)';
    closeButton.setAttribute('aria-label', 'Close go to line');
    closeButton.append(icon(icons.close));
    closeButton.addEventListener('mousedown', (event) => event.preventDefault());
    closeButton.addEventListener('click', () => closeGotoLine(this.view));

    this.dom = document.createElement('div');
    this.dom.className = 'cm-goto-line';
    this.dom.setAttribute('role', 'region');
    this.dom.setAttribute('aria-label', 'Go to line');
    this.dom.addEventListener('keydown', (event) => this.keydown(event));
    this.dom.append(this.field, goButton, this.hint, closeButton);
    this.render();
  }

  mount() {
    this.input.focus();
    this.input.select();
  }

  update(update: ViewUpdate) {
    if (update.docChanged) this.render();
  }

  private submit() {
    const target = parseLineTarget(this.input.value, this.view.state.doc.lines);
    if (!target) {
      this.field.toggleAttribute('data-invalid', true);
      return;
    }
    jumpToTarget(this.view, target);
  }

  private keydown(event: KeyboardEvent) {
    if (event.key === 'Escape') {
      event.preventDefault();
      closeGotoLine(this.view);
    } else if (event.key === 'Enter') {
      event.preventDefault();
      this.submit();
    }
  }

  private render() {
    const maxLine = this.view.state.doc.lines;
    const raw = this.input.value.trim();
    const target = parseLineTarget(raw, maxLine);
    const invalid = Boolean(raw) && !target;
    this.field.toggleAttribute('data-invalid', invalid);
    this.hint.textContent = invalid
      ? 'Enter line or line:col'
      : target
        ? `Line ${target.line.toLocaleString()} of ${maxLine.toLocaleString()}`
        : `1–${maxLine.toLocaleString()}`;
  }
}

/**
 * Go-to-Line panel bound to `⌘G` / `Ctrl+G`. Jumps to `line` or `line:col`,
 * unfolding any collapsed range that hides the destination line.
 */
export function gotoLinePanel(): Extension {
  return [
    gotoLineOpenField,
    keymap.of([{ key: 'Mod-g', run: openGotoLine, preventDefault: true }]),
  ];
}
