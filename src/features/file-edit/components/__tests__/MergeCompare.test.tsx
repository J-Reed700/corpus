import { EditorView } from '@codemirror/view';
import { act, render, screen } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { describe, expect, it, vi } from 'vitest';

import { MergeCompare } from '../MergeCompare';

const getEditors = () => {
  const nodes = document.querySelectorAll<HTMLElement>('.cm-mergeViewEditor .cm-editor');
  expect(nodes).toHaveLength(2);
  return [...nodes].map((el) => EditorView.findFromDOM(el) as EditorView);
};

describe('MergeCompare conflict safety & hunk acceptance', () => {
  it('preserves user edits when external disk updates arrive while dirty and offers explicit reload', async () => {
    const user = userEvent.setup();
    const onChange = vi.fn();
    const { rerender } = render(
      <MergeCompare
        path="src/app.ts"
        disk={'disk v1\nshared\n'}
        mine={'mine v1\nshared\n'}
        onChange={onChange}
        onSave={vi.fn()}
      />,
    );

    const [, right] = getEditors();
    act(() => {
      right.dispatch({
        changes: { from: 0, to: right.state.doc.length, insert: 'user custom merge\nshared\n' },
      });
    });
    expect(onChange).toHaveBeenLastCalledWith('user custom merge\nshared\n');

    // External disk update arrives while user has unsaved merge edits.
    rerender(
      <MergeCompare
        path="src/app.ts"
        disk={'disk v2\nshared\n'}
        mine={'mine v1\nshared\n'}
        onChange={onChange}
        onSave={vi.fn()}
      />,
    );

    // User's merged right-side buffer is NEVER silently wiped.
    const [leftAfter, rightAfter] = getEditors();
    expect(rightAfter.state.doc.toString()).toBe('user custom merge\nshared\n');
    expect(screen.getByRole('alert')).toHaveTextContent(/changed on disk again/i);

    // Explicit "Reload disk side" updates only the left pane and keeps right edits intact.
    await user.click(screen.getByRole('button', { name: 'Reload disk side' }));
    expect(leftAfter.state.doc.toString()).toBe('disk v2\nshared\n');
    expect(rightAfter.state.doc.toString()).toBe('user custom merge\nshared\n');
  });

  it('applies the disk hunk into the right editor on Accept Left', async () => {
    const user = userEvent.setup();
    const onChange = vi.fn();
    render(
      <MergeCompare
        path="src/app.ts"
        disk={'const x = 2;\n'}
        mine={'const x = 1;\n'}
        onChange={onChange}
        onSave={vi.fn()}
      />,
    );

    await user.click(screen.getByRole('button', { name: 'Accept Left' }));
    const [, right] = getEditors();
    expect(right.state.doc.toString()).toBe('const x = 2;\n');
    expect(onChange).toHaveBeenCalledWith('const x = 2;\n');
  });
});
