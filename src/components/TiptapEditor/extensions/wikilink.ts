import { Extension, Mark, mergeAttributes } from '@tiptap/core';
import { Plugin, PluginKey } from '@tiptap/pm/state';
import { Decoration, DecorationSet } from '@tiptap/pm/view';

export interface WikilinkOptions {
  HTMLAttributes: Record<string, unknown>;
  onWikilinkClick?: (title: string) => void;
}

export type WikilinkSuggestKey = 'ArrowUp' | 'ArrowDown' | 'Enter' | 'Tab' | 'Escape';

export interface WikilinkSuggestState {
  query: string;
  /** Document position of the opening `[[`. */
  from: number;
  /** Document position of the caret. */
  to: number;
}

export interface WikilinkSuggestOptions {
  onStateChange: (_state: WikilinkSuggestState | null) => void;
  onKeyDown: (_key: WikilinkSuggestKey) => boolean;
}

interface WikilinkSuggestPluginState {
  active: WikilinkSuggestState | null;
  dismissedAt: number | null;
}

export const WIKILINK_SUGGEST_PLUGIN_KEY = new PluginKey<WikilinkSuggestPluginState>('wikilinkSuggest');

const WIKILINK_TRIGGER = /\[\[([^\]\n]{0,48})$/;
const EMPTY_SUGGEST: WikilinkSuggestPluginState = { active: null, dismissedAt: null };

/**
 * Publishes live `[[` autocomplete trigger state to React without pulling
 * React or TanStack Query into ProseMirror.
 */
export const WikilinkSuggest = Extension.create<WikilinkSuggestOptions>({
  name: 'wikilinkSuggest',

  addOptions() {
    return {
      onStateChange: () => {},
      onKeyDown: () => false,
    };
  },

  addProseMirrorPlugins() {
    const options = this.options;
    return [
      new Plugin<WikilinkSuggestPluginState>({
        key: WIKILINK_SUGGEST_PLUGIN_KEY,
        state: {
          init: () => EMPTY_SUGGEST,
          apply(tr, previous, _oldState, next) {
            const selection = next.selection;
            const parent = selection.$from.parent;
            const blockStart = selection.$from.start();

            if (tr.getMeta(WIKILINK_SUGGEST_PLUGIN_KEY) === 'dismiss') {
              return { active: null, dismissedAt: previous.active?.from ?? blockStart };
            }

            if (!selection.empty || !parent.isTextblock || parent.type.name === 'codeBlock') {
              return EMPTY_SUGGEST;
            }

            const cursor = selection.from;
            const textBefore = next.doc.textBetween(blockStart, cursor, '\n', '￼');
            const match = WIKILINK_TRIGGER.exec(textBefore);
            if (!match) return EMPTY_SUGGEST;

            const query = match[1] ?? '';
            const from = cursor - query.length - 2;
            if (previous.dismissedAt === from) {
              return { active: null, dismissedAt: from };
            }

            return {
              active: { query, from, to: cursor },
              dismissedAt: null,
            };
          },
        },
        view() {
          let last: WikilinkSuggestState | null = null;
          return {
            update(view) {
              const state = WIKILINK_SUGGEST_PLUGIN_KEY.getState(view.state)?.active ?? null;
              if (state === last) return;
              if (
                state &&
                state.query === last?.query &&
                state.from === last.from &&
                state.to === last.to
              ) {
                return;
              }
              last = state;
              options.onStateChange(state);
            },
            destroy() {
              last = null;
              options.onStateChange(null);
            },
          };
        },
      }),
    ];
  },

  addKeyboardShortcuts() {
    const handle = (key: WikilinkSuggestKey) => () => this.options.onKeyDown(key);
    return {
      ArrowUp: handle('ArrowUp'),
      ArrowDown: handle('ArrowDown'),
      Enter: handle('Enter'),
      Tab: handle('Tab'),
      Escape: handle('Escape'),
    };
  },
});

/**
 * Inline wikilink mark that renders [[text]] as a clickable link.
 * In markdown, wikilinks are stored as [[title]] and displayed
 * as styled inline elements.
 */
export const Wikilink = Mark.create<WikilinkOptions>({
  name: 'wikilink',
  inclusive: false,
  excludes: '_',

  addOptions() {
    return {
      HTMLAttributes: {},
      onWikilinkClick: undefined,
    };
  },

  parseHTML() {
    return [{ tag: 'span[data-wikilink]' }];
  },

  renderHTML({ HTMLAttributes }) {
    const clickable = Boolean(this.options.onWikilinkClick);
    return [
      'span',
      mergeAttributes(this.options.HTMLAttributes, HTMLAttributes, {
        'data-wikilink': '',
        class: clickable
          ? 'text-[hsl(var(--accent))] cursor-pointer hover:underline font-medium'
          : 'font-medium',
      }),
      0,
    ];
  },

  addProseMirrorPlugins() {
    const onClick = this.options.onWikilinkClick;
    if (!onClick) return [];
    return [
      new Plugin({
        key: new PluginKey('wikilinkClick'),
        props: {
          handleClick(_view, _pos, event) {
            const target = event.target;
            if (!(target instanceof HTMLElement)) return false;
            // The mark renders `data-wikilink`; the decoration path (plain
            // `[[text]]` that has not been converted yet) renders
            // `data-wikilink-decoration` and carries the name as its value.
            if (target.hasAttribute('data-wikilink')) {
              onClick(target.textContent ?? '');
              return true;
            }
            const decorated = target.getAttribute('data-wikilink-decoration');
            if (decorated !== null) {
              onClick(decorated);
              return true;
            }
            return false;
          },
        },
      }),
      // Decorations plugin: highlights [[...]] patterns in plain text
      // so they appear styled even before markdown conversion
      new Plugin({
        key: new PluginKey('wikilinkDecorations'),
        props: {
          decorations(state) {
            const decorations: Decoration[] = [];
            state.doc.descendants((node, pos) => {
              if (node.type.spec.code) return false;
              if (!node.isText || !node.text) return;
              if (node.marks.some((mark) => mark.type.spec.code)) return;
              const regex = /\[\[([^\]]+)\]\]/g;
              let match: RegExpExecArray | null;
              while ((match = regex.exec(node.text)) !== null) {
                const from = pos + match.index;
                const to = from + match[0].length;
                decorations.push(
                  Decoration.inline(from, to, {
                    class:
                      'text-[hsl(var(--accent))] cursor-pointer hover:underline font-medium',
                    'data-wikilink-decoration': match[1],
                  }),
                );
              }
            });
            return DecorationSet.create(state.doc, decorations);
          },
        },
      }),
    ];
  },
});
