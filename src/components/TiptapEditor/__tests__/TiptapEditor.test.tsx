import { act, fireEvent, render, waitFor } from '@testing-library/react';
import { MemoryRouter } from 'react-router';
import { describe, expect, it, vi } from 'vitest';

import { flushPendingSaves } from '@/lib/lifecycle/pendingSaves';

import { TiptapEditor } from '../TiptapEditor';

import type { Editor } from '@tiptap/react';

const captured = vi.hoisted(() => ({ editor: null as Editor | null }));
vi.mock('@tiptap/react', async (importOriginal) => {
  const actual = await importOriginal<typeof import('@tiptap/react')>();
  return {
    ...actual,
    useEditor: (...args: Parameters<typeof actual.useEditor>) => {
      const editor = actual.useEditor(...args);
      captured.editor = editor;
      return editor;
    },
  };
});

describe('TiptapEditor external content synchronization', () => {
  it('loads and clears external markdown without reporting an edit', async () => {
    const onChange = vi.fn();
    const view = render(<TiptapEditor value="First page." onChange={onChange} />, {
      wrapper: MemoryRouter,
    });
    await waitFor(() => expect(view.getByRole('textbox')).toHaveTextContent('First page.'));
    expect(onChange).not.toHaveBeenCalled();

    view.rerender(
      <TiptapEditor
        value={'## Loaded page\n\nA **new** claim [7].'}
        onChange={onChange}
        citationNumbers={[7]}
      />,
    );
    await waitFor(() => {
      expect(view.getByRole('heading', { name: 'Loaded page', level: 2 })).toBeInTheDocument();
      expect(view.container.querySelector('strong')).toHaveTextContent('new');
      expect(view.container.querySelector('[data-cite="7"]')).toHaveTextContent('[7]');
    });
    expect(onChange).not.toHaveBeenCalled();

    view.rerender(<TiptapEditor value="" onChange={onChange} />);
    await waitFor(() => expect(view.getByRole('textbox')).toHaveTextContent(/^$/));
    expect(onChange).not.toHaveBeenCalled();
  });

  it('reports subsequent edits once using the latest onChange callback', async () => {
    const previousOnChange = vi.fn();
    const onChange = vi.fn();
    const view = render(<TiptapEditor value="First page." onChange={previousOnChange} />, {
      wrapper: MemoryRouter,
    });
    await waitFor(() => expect(view.getByRole('textbox')).toHaveTextContent('First page.'));

    view.rerender(<TiptapEditor value="Loaded page." onChange={onChange} />);
    await waitFor(() => expect(view.getByRole('textbox')).toHaveTextContent('Loaded page.'));
    expect(onChange).not.toHaveBeenCalled();

    act(() => {
      const editor = captured.editor!;
      editor.chain().setTextSelection(editor.state.doc.content.size - 1).insertContent(' Edited.').run();
    });
    expect(previousOnChange).not.toHaveBeenCalled();
    expect(onChange).toHaveBeenCalledExactlyOnceWith('Loaded page. Edited.');

    // A controlled parent echo must neither report another edit nor reset the cursor.
    const selection = captured.editor!.state.selection.from;
    view.rerender(<TiptapEditor value="Loaded page. Edited." onChange={onChange} />);
    expect(onChange).toHaveBeenCalledTimes(1);
    expect(captured.editor!.state.selection.from).toBe(selection);
  });

  it('sends a wikilink click to the latest handler, not the one the editor was built with', async () => {
    const first = vi.fn();
    const latest = vi.fn();
    const view = render(<TiptapEditor value="See [[Bread]]." onChange={vi.fn()} onWikilinkClick={first} />, {
      wrapper: MemoryRouter,
    });
    await waitFor(() => expect(view.container.querySelector('[data-wikilink-decoration], [data-wikilink]')).not.toBeNull());
    view.rerender(<TiptapEditor value="See [[Bread]]." onChange={vi.fn()} onWikilinkClick={latest} />);

    const target = view.container.querySelector('[data-wikilink-decoration], [data-wikilink]')!;
    const { view: editorView } = captured.editor!;
    editorView.someProp('handleClick', (handle) => handle(editorView, 0, { target } as unknown as MouseEvent));
    expect(latest).toHaveBeenCalledTimes(1);
    expect(first).not.toHaveBeenCalled();
  });

  it('waits for a replacement editor when content changes after teardown', async () => {
    const onChange = vi.fn();
    const view = render(
      <TiptapEditor value="First page [4]." onChange={onChange} citationNumbers={[4]} />,
      { wrapper: MemoryRouter },
    );
    await waitFor(() => expect(view.getByRole('textbox')).toHaveTextContent('First page [4].'));
    const previous = captured.editor!;
    act(() => previous.destroy());
    expect(previous.isDestroyed).toBe(true);

    view.rerender(
      <TiptapEditor value="Next page [7]." onChange={onChange} citationNumbers={[7]} />,
    );
    await waitFor(() => {
      expect(captured.editor).not.toBe(previous);
      expect(captured.editor!.isDestroyed).toBe(false);
      expect(view.getByRole('textbox')).toHaveTextContent('Next page [7].');
      expect(view.container.querySelector('[data-cite="7"]')).toHaveTextContent('[7]');
    });
    expect(onChange).not.toHaveBeenCalled();

    act(() => {
      const editor = captured.editor!;
      editor.chain().setTextSelection(editor.state.doc.content.size - 1).insertContent(' Edited.').run();
    });
    expect(onChange).toHaveBeenCalledExactlyOnceWith('Next page \\[7\\]. Edited.');
  });
});

describe('TiptapEditor debounced markdown serialization', () => {
  it('coalesces rapid edits during a burst and flushes once the debounce settles', async () => {
    vi.useFakeTimers();
    try {
      const onChange = vi.fn();
      const view = render(<TiptapEditor value="Hello" onChange={onChange} />, {
        wrapper: MemoryRouter,
      });
      const editor = captured.editor!;
      expect(editor).not.toBeNull();

      act(() => {
        editor.chain().setTextSelection(editor.state.doc.content.size - 1).insertContent(' w').run();
        editor.chain().setTextSelection(editor.state.doc.content.size - 1).insertContent('o').run();
        editor.chain().setTextSelection(editor.state.doc.content.size - 1).insertContent('r').run();
        editor.chain().setTextSelection(editor.state.doc.content.size - 1).insertContent('l').run();
        editor.chain().setTextSelection(editor.state.doc.content.size - 1).insertContent('d').run();
      });

      // Leading edit emits immediately; the four rapid follow-ups are coalesced.
      expect(onChange).toHaveBeenCalledTimes(1);
      expect(onChange).toHaveBeenLastCalledWith('Hello w');

      act(() => {
        vi.advanceTimersByTime(150);
      });
      expect(onChange).toHaveBeenCalledTimes(2);
      expect(onChange).toHaveBeenLastCalledWith('Hello world');

      view.unmount();
    } finally {
      vi.useRealTimers();
    }
  });

  it('flushes pending debounced edits immediately on blur, pending-save flush, and unmount', async () => {
    vi.useFakeTimers();
    try {
      const onChange = vi.fn();
      const view = render(<TiptapEditor value="Start" onChange={onChange} />, {
        wrapper: MemoryRouter,
      });
      const editor = captured.editor!;

      // Flush on blur
      act(() => {
        editor.chain().setTextSelection(editor.state.doc.content.size - 1).insertContent(' 1').run();
        editor.chain().setTextSelection(editor.state.doc.content.size - 1).insertContent('2').run();
      });
      expect(onChange).toHaveBeenLastCalledWith('Start 1');
      act(() => {
        fireEvent.blur(view.getByRole('textbox'));
      });
      expect(onChange).toHaveBeenLastCalledWith('Start 12');

      // Flush on explicit pending-save lifecycle flush (e.g. navigation / app close)
      act(() => {
        editor.chain().setTextSelection(editor.state.doc.content.size - 1).insertContent(' 3').run();
        editor.chain().setTextSelection(editor.state.doc.content.size - 1).insertContent('4').run();
      });
      expect(onChange).toHaveBeenLastCalledWith('Start 12 3');
      await act(async () => {
        await flushPendingSaves();
      });
      expect(onChange).toHaveBeenLastCalledWith('Start 12 34');

      // Flush on unmount
      act(() => {
        editor.chain().setTextSelection(editor.state.doc.content.size - 1).insertContent(' 5').run();
        editor.chain().setTextSelection(editor.state.doc.content.size - 1).insertContent('6').run();
      });
      expect(onChange).toHaveBeenLastCalledWith('Start 12 34 5');
      view.unmount();
      expect(onChange).toHaveBeenLastCalledWith('Start 12 34 56');
    } finally {
      vi.useRealTimers();
    }
  });
});
