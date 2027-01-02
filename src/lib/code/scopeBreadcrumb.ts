import { syntaxTree } from '@codemirror/language';
import { EditorSelection, type EditorState, type Extension } from '@codemirror/state';
import { EditorView, showPanel, type Panel, type ViewUpdate } from '@codemirror/view';

import type { SyntaxNode } from '@lezer/common';

export interface ScopeCrumb {
  /** Human-readable symbol or scope name (e.g. `UserService`, `handleSubmit`). */
  label: string;
  /** Coarse kind used for subtle styling or aria description. */
  kind: 'class' | 'function' | 'section' | 'property' | 'element';
  /** 1-based starting line number of the scope. */
  line: number;
  /** Document offset of the scope start. */
  from: number;
}

const SCOPE_KINDS: Record<string, ScopeCrumb['kind']> = {
  // JS / TS / JSX / TSX
  FunctionDeclaration: 'function',
  FunctionExpression: 'function',
  MethodDeclaration: 'function',
  ClassDeclaration: 'class',
  ClassExpression: 'class',
  InterfaceDeclaration: 'class',
  TypeAliasDeclaration: 'class',
  EnumDeclaration: 'class',
  NamespaceDeclaration: 'section',
  // Rust
  FunctionItem: 'function',
  StructItem: 'class',
  EnumItem: 'class',
  TraitItem: 'class',
  ImplItem: 'class',
  ModItem: 'section',
  // Python / Go / Java / C / C++ / C#
  FunctionDefinition: 'function',
  ClassDefinition: 'class',
  MethodDefinition: 'function',
  MethodSpec: 'function',
  TypeDeclaration: 'class',
  TypeSpec: 'class',
  StructSpecifier: 'class',
  ClassSpecifier: 'class',
  NamespaceDefinition: 'section',
  ConstructorDeclaration: 'function',
  // Markup / Style / Data
  RuleSet: 'section',
  MediaStatement: 'section',
  Element: 'element',
  Property: 'property',
  Pair: 'property',
  BlockMappingPair: 'property',
  Section: 'section',
  ATXHeading1: 'section',
  ATXHeading2: 'section',
  ATXHeading3: 'section',
  ATXHeading4: 'section',
};

const NAME_NODE_NAMES = new Set([
  'VariableDefinition',
  'PropertyDefinition',
  'TypeDefinition',
  'VariableName',
  'PropertyName',
  'TypeName',
  'Identifier',
  'BoundIdentifier',
  'FieldIdentifier',
  'Definition',
  'DefName',
  'TagName',
  'StartTag',
  'Key',
  'String',
  'ClassName',
  'TagSelector',
  'ClassSelector',
  'IdSelector',
  'Declarator',
  'FunctionDeclarator',
]);

function cleanLabel(raw: string): string {
  const compact = raw.replace(/\s+/g, ' ').trim();
  const unquoted = compact.replace(/^["'`]|["'`]$/g, '');
  return unquoted.length > 48 ? `${unquoted.slice(0, 47)}…` : unquoted;
}

function extractNodeLabel(state: EditorState, node: SyntaxNode): string | null {
  const { name } = node;
  if (name.startsWith('ATXHeading')) {
    const raw = state.sliceDoc(node.from, node.to).replace(/^#+\s*/, '');
    return raw ? cleanLabel(raw) : null;
  }

  if (name === 'ImplItem') {
    const line = state.doc.lineAt(node.from).text.trim().replace(/\{.*$/, '').trim();
    return line ? cleanLabel(line) : 'impl';
  }

  if (name === 'Element') {
    const open = node.getChild('OpenTag') ?? node.getChild('SelfClosingTag');
    const tag = open?.getChild('TagName');
    if (tag) return `<${cleanLabel(state.sliceDoc(tag.from, tag.to))}>`;
    return null;
  }

  if (name === 'RuleSet') {
    const firstLine = state.doc.lineAt(node.from).text.trim().replace(/\{.*$/, '').trim();
    return firstLine ? cleanLabel(firstLine) : null;
  }

  // Walk immediate children (and 1 nested level for declarators/open tags) for an identifier token.
  for (let child = node.firstChild; child; child = child.nextSibling) {
    if (NAME_NODE_NAMES.has(child.name)) {
      if (child.name === 'FunctionDeclarator' || child.name === 'Declarator') {
        const nested = extractNodeLabel(state, child);
        if (nested) return nested;
      }
      const text = cleanLabel(state.sliceDoc(child.from, child.to));
      if (text) return text;
    }
  }

  // Handle arrow functions assigned to a variable (`const foo = () => { ... }`).
  if (name === 'ArrowFunction' || name === 'FunctionExpression') {
    const parent = node.parent;
    if (parent && (parent.name === 'VariableDeclaration' || parent.name === 'Property' || parent.name === 'AssignmentExpression')) {
      return extractNodeLabel(state, parent);
    }
  }

  return null;
}

/**
 * Extracts the enclosing structural scope chain at `pos` (defaults to the main
 * cursor head) using the editor's already-loaded Lezer syntax tree (zero extra parser).
 */
export function extractScopePath(state: EditorState, pos = state.selection.main.head): ScopeCrumb[] {
  const tree = syntaxTree(state);
  if (tree.length === 0) return [];
  const clamped = Math.max(0, Math.min(pos, state.doc.length));
  const crumbs: ScopeCrumb[] = [];
  const seen = new Set<string>();

  let node: SyntaxNode | null = tree.resolveInner(clamped, -1);
  while (node) {
    const kind = SCOPE_KINDS[node.name];
    if (kind) {
      const label = extractNodeLabel(state, node);
      if (label) {
        const line = state.doc.lineAt(node.from).number;
        const key = `${line}:${label}`;
        if (!seen.has(key)) {
          seen.add(key);
          crumbs.push({ label, kind, line, from: node.from });
        }
      }
    }
    node = node.parent;
  }

  crumbs.reverse();
  return crumbs;
}

class ScopeBreadcrumbPanel implements Panel {
  readonly dom: HTMLElement;
  readonly top = true;
  private lastKey = '';

  constructor(private readonly view: EditorView) {
    this.dom = document.createElement('nav');
    this.dom.className = 'cm-scope-breadcrumb';
    this.dom.setAttribute('aria-label', 'Code scope breadcrumb');
    this.render();
  }

  update(update: ViewUpdate) {
    if (update.selectionSet || update.docChanged || update.viewportChanged || update.transactions.length > 0) {
      this.render();
    }
  }

  private render() {
    // Use cursor head when focused/selected, otherwise the first visible line in the viewport.
    const anchor = this.view.hasFocus
      ? this.view.state.selection.main.head
      : this.view.viewport.from;
    const crumbs = extractScopePath(this.view.state, anchor);
    const key = crumbs.map((crumb) => `${crumb.line}:${crumb.label}`).join('\u0000');
    if (key === this.lastKey) return;
    this.lastKey = key;

    this.dom.dataset.empty = String(crumbs.length === 0);
    this.dom.replaceChildren();
    crumbs.forEach((crumb, index) => {
      if (index > 0) {
        const sep = document.createElement('span');
        sep.className = 'cm-scope-sep';
        sep.setAttribute('aria-hidden', 'true');
        sep.textContent = '›';
        this.dom.append(sep);
      }
      const button = document.createElement('button');
      button.type = 'button';
      button.className = 'cm-scope-crumb';
      button.textContent = crumb.label;
      button.title = `Jump to ${crumb.label} (line ${crumb.line})`;
      button.addEventListener('mousedown', (event) => event.preventDefault());
      button.addEventListener('click', () => {
        this.view.dispatch({
          selection: EditorSelection.cursor(crumb.from),
          effects: EditorView.scrollIntoView(crumb.from, { y: 'start', yMargin: 24 }),
        });
        this.view.focus();
      });
      this.dom.append(button);
    });
  }
}

/**
 * Sticky scope breadcrumb panel powered by the editor's already-loaded Lezer
 * syntax tree (no extra parser). Automatically hides when no structural scope
 * encloses the active position.
 */
export function scopeBreadcrumb(): Extension {
  return showPanel.of((view) => new ScopeBreadcrumbPanel(view));
}
