import { forwardRef, useEffect, useImperativeHandle, useLayoutEffect, useRef, type CSSProperties } from 'react';

import { openSearchPanel } from '@codemirror/search';
import { Annotation, EditorState, Transaction, type Extension } from '@codemirror/state';
import { EditorView } from '@codemirror/view';

import { openReplacePanel } from './findPanel';
import { openGotoLine } from './gotoLine';
import { resolveLanguage } from './languages';
import { fillLanguageSlot } from './languageSlot';
import {
  buildCodeSurfaceExtensions,
  createCodeSurfaceCompartments,
  resolveBreadcrumbExtension,
  resolveContentAttributes,
  resolveEditableExtension,
  resolveFoldingExtension,
  resolveLintExtension,
  resolveWrappingExtension,
} from './surfaceExtensions';
import { ligaturesExtension } from './viewerTheme';

const externalSync = Annotation.define<boolean>();

export interface CodeSurfaceHandle {
  /** Current CodeMirror `EditorView` instance, if mounted. */
  readonly view: EditorView | null;
  /** Opens the shared Find bar (`⌘F`). */
  openFind: () => void;
  /** Opens the shared Find + Replace bar (`⌥⌘F`) when editable. */
  openReplace: () => void;
  /** Opens the Go-to-Line bar (`⌘G`). */
  openGotoLine: () => void;
  /** Focuses the editor surface. */
  focus: () => void;
}

export interface CodeSurfaceProps {
  /** File path used to resolve the syntax grammar and isolate undo history per file. */
  path: string;
  /** Document text. Synced externally without adding to undo history. */
  value: string;
  /** Optional backend language identifier fallback when `path` has no known extension. */
  language?: string | null;
  /** Called on user edits (ignored for external `value` prop syncs). */
  onChange?: (value: string) => void;
  /** Enables editing (`true`), read-only (`false`, default), or a custom editing `Extension`. */
  editable?: boolean | Extension;
  /** Wraps long lines to the viewport width. */
  wrapping?: boolean;
  /** Shows code folding chevrons and enables fold shortcuts (default `true`). */
  folding?: boolean;
  /** Optional `@codemirror/lint` (or diagnostic) extension mounted in its own compartment. */
  lint?: Extension | null;
  /** Enables contextual font ligatures (default `true`). */
  ligatures?: boolean;
  /** Enables the shared `⌘F` / `⌥⌘F` Find & Replace panel (default `true`). */
  find?: boolean;
  /** Enables the shared `⌘G` Go-to-Line panel (default `true`). */
  gotoLine?: boolean;
  /** Shows a sticky Lezer-tree scope breadcrumb above the editor (default `false`). */
  scopeBreadcrumb?: boolean;
  /** Highlights the active line and gutter (defaults to `Boolean(editable)`). */
  activeLine?: boolean;
  /** Highlights matching brackets (default `true`). */
  bracketMatching?: boolean;
  /** Shows line numbers gutter (default `true`). */
  lineNumbers?: boolean;
  /** Indentation unit string (default `'  '`). */
  indentUnit?: string;
  /** Binds `Tab` to indent when `editable` is `true` (default `true`). */
  tabIndents?: boolean;
  /** Additional CodeMirror extensions (e.g. `Mod-Enter` run shortcut, custom keymaps). */
  extensions?: readonly Extension[];
  /** Accessible label for the editor content element. */
  ariaLabel?: string;
  /** Optional wrapper class name. */
  className?: string;
  /** Optional wrapper inline style. */
  style?: CSSProperties;
  /** Notified when the underlying `EditorView` mounts or unmounts. */
  onViewReady?: (view: EditorView | null) => void;
}

/**
 * Shared modular CodeMirror surface powered by `viewerTheme`, `codeHighlighting`,
 * `findPanel` (with collapsible Replace when editable), `gotoLinePanel`, and
 * compartment-backed toggles (`editable`, `wrapping`, `folding`, `lint`, `ligatures`).
 */
export const CodeSurface = forwardRef<CodeSurfaceHandle, CodeSurfaceProps>((
  {
    path,
    value,
    language = null,
    onChange,
    editable = false,
    wrapping = false,
    folding = true,
    lint = null,
    ligatures = true,
    find = true,
    gotoLine = true,
    scopeBreadcrumb = false,
    activeLine,
    bracketMatching = true,
    lineNumbers = true,
    indentUnit = '  ',
    tabIndents = true,
    extensions,
    ariaLabel,
    className,
    style,
    onViewReady,
  },
  ref,
) => {
  const hostRef = useRef<HTMLDivElement>(null);
  const viewRef = useRef<EditorView | null>(null);
  const compartmentsRef = useRef(createCodeSurfaceCompartments());
  const generationRef = useRef(0);
  const activePathRef = useRef(path);
  const activeLanguage = resolveLanguage(path, language);
  const activeLanguageRef = useRef(activeLanguage);

  const callbacksRef = useRef({ onChange, onViewReady });
  callbacksRef.current = { onChange, onViewReady };

  const configRef = useRef({
    path,
    value,
    editable,
    wrapping,
    folding,
    lint,
    ligatures,
    find,
    gotoLine,
    scopeBreadcrumb,
    activeLine,
    bracketMatching,
    lineNumbers,
    indentUnit,
    tabIndents,
    extensions,
    ariaLabel,
  });
  configRef.current = {
    path,
    value,
    editable,
    wrapping,
    folding,
    lint,
    ligatures,
    find,
    gotoLine,
    scopeBreadcrumb,
    activeLine,
    bracketMatching,
    lineNumbers,
    indentUnit,
    tabIndents,
    extensions,
    ariaLabel,
  };

  useImperativeHandle(
    ref,
    () => ({
      get view() {
        return viewRef.current;
      },
      openFind: () => {
        if (viewRef.current) openSearchPanel(viewRef.current);
      },
      openReplace: () => {
        if (viewRef.current) openReplacePanel(viewRef.current);
      },
      openGotoLine: () => {
        if (viewRef.current) openGotoLine(viewRef.current);
      },
      focus: () => {
        viewRef.current?.focus();
      },
    }),
    [],
  );

  // Mount one EditorView for the lifetime of the component.
  useLayoutEffect(() => {
    const host = hostRef.current;
    if (!host) return;
    const cfg = configRef.current;
    const generation = generationRef.current;
    const compartments = compartmentsRef.current;
    const lang = activeLanguageRef.current;

    const changeListener = EditorView.updateListener.of((update) => {
      if (
        update.docChanged &&
        generationRef.current === generation &&
        !update.transactions.some((tr) => tr.annotation(externalSync))
      ) {
        callbacksRef.current.onChange?.(update.state.doc.toString());
      }
    });

    const view = new EditorView({
      parent: host,
      state: EditorState.create({
        doc: cfg.value,
        extensions: [
          changeListener,
          ...buildCodeSurfaceExtensions(compartments, {
            language: lang,
            editable: cfg.editable,
            wrapping: cfg.wrapping,
            folding: cfg.folding,
            lint: cfg.lint,
            ligatures: cfg.ligatures,
            find: cfg.find,
            gotoLine: cfg.gotoLine,
            scopeBreadcrumb: cfg.scopeBreadcrumb,
            activeLine: cfg.activeLine,
            brackets: cfg.bracketMatching,
            showLineNumbers: cfg.lineNumbers,
            indent: cfg.indentUnit,
            tabIndents: cfg.tabIndents,
            ariaLabel: cfg.ariaLabel ?? `Code editor for ${cfg.path || 'untitled file'}`,
            extraExtensions: cfg.extensions,
          }),
        ],
      }),
    });

    viewRef.current = view;
    activePathRef.current = cfg.path;
    callbacksRef.current.onViewReady?.(view);
    fillLanguageSlot(view, lang, () => viewRef.current === view && activeLanguageRef.current === lang);

    return () => {
      view.destroy();
      viewRef.current = null;
      callbacksRef.current.onViewReady?.(null);
    };
  }, []);

  // Reset EditorState on file switch (isolating undo history per file) or sync external text updates.
  useLayoutEffect(() => {
    const view = viewRef.current;
    if (!view) return;
    const cfg = configRef.current;

    if (activePathRef.current !== path) {
      generationRef.current += 1;
      const generation = generationRef.current;
      const lang = activeLanguage;
      const changeListener = EditorView.updateListener.of((update) => {
        if (
          update.docChanged &&
          generationRef.current === generation &&
          !update.transactions.some((tr) => tr.annotation(externalSync))
        ) {
          callbacksRef.current.onChange?.(update.state.doc.toString());
        }
      });
      view.setState(
        EditorState.create({
          doc: value,
          extensions: [
            changeListener,
            ...buildCodeSurfaceExtensions(compartmentsRef.current, {
              language: lang,
              editable: cfg.editable,
              wrapping: cfg.wrapping,
              folding: cfg.folding,
              lint: cfg.lint,
              ligatures: cfg.ligatures,
              find: cfg.find,
              gotoLine: cfg.gotoLine,
              scopeBreadcrumb: cfg.scopeBreadcrumb,
              activeLine: cfg.activeLine,
              brackets: cfg.bracketMatching,
              showLineNumbers: cfg.lineNumbers,
              indent: cfg.indentUnit,
              tabIndents: cfg.tabIndents,
              ariaLabel: cfg.ariaLabel ?? `Code editor for ${path || 'untitled file'}`,
              extraExtensions: cfg.extensions,
            }),
          ],
        }),
      );
      activePathRef.current = path;
      activeLanguageRef.current = lang;
      fillLanguageSlot(view, lang, () => viewRef.current === view && activeLanguageRef.current === lang);
      return;
    }

    const current = view.state.doc.toString();
    if (current !== value) {
      view.dispatch({
        changes: { from: 0, to: view.state.doc.length, insert: value },
        annotations: [externalSync.of(true), Transaction.addToHistory.of(false)],
      });
    }
  }, [activeLanguage, path, value]);

  // Load grammar lazily when backend language changes for the same path.
  useEffect(() => {
    activeLanguageRef.current = activeLanguage;
    const view = viewRef.current;
    if (!view) return;
    let wanted = true;
    fillLanguageSlot(view, activeLanguage, () => wanted && viewRef.current === view);
    return () => {
      wanted = false;
    };
  }, [activeLanguage]);

  // Compartment reconfigurations: swap in place without losing scroll, folds, or undo history.
  useEffect(() => {
    viewRef.current?.dispatch({
      effects: compartmentsRef.current.editable.reconfigure(resolveEditableExtension(editable, tabIndents)),
    });
  }, [editable, tabIndents]);

  useEffect(() => {
    viewRef.current?.dispatch({
      effects: compartmentsRef.current.wrapping.reconfigure(resolveWrappingExtension(wrapping)),
    });
  }, [wrapping]);

  useEffect(() => {
    viewRef.current?.dispatch({
      effects: compartmentsRef.current.folding.reconfigure(resolveFoldingExtension(folding)),
    });
  }, [folding]);

  useEffect(() => {
    viewRef.current?.dispatch({
      effects: compartmentsRef.current.lint.reconfigure(resolveLintExtension(lint)),
    });
  }, [lint]);

  useEffect(() => {
    viewRef.current?.dispatch({
      effects: compartmentsRef.current.ligatures.reconfigure(ligaturesExtension(ligatures)),
    });
  }, [ligatures]);

  useEffect(() => {
    viewRef.current?.dispatch({
      effects: compartmentsRef.current.breadcrumb.reconfigure(resolveBreadcrumbExtension(scopeBreadcrumb)),
    });
  }, [scopeBreadcrumb]);

  useEffect(() => {
    viewRef.current?.dispatch({
      effects: compartmentsRef.current.contentAttrs.reconfigure(
        resolveContentAttributes(ariaLabel ?? `Code editor for ${path || 'untitled file'}`),
      ),
    });
  }, [ariaLabel, path]);

  useEffect(() => {
    viewRef.current?.dispatch({
      effects: compartmentsRef.current.extra.reconfigure(extensions ? [...extensions] : []),
    });
  }, [extensions]);

  return <div ref={hostRef} className={className} style={style} data-code-surface="" />;
});
CodeSurface.displayName = 'CodeSurface';
