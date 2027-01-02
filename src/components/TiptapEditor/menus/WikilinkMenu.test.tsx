import { createRef, type MutableRefObject } from 'react';

import { act, fireEvent, render, screen } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';

import { WikilinkMenu, type WikilinkHandlers, type WikilinkSuggestionItem } from './WikilinkMenu';
import { WIKILINK_SUGGEST_PLUGIN_KEY } from '../extensions/wikilink';

import type { Editor } from '@tiptap/react';

const SUGGESTIONS: WikilinkSuggestionItem[] = [
  { id: 'note:1', title: 'Aqueduct Engineering', kind: 'note' },
  { id: 'doc:2', title: 'Vitruvius.pdf', kind: 'document', subtitle: 'PDF' },
  { id: 'note:3', title: 'Concrete Recipes', kind: 'note' },
];

function makeFakeEditor(afterText = '') {
  const calls: string[] = [];
  const tr = { setMeta: vi.fn(() => 'dismiss-tr') };
  const chainObj: Record<string, (...args: unknown[]) => unknown> = {};
  for (const method of ['focus', 'deleteRange', 'insertContent', 'run']) {
    chainObj[method] = (...args: unknown[]) => {
      calls.push(args.length ? `${method}:${JSON.stringify(args[0])}` : method);
      return method === 'run' ? true : chainObj;
    };
  }
  const editor = {
    chain: () => chainObj,
    state: {
      doc: {
        content: { size: 100 },
        textBetween: () => afterText,
      },
    },
    view: {
      state: { tr },
      dispatch: vi.fn(),
      coordsAtPos: vi.fn(() => ({ left: 100, top: 150, bottom: 170 })),
    },
  } as unknown as Editor;

  return { editor, calls, tr };
}

describe('WikilinkMenu', () => {
  beforeEach(() => {
    vi.clearAllMocks();
  });

  it('filters suggestions as the user types [[query and inserts [[Title]] on Enter', () => {
    const { editor, calls } = makeFakeEditor(']]');
    const handlersRef = createRef<WikilinkHandlers>() as MutableRefObject<WikilinkHandlers>;
    render(<WikilinkMenu editor={editor} handlersRef={handlersRef} suggestions={SUGGESTIONS} />);

    expect(screen.queryByRole('listbox')).not.toBeInTheDocument();

    act(() => {
      handlersRef.current.onStateChange({ query: 'vit', from: 10, to: 15 });
    });

    const options = screen.getAllByRole('option');
    expect(options).toHaveLength(1);
    expect(options[0]).toHaveTextContent('Vitruvius.pdf');

    let handled = false;
    act(() => {
      handled = handlersRef.current.onKeyDown('Enter');
    });
    expect(handled).toBe(true);
    // Consumes trailing auto-inserted `]]` when present.
    expect(calls).toEqual([
      'focus',
      'deleteRange:{"from":10,"to":17}',
      'insertContent:"[[Vitruvius.pdf]]"',
      'run',
    ]);
    expect(screen.queryByRole('listbox')).not.toBeInTheDocument();
  });

  it('supports arrow navigation, mouse selection, and Escape dismissal', () => {
    const { editor, calls, tr } = makeFakeEditor('');
    const handlersRef = createRef<WikilinkHandlers>() as MutableRefObject<WikilinkHandlers>;
    render(<WikilinkMenu editor={editor} handlersRef={handlersRef} suggestions={SUGGESTIONS} />);

    act(() => {
      handlersRef.current.onStateChange({ query: '', from: 4, to: 6 });
    });

    const options = screen.getAllByRole('option');
    expect(options).toHaveLength(3);
    expect(options[0]).toHaveAttribute('aria-selected', 'true');

    act(() => {
      handlersRef.current.onKeyDown('ArrowDown');
    });
    expect(screen.getAllByRole('option')[1]).toHaveAttribute('aria-selected', 'true');

    act(() => {
      handlersRef.current.onKeyDown('Escape');
    });
    expect(tr.setMeta).toHaveBeenCalledWith(WIKILINK_SUGGEST_PLUGIN_KEY, 'dismiss');
    expect(editor.view.dispatch).toHaveBeenCalledWith('dismiss-tr');
    expect(screen.queryByRole('listbox')).not.toBeInTheDocument();

    // Reopen and pick with mouse.
    act(() => {
      handlersRef.current.onStateChange({ query: 'con', from: 4, to: 9 });
    });
    fireEvent.mouseDown(screen.getByRole('option', { name: /Concrete Recipes/ }));
    expect(calls).toEqual([
      'focus',
      'deleteRange:{"from":4,"to":9}',
      'insertContent:"[[Concrete Recipes]]"',
      'run',
    ]);
  });
});
