import { Extension } from '@tiptap/core';
import CodeBlockLowlight from '@tiptap/extension-code-block-lowlight';
import { Plugin, PluginKey } from '@tiptap/pm/state';
import { Decoration, DecorationSet } from '@tiptap/pm/view';
import { NodeViewContent, NodeViewWrapper, ReactNodeViewRenderer } from '@tiptap/react';

import { useArtifactStore } from '@/shared/artifacts/artifactStore';
import { toast } from '@/stores/toastStore';
import { copyText } from '@/utils/ui/clipboard';

import { MermaidFigure } from '../mermaid/MermaidFigure';

import type { Node as ProseMirrorNode } from '@tiptap/pm/model';
import type { NodeViewProps } from '@tiptap/react';

export const diagramsKey = new PluginKey('diagrams');

export interface DiagramsOptions {
  /**
   * Read at draw time. True while an answer is still streaming and its last
   * fence is open: that code block is unfinished and is not drawn yet.
   */
  suspendLastBlock: () => boolean;
}

/**
 * Marks the code block an open fence is still writing.
 *
 * A node decoration rather than a flag the view reads: when the answer
 * finishes the text may not change at all, and only a changed decoration
 * makes ProseMirror hand the node view new props.
 */
export const Diagrams = Extension.create<DiagramsOptions>({
  name: 'diagrams',

  addOptions() {
    return { suspendLastBlock: () => false };
  },

  addProseMirrorPlugins() {
    const { suspendLastBlock } = this.options;
    return [
      new Plugin({
        key: diagramsKey,
        props: {
          decorations(state) {
            if (!suspendLastBlock()) return DecorationSet.empty;
            // An open fence runs to the end of the document, so its block is
            // the last textblock, at whatever depth (a list item, a quote).
            // The empty paragraph the editor keeps at the end does not count.
            let last: { node: ProseMirrorNode; pos: number } | null = null;
            state.doc.descendants((node, pos) => {
              if (!node.isTextblock) return true;
              if (node.content.size > 0 || node.type.name === 'codeBlock') last = { node, pos };
              return false;
            });
            const block = last as { node: ProseMirrorNode; pos: number } | null;
            if (block?.node.type.name !== 'codeBlock') return DecorationSet.empty;
            return DecorationSet.create(state.doc, [
              Decoration.node(block.pos, block.pos + block.node.nodeSize, { 'data-streaming': 'true' }, { streamingBlock: true }),
            ]);
          },
        },
      }),
    ];
  },
});

function languageOf(node: ProseMirrorNode): string | null {
  return typeof node.attrs.language === 'string' && node.attrs.language.trim() ? node.attrs.language.trim() : null;
}

/**
 * Pure-DOM read-only code block with a lightweight header bar (language pill,
 * wrap toggle, copy-with-feedback, and open-in-artifact when a docked pane is
 * active). Built synchronously with zero React roots so long answers with many
 * blocks stay fast and ProseMirror sees `<pre><code>` immediately.
 */
function framedCodeBlock(node: ProseMirrorNode, prefix: string) {
  let currentNode = node;
  const language = languageOf(node);
  const sourceLines = typeof node.attrs.sourceLines === 'string' && node.attrs.sourceLines ? node.attrs.sourceLines : null;

  const dom = document.createElement('div');
  dom.className = 'code-block-frame';
  if (language) dom.dataset.language = language;

  const header = document.createElement('div');
  header.className = 'code-block-header';
  header.contentEditable = 'false';

  const langBadge = document.createElement('span');
  langBadge.className = 'code-block-lang';
  langBadge.textContent = language ?? 'text';
  header.appendChild(langBadge);

  const actions = document.createElement('div');
  actions.className = 'code-block-actions';

  const wrapBtn = document.createElement('button');
  wrapBtn.type = 'button';
  wrapBtn.className = 'code-block-btn';
  wrapBtn.setAttribute('aria-pressed', 'false');
  wrapBtn.textContent = 'Wrap';
  wrapBtn.addEventListener('click', (event) => {
    event.preventDefault();
    event.stopPropagation();
    const wrapped = dom.dataset.wrap === 'true';
    dom.dataset.wrap = wrapped ? 'false' : 'true';
    wrapBtn.setAttribute('aria-pressed', wrapped ? 'false' : 'true');
  });
  actions.appendChild(wrapBtn);

  const inspectBtn = document.createElement('button');
  inspectBtn.type = 'button';
  inspectBtn.className = 'code-block-btn';
  inspectBtn.setAttribute('aria-label', 'Open code in side pane');
  inspectBtn.textContent = 'Pane';
  inspectBtn.addEventListener('click', (event) => {
    event.preventDefault();
    event.stopPropagation();
    useArtifactStore.getState().open({
      code: currentNode.textContent,
      language,
    });
  });
  // Follows the store: a saved answer is drawn before the pane beside it is ready.
  const offerPane = ({ paneCount }: { paneCount: number }) => {
    inspectBtn.hidden = paneCount === 0;
  };
  offerPane(useArtifactStore.getState());
  const stopFollowing = useArtifactStore.subscribe(offerPane);
  actions.appendChild(inspectBtn);

  let copyResetTimer: ReturnType<typeof setTimeout> | null = null;
  const copyBtn = document.createElement('button');
  copyBtn.type = 'button';
  copyBtn.className = 'code-block-btn code-block-btn--copy';
  copyBtn.setAttribute('aria-label', 'Copy code');
  copyBtn.textContent = 'Copy';
  copyBtn.addEventListener('click', (event) => {
    event.preventDefault();
    event.stopPropagation();
    void copyText(currentNode.textContent).then((copied) => {
      if (!copied) {
        toast.error("Couldn't copy the code");
        return;
      }
      copyBtn.textContent = 'Copied';
      copyBtn.dataset.copied = 'true';
      if (copyResetTimer !== null) clearTimeout(copyResetTimer);
      copyResetTimer = setTimeout(() => {
        copyBtn.textContent = 'Copy';
        delete copyBtn.dataset.copied;
        copyResetTimer = null;
      }, 1600);
    });
  });
  actions.appendChild(copyBtn);

  header.appendChild(actions);
  dom.appendChild(header);

  const pre = document.createElement('pre');
  if (sourceLines) pre.setAttribute('data-source-lines', sourceLines);
  const contentDOM = pre.appendChild(document.createElement('code'));
  if (language) contentDOM.className = `${prefix}${language}`;
  dom.appendChild(pre);

  return {
    dom,
    contentDOM,
    update: (next: ProseMirrorNode) => {
      if (
        next.type !== node.type
        || languageOf(next) !== language
        || (typeof next.attrs.sourceLines === 'string' && next.attrs.sourceLines ? next.attrs.sourceLines : null) !== sourceLines
      ) {
        return false;
      }
      currentNode = next;
      return true;
    },
    ignoreMutation: (mutation: { type: string; target: Node }) =>
      header.contains(mutation.target) || mutation.target === dom,
    destroy: () => {
      stopFollowing();
      if (copyResetTimer !== null) clearTimeout(copyResetTimer);
    },
  };
}

function CodeBlockView({ node, editor, extension, decorations }: NodeViewProps) {
  const language = languageOf(node);
  const sourceLines = typeof node.attrs.sourceLines === 'string' && node.attrs.sourceLines ? node.attrs.sourceLines : undefined;
  const prefix = (extension.options as { languageClassPrefix?: string }).languageClassPrefix ?? 'language-';
  const code = <NodeViewContent<'code'> as="code" className={language ? `${prefix}${language}` : undefined} />;
  const streaming = decorations.some((decoration) => (decoration.spec as { streamingBlock?: boolean }).streamingBlock);

  if (language !== 'mermaid' || editor.isEditable || streaming) {
    return <NodeViewWrapper as="pre" data-source-lines={sourceLines}>{code}</NodeViewWrapper>;
  }
  return (
    <NodeViewWrapper as="figure" className="diagram-figure" data-source-lines={sourceLines}>
      <MermaidFigure source={node.textContent}>{code}</MermaidFigure>
    </NodeViewWrapper>
  );
}

/**
 * The lowlight code block, drawn by a node view that turns a closed ```mermaid
 * fence into a diagram in read-only editors and wraps other languages in a
 * lightweight pure-DOM header bar with copy/wrap/pane actions. Editable notes
 * keep ProseMirror's native `<pre><code>` view.
 */
export const CodeBlockWithDiagrams = CodeBlockLowlight.extend({
  addNodeView() {
    if (this.editor.options.editable) return null;
    const diagramView = ReactNodeViewRenderer(CodeBlockView, { contentDOMElementTag: 'span' });
    const prefix = this.options.languageClassPrefix ?? 'language-';
    return (props) => (languageOf(props.node) === 'mermaid' ? diagramView(props) : framedCodeBlock(props.node, prefix));
  },
});
