import {
  closeSearchPanel,
  findNext,
  findPrevious,
  getSearchQuery,
  openSearchPanel,
  replaceAll,
  replaceNext,
  search,
  SearchQuery,
  searchKeymap,
  setSearchQuery,
} from '@codemirror/search';
import { EditorSelection, StateEffect, StateField, type Extension, type SelectionRange } from '@codemirror/state';
import { EditorView, keymap, runScopeHandlers } from '@codemirror/view';

import { icon, icons, type IconNode } from './icons';

import type { Panel, ViewUpdate } from '@codemirror/view';

function button(label: string, glyph: IconNode, onClick: () => void): HTMLButtonElement {
  const element = document.createElement('button');
  element.type = 'button';
  element.className = 'cm-find-button';
  element.title = label;
  element.setAttribute('aria-label', label);
  element.append(icon(glyph));
  // Keep focus in the field, so Enter still steps through matches.
  element.addEventListener('mousedown', (event) => event.preventDefault());
  element.addEventListener('click', onClick);
  return element;
}

function actionButton(label: string, title: string, onClick: () => void): HTMLButtonElement {
  const element = document.createElement('button');
  element.type = 'button';
  element.className = 'cm-find-action';
  element.textContent = label;
  element.title = title;
  element.addEventListener('mousedown', (event) => event.preventDefault());
  element.addEventListener('click', onClick);
  return element;
}

// Display-only cap on the match counter badge so huge files stay interactive on every keystroke;
// search itself never truncates or refuses matches in the document.
const COUNT_LIMIT = 9_999;

type Toggle = 'caseSensitive' | 'wholeWord' | 'regexp';

/** Scrolls a match into view with a few lines of context around it. */
const revealMatch = (range: SelectionRange) => EditorView.scrollIntoView(range, { y: 'nearest', yMargin: 64 });

/** Tracks whether the collapsible Replace row is expanded in the Find bar. */
const setReplaceExpanded = StateEffect.define<boolean>();

const replaceExpandedField = StateField.define<boolean>({
  create: () => false,
  update(value, tr) {
    for (const effect of tr.effects) {
      if (effect.is(setReplaceExpanded)) return effect.value;
    }
    return value;
  },
});

const isViewEditable = (view: EditorView) => !view.state.readOnly && view.state.facet(EditorView.editable);

/**
 * Opens the find bar with the Replace row expanded (when editable).
 * Bound to ⌥⌘F / Alt+Ctrl+F.
 */
export function openReplacePanel(view: EditorView): boolean {
  const opened = openSearchPanel(view);
  if (isViewEditable(view)) {
    view.dispatch({ effects: setReplaceExpanded.of(true) });
    const replaceInput = view.dom.querySelector<HTMLInputElement>('.cm-find-replace-input');
    replaceInput?.focus();
    replaceInput?.select();
  }
  return opened;
}

/**
 * The find & replace bar: one find row with match count, case/word/regex toggles,
 * and match steppers, plus a collapsible Replace row (⌥⌘F) active whenever the
 * editor is editable. State lives in CodeMirror's search query.
 */
class FindBar implements Panel {
  readonly dom: HTMLElement;
  readonly top = true;
  private readonly field: HTMLElement;
  private readonly input: HTMLInputElement;
  private readonly replaceInput: HTMLInputElement;
  private readonly replaceRow: HTMLElement;
  private readonly replaceToggle: HTMLButtonElement;
  private readonly replaceActions: HTMLButtonElement[];
  private readonly count: HTMLElement;
  private readonly toggles: Record<Toggle, HTMLButtonElement>;
  private readonly steppers: HTMLButtonElement[];
  private query: SearchQuery;

  constructor(private readonly view: EditorView) {
    this.query = getSearchQuery(view.state);

    this.replaceToggle = button('Toggle replace (⌥⌘F)', icons.chevronRight, () => {
      const next = !this.view.state.field(replaceExpandedField, false);
      this.view.dispatch({ effects: setReplaceExpanded.of(next) });
      if (next) {
        this.replaceInput.focus();
        this.replaceInput.select();
      } else {
        this.input.focus();
      }
    });
    this.replaceToggle.classList.add('cm-find-toggle');

    this.input = document.createElement('input');
    this.input.className = 'cm-find-input';
    this.input.type = 'text';
    this.input.placeholder = 'Find in file';
    this.input.spellcheck = false;
    this.input.value = this.query.search;
    this.input.setAttribute('aria-label', 'Find in file');
    // openSearchPanel focuses and selects the element marked main-field.
    this.input.setAttribute('main-field', 'true');
    this.input.addEventListener('input', () => this.commit({ search: this.input.value }));

    this.count = document.createElement('span');
    this.count.className = 'cm-find-count';
    this.count.setAttribute('aria-live', 'polite');

    this.field = document.createElement('label');
    this.field.className = 'cm-find-field';
    this.field.append(icon(icons.search, 13), this.input, this.count);

    const toggle = (key: Toggle, label: string, glyph: IconNode) =>
      button(label, glyph, () => this.commit({ [key]: !this.query[key] }));
    this.toggles = {
      caseSensitive: toggle('caseSensitive', 'Match case', icons.caseSensitive),
      wholeWord: toggle('wholeWord', 'Match whole word', icons.wholeWord),
      regexp: toggle('regexp', 'Use regular expression', icons.regexp),
    };
    this.steppers = [
      button('Previous match (⇧Enter)', icons.chevronUp, () => this.step(findPrevious)),
      button('Next match (Enter)', icons.chevronDown, () => this.step(findNext)),
    ];
    const rule = document.createElement('span');
    rule.className = 'cm-find-rule';

    const findRow = document.createElement('div');
    findRow.className = 'cm-find-row';
    findRow.append(
      this.replaceToggle,
      this.field,
      ...Object.values(this.toggles),
      rule,
      ...this.steppers,
      button('Close (Esc)', icons.close, () => closeSearchPanel(view)),
    );

    this.replaceInput = document.createElement('input');
    this.replaceInput.className = 'cm-find-input cm-find-replace-input';
    this.replaceInput.type = 'text';
    this.replaceInput.placeholder = 'Replace';
    this.replaceInput.spellcheck = false;
    this.replaceInput.value = this.query.replace;
    this.replaceInput.setAttribute('aria-label', 'Replace with');
    this.replaceInput.addEventListener('input', () => this.commit({ replace: this.replaceInput.value }, false));

    const replaceField = document.createElement('label');
    replaceField.className = 'cm-find-field';
    replaceField.append(icon(icons.replace, 13), this.replaceInput);

    this.replaceActions = [
      actionButton('Replace', 'Replace current match (Enter)', () => this.runReplace(replaceNext)),
      actionButton('Replace all', 'Replace all matches (⌘Enter)', () => this.runReplace(replaceAll)),
    ];

    this.replaceRow = document.createElement('div');
    this.replaceRow.className = 'cm-find-row cm-find-replace-row';
    this.replaceRow.append(replaceField, ...this.replaceActions);

    this.dom = document.createElement('div');
    this.dom.className = 'cm-find';
    this.dom.setAttribute('role', 'search');
    this.dom.addEventListener('keydown', (event) => this.keydown(event));
    this.dom.append(findRow, this.replaceRow);
    this.render();
  }

  mount() {
    if (isViewEditable(this.view) && this.view.state.field(replaceExpandedField, false)) {
      this.replaceInput.focus();
      this.replaceInput.select();
    } else {
      this.input.focus();
      this.input.select();
    }
  }

  update(update: ViewUpdate) {
    let queryChanged = false;
    let expandChanged = false;
    for (const transaction of update.transactions) {
      for (const effect of transaction.effects) {
        if (effect.is(setSearchQuery) && !effect.value.eq(this.query)) {
          // Opening the bar over selected text searches for that text.
          this.query = effect.value;
          this.input.value = effect.value.search;
          this.replaceInput.value = effect.value.replace;
          queryChanged = true;
        }
        if (effect.is(setReplaceExpanded)) {
          expandChanged = true;
        }
      }
    }
    const editableChanged =
      update.startState.readOnly !== update.state.readOnly ||
      update.startState.facet(EditorView.editable) !== update.state.facet(EditorView.editable);
    if (queryChanged || expandChanged || editableChanged || update.selectionSet || update.docChanged) {
      this.render();
    }
  }

  private commit(change: Partial<Pick<SearchQuery, 'search' | 'replace' | Toggle>>, jumpToMatch = true) {
    const query = new SearchQuery({
      search: this.query.search,
      replace: this.query.replace,
      caseSensitive: this.query.caseSensitive,
      wholeWord: this.query.wholeWord,
      regexp: this.query.regexp,
      ...change,
    });
    if (query.eq(this.query)) return;
    this.query = query;
    this.view.dispatch({ effects: setSearchQuery.of(query) });
    // Find as you type: the first match at or after where the reader is,
    // else the first one. (findNext would select the field's text and eat
    // the next key.)
    if (jumpToMatch && query.search && query.valid) {
      const { state } = this.view;
      const after = query.getCursor(state, state.selection.main.from).next();
      const match = after.done ? query.getCursor(state).next() : after;
      if (!match.done) {
        const range = EditorSelection.range(match.value.from, match.value.to);
        this.view.dispatch({ selection: EditorSelection.create([range]), effects: revealMatch(range) });
      }
    }
    this.render();
  }

  private runReplace(command: typeof replaceNext | typeof replaceAll) {
    if (!isViewEditable(this.view)) return;
    command(this.view);
    this.render();
  }

  private keydown(event: KeyboardEvent) {
    if (event.key === 'Escape') {
      event.preventDefault();
      closeSearchPanel(this.view);
      this.view.focus();
      return;
    }
    if ((event.metaKey || event.ctrlKey) && event.altKey && event.key.toLowerCase() === 'f') {
      if (isViewEditable(this.view)) {
        event.preventDefault();
        const next = !this.view.state.field(replaceExpandedField, false);
        this.view.dispatch({ effects: setReplaceExpanded.of(next) });
        if (next) this.replaceInput.focus();
        else this.input.focus();
      }
      return;
    }
    if (event.key === 'Enter' && event.target === this.replaceInput) {
      event.preventDefault();
      this.runReplace(event.metaKey || event.ctrlKey ? replaceAll : replaceNext);
      return;
    }
    if (runScopeHandlers(this.view, event, 'search-panel')) {
      event.preventDefault();
    } else if (event.key === 'Enter' && event.target === this.input) {
      event.preventDefault();
      this.step(event.shiftKey ? findPrevious : findNext);
    }
  }

  /** Moves to a match, leaving the caret at the end of the field rather than selecting it. */
  private step(command: typeof findNext) {
    command(this.view);
    const end = this.input.value.length;
    if (this.input === this.input.ownerDocument.activeElement) this.input.setSelectionRange(end, end);
  }

  private render() {
    const editable = isViewEditable(this.view);
    const replaceOpen = editable && Boolean(this.view.state.field(replaceExpandedField, false));

    this.replaceToggle.hidden = !editable;
    this.replaceToggle.setAttribute('aria-expanded', String(replaceOpen));
    this.replaceToggle.replaceChildren(icon(replaceOpen ? icons.chevronDown : icons.chevronRight, 13));
    this.replaceRow.hidden = !replaceOpen;

    for (const [key, element] of Object.entries(this.toggles) as [Toggle, HTMLButtonElement][]) {
      element.setAttribute('aria-pressed', String(this.query[key]));
    }
    const { search: text, valid } = this.query;
    this.field.toggleAttribute('data-invalid', Boolean(text) && !valid);
    let label = '';
    let total = 0;
    if (text && !valid) {
      label = 'Invalid';
    } else if (text) {
      const { from, to } = this.view.state.selection.main;
      let current = 0;
      const cursor = this.query.getCursor(this.view.state);
      for (let match = cursor.next(); !match.done && total < COUNT_LIMIT; match = cursor.next()) {
        total += 1;
        if (match.value.from === from && match.value.to === to) current = total;
      }
      const shown = total >= COUNT_LIMIT ? `${COUNT_LIMIT.toLocaleString()}+` : total.toLocaleString();
      label = total === 0 ? 'No results' : current ? `${current.toLocaleString()} of ${shown}` : `${shown} found`;
    }
    this.count.textContent = label;
    this.count.toggleAttribute('data-empty', Boolean(text) && total === 0);
    for (const stepper of this.steppers) stepper.disabled = total === 0;
    for (const action of this.replaceActions) action.disabled = !editable || total === 0 || !valid;
  }
}

const findKeys = new Set(['Mod-f', 'F3', 'Shift-F3', 'Escape']);

/**
 * In-file search (and collapsible Replace when editable):
 * - ⌘F / Ctrl+F opens the app-styled find bar
 * - ⌥⌘F / Alt+Ctrl+F opens Find + Replace when the editor is editable
 * - Enter / F3 step through matches, Esc closes the bar
 * (Mod-g is intentionally left free for Go-to-Line.)
 */
export function findPanel(): Extension {
  return [
    replaceExpandedField,
    search({
      top: true,
      createPanel: (view) => new FindBar(view),
      scrollToMatch: revealMatch,
    }),
    keymap.of([
      ...searchKeymap.filter((binding) => binding.key && findKeys.has(binding.key)),
      { key: 'Alt-Mod-f', run: openReplacePanel, preventDefault: true },
    ]),
  ];
}
