import { defaultKeymap, history, historyKeymap, indentWithTab } from '@codemirror/commands';
import { bracketMatching, indentOnInput, indentUnit } from '@codemirror/language';
import { Compartment, EditorState, type Extension } from '@codemirror/state';
import {
  drawSelection,
  EditorView,
  highlightActiveLine,
  highlightActiveLineGutter,
  keymap,
  lineNumbers,
} from '@codemirror/view';

import { findPanel } from './findPanel';
import { gotoLinePanel } from './gotoLine';
import { codeHighlighting } from './highlight';
import { type CodeLanguage } from './languages';
import { languageSlot } from './languageSlot';
import { scopeBreadcrumb } from './scopeBreadcrumb';
import { codeFoldingExtension, ligaturesExtension, viewerTheme } from './viewerTheme';

export interface CodeSurfaceCompartments {
  editable: Compartment;
  wrapping: Compartment;
  folding: Compartment;
  lint: Compartment;
  ligatures: Compartment;
  breadcrumb: Compartment;
  extra: Compartment;
  contentAttrs: Compartment;
}

export interface CodeSurfaceExtensionOptions {
  language: CodeLanguage | null;
  /** `true` enables default editable mode, `false` is read-only, or pass a custom editing `Extension`. */
  editable?: boolean | Extension;
  wrapping?: boolean;
  folding?: boolean;
  lint?: Extension | null;
  ligatures?: boolean;
  find?: boolean;
  gotoLine?: boolean;
  scopeBreadcrumb?: boolean;
  activeLine?: boolean;
  brackets?: boolean;
  showLineNumbers?: boolean;
  indent?: string;
  tabIndents?: boolean;
  ariaLabel?: string;
  extraExtensions?: readonly Extension[];
}

export function createCodeSurfaceCompartments(): CodeSurfaceCompartments {
  return {
    editable: new Compartment(),
    wrapping: new Compartment(),
    folding: new Compartment(),
    lint: new Compartment(),
    ligatures: new Compartment(),
    breadcrumb: new Compartment(),
    extra: new Compartment(),
    contentAttrs: new Compartment(),
  };
}

export function resolveContentAttributes(ariaLabel?: string): Extension {
  return EditorView.contentAttributes.of({
    ...(ariaLabel ? { 'aria-label': ariaLabel } : {}),
    'aria-multiline': 'true',
    spellcheck: 'false',
    autocapitalize: 'off',
    autocomplete: 'off',
    autocorrect: 'off',
    tabindex: '0',
  });
}

export function resolveEditableExtension(editable: boolean | Extension | undefined, tabIndents = true): Extension {
  if (editable && typeof editable !== 'boolean') return editable;
  if (!editable) return [EditorState.readOnly.of(true), EditorView.editable.of(false)];
  return [
    EditorState.readOnly.of(false),
    EditorView.editable.of(true),
    history(),
    indentOnInput(),
    drawSelection(),
    keymap.of([
      ...historyKeymap,
      ...defaultKeymap,
      ...(tabIndents ? [indentWithTab] : []),
    ]),
    EditorView.editorAttributes.of({ class: 'cm-editing' }),
  ];
}

export function resolveWrappingExtension(wrapping: boolean | undefined): Extension {
  return wrapping ? EditorView.lineWrapping : [];
}

export function resolveFoldingExtension(folding: boolean | undefined): Extension {
  return folding ? codeFoldingExtension() : [];
}

export function resolveLintExtension(lint: Extension | null | undefined): Extension {
  return lint ?? [];
}

export function resolveBreadcrumbExtension(enabled: boolean | undefined): Extension {
  return enabled ? scopeBreadcrumb() : [];
}

/**
 * Builds the standard CodeMirror extension stack shared across Explorer, Git Review,
 * and Learning Studio, keeping dynamic toggles in compartments so views reconfigure
 * in place without losing scroll, folds, or undo history.
 */
export function buildCodeSurfaceExtensions(
  compartments: CodeSurfaceCompartments,
  options: CodeSurfaceExtensionOptions,
): Extension[] {
  const {
    language,
    editable = false,
    wrapping = false,
    folding = true,
    lint = null,
    ligatures = true,
    find = true,
    gotoLine = true,
    scopeBreadcrumb: showBreadcrumb = false,
    activeLine = Boolean(editable),
    brackets = true,
    showLineNumbers = true,
    indent = '  ',
    tabIndents = true,
    ariaLabel,
    extraExtensions = [],
  } = options;

  return [
    ...(showLineNumbers ? [lineNumbers()] : []),
    viewerTheme,
    codeHighlighting,
    languageSlot(language),
    indentUnit.of(indent),
    ...(brackets ? [bracketMatching()] : []),
    ...(activeLine ? [highlightActiveLine(), highlightActiveLineGutter()] : []),
    ...(find ? [findPanel()] : []),
    ...(gotoLine ? [gotoLinePanel()] : []),
    compartments.folding.of(resolveFoldingExtension(folding)),
    compartments.wrapping.of(resolveWrappingExtension(wrapping)),
    compartments.editable.of(resolveEditableExtension(editable, tabIndents)),
    compartments.lint.of(resolveLintExtension(lint)),
    compartments.ligatures.of(ligaturesExtension(ligatures)),
    compartments.breadcrumb.of(resolveBreadcrumbExtension(showBreadcrumb)),
    compartments.contentAttrs.of(resolveContentAttributes(ariaLabel)),
    compartments.extra.of([...extraExtensions]),
  ];
}
