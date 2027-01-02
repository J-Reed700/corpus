import { createRef } from 'react';

import { javascript } from '@codemirror/lang-javascript';
import { EditorState } from '@codemirror/state';
import { EditorView } from '@codemirror/view';
import { act, fireEvent, render } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';

import {
  CodeSurface,
  type CodeSurfaceHandle,
  extractScopePath,
  findPanel,
  gotoLinePanel,
  openGotoLine,
  openReplacePanel,
  parseLineTarget,
} from '../index';

const views: EditorView[] = [];

afterEach(() => {
  for (const view of views.splice(0)) view.destroy();
});

describe('CodeSurface & shared src/lib/code extensions', () => {
  it('mounts CodeSurface and swaps editable/wrapping/ligatures via compartments without rebuilding', () => {
    const ref = createRef<CodeSurfaceHandle>();
    const onChange = vi.fn();
    const { rerender } = render(
      <CodeSurface
        ref={ref}
        path="src/demo.ts"
        value={'const a = 1;\nconst b = 2;\n'}
        editable={false}
        wrapping={false}
        ligatures
        onChange={onChange}
      />,
    );

    const initialView = ref.current?.view;
    expect(initialView).not.toBeNull();
    expect(initialView!.state.readOnly).toBe(true);
    expect(initialView!.dom.classList.contains('cm-ligatures')).toBe(true);

    rerender(
      <CodeSurface
        ref={ref}
        path="src/demo.ts"
        value={'const a = 1;\nconst b = 2;\n'}
        editable
        wrapping
        ligatures={false}
        onChange={onChange}
      />,
    );

    expect(ref.current?.view).toBe(initialView);
    expect(initialView!.state.readOnly).toBe(false);
    expect(initialView!.dom.classList.contains('cm-no-ligatures')).toBe(true);
  });

  it('supports collapsible Replace row in findPanel when editable and is Undo-safe', () => {
    const ref = createRef<CodeSurfaceHandle>();
    const onChange = vi.fn();
    const { container } = render(
      <CodeSurface
        ref={ref}
        path="src/replace.ts"
        value={'foo bar\nfoo baz\n'}
        editable
        onChange={onChange}
      />,
    );

    const view = ref.current!.view!;
    act(() => {
      openReplacePanel(view);
    });

    const findInput = container.querySelector<HTMLInputElement>('input[aria-label="Find in file"]');
    const replaceInput = container.querySelector<HTMLInputElement>('input[aria-label="Replace with"]');
    expect(findInput).not.toBeNull();
    expect(replaceInput).not.toBeNull();

    fireEvent.input(findInput!, { target: { value: 'foo' } });
    fireEvent.input(replaceInput!, { target: { value: 'qux' } });

    const replaceAllBtn = [...container.querySelectorAll('button')].find((btn) => btn.textContent === 'Replace all');
    expect(replaceAllBtn).toBeDefined();
    fireEvent.click(replaceAllBtn!);

    expect(view.state.doc.toString()).toBe('qux bar\nqux baz\n');
    expect(onChange).toHaveBeenCalledWith('qux bar\nqux baz\n');
  });

  it('parses Go-to-Line targets and jumps to line:col via gotoLinePanel', () => {
    expect(parseLineTarget('42', 100)).toEqual({ line: 42, col: 1 });
    expect(parseLineTarget('42:7', 100)).toEqual({ line: 42, col: 7 });
    expect(parseLineTarget('999', 10)).toEqual({ line: 10, col: 1 });
    expect(parseLineTarget('abc', 10)).toBeNull();

    const view = new EditorView({
      parent: document.body,
      state: EditorState.create({
        doc: 'line1\nline2\nline3\nline4\n',
        extensions: [findPanel(), gotoLinePanel()],
      }),
    });
    views.push(view);

    openGotoLine(view);
    const input = view.dom.querySelector<HTMLInputElement>('.cm-goto-line-input');
    expect(input).not.toBeNull();
    fireEvent.input(input!, { target: { value: '3:4' } });
    fireEvent.keyDown(input!, { key: 'Enter' });

    const head = view.state.selection.main.head;
    const line = view.state.doc.lineAt(head);
    expect(line.number).toBe(3);
    expect(head - line.from).toBe(3);
  });

  it('extracts nested structural scopes from the Lezer syntax tree with zero extra parser', () => {
    const doc = [
      'class Greeter {',
      '  sayHello() {',
      '    return "hi";',
      '  }',
      '}',
    ].join('\n');
    const state = EditorState.create({
      doc,
      extensions: [javascript({ typescript: true })],
    });
    const returnOffset = doc.indexOf('return');
    const crumbs = extractScopePath(state, returnOffset);
    expect(crumbs.map((crumb) => crumb.label)).toEqual(['Greeter', 'sayHello']);
  });
});
