import { language as cmLanguage } from '@codemirror/language';
import { EditorView } from '@codemirror/view';
import { render, waitFor } from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';

import { TextViewer } from '../TextViewer';

const editorDom = () => document.querySelector<HTMLElement>('.cm-editor')!;
const editorView = () => EditorView.findFromDOM(editorDom())!;

describe('TextViewer', () => {
  it('renders read-only virtualized lines marked with sourcework-line for PassageHighlighter', () => {
    const { container } = render(
      <TextViewer content={'first line\nsecond line\nthird line'} language="text" />,
    );

    expect(container.querySelector('[role="region"]')).toHaveAttribute('data-language', 'text');
    expect(editorView().state.readOnly).toBe(true);
    expect(container.querySelector('.cm-content')).toHaveAttribute('contenteditable', 'false');
    const lines = container.querySelectorAll('.cm-line.sourcework-line');
    expect(lines).toHaveLength(3);
    expect(lines[0]).toHaveTextContent('first line');
    expect(lines[2]).toHaveTextContent('third line');
    expect(container.querySelectorAll('.cm-lineNumbers .cm-gutterElement').length).toBeGreaterThanOrEqual(3);
  });

  it('lazily loads the CodeMirror grammar and recolors in place when language changes', async () => {
    const { rerender } = render(
      <TextViewer content="const answer: number = 42;" language="typescript" />,
    );
    const initialEditor = editorDom();

    await waitFor(() => expect(editorView().state.facet(cmLanguage)).not.toBeNull());
    expect(editorDom()).toBe(initialEditor);

    rerender(<TextViewer content="plain notes" language="text" />);
    expect(editorDom()).toBe(initialEditor);
    expect(editorView().state.doc.toString()).toBe('plain notes');
    expect(editorView().state.facet(cmLanguage)).toBeNull();
  });

  it('updates text incrementally without destroying the EditorView', () => {
    const { rerender } = render(<TextViewer content="hello world" language="text" />);
    const mounted = editorDom();

    rerender(<TextViewer content="hello updated world" language="text" />);
    expect(editorDom()).toBe(mounted);
    expect(editorView().state.doc.toString()).toBe('hello updated world');
  });

  it('normalizes CRLF files without spurious mount dispatches and patches appends incrementally', () => {
    const dispatchSpy = vi.spyOn(EditorView.prototype, 'dispatch');
    try {
      const { rerender } = render(<TextViewer content={'line 1\r\nline 2'} language="text" />);
      expect(dispatchSpy).not.toHaveBeenCalled();

      rerender(<TextViewer content={'line 1\r\nline 2\r\nline 3'} language="text" />);
      expect(dispatchSpy).toHaveBeenCalledTimes(1);
      expect(dispatchSpy.mock.calls[0]?.[0]).toMatchObject({
        changes: { from: 13, to: 13, insert: '\nline 3' },
      });
      expect(editorView().state.doc.toString()).toBe('line 1\nline 2\nline 3');
    } finally {
      dispatchSpy.mockRestore();
    }
  });
});
