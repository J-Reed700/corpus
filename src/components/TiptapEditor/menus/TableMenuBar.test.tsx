import { fireEvent, render, screen } from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';

import { TableMenuBar } from './TableMenuBar';

import type { Editor } from '@tiptap/react';

function makeFakeTableEditor(inTable: boolean) {
  const calls: string[][] = [];
  const table = document.createElement('table');
  const cell = document.createElement('td');
  table.appendChild(cell);
  document.body.appendChild(table);
  vi.spyOn(table, 'getBoundingClientRect').mockReturnValue(new DOMRect(80, 120, 400, 160));

  const editor = {
    isDestroyed: false,
    isEditable: true,
    isActive: (name: string) => inTable && name === 'table',
    on: vi.fn(),
    off: vi.fn(),
    state: { selection: { from: 4 } },
    view: {
      domAtPos: () => ({ node: cell, offset: 0 }),
    },
    chain: () => {
      const steps: string[] = [];
      const proxy = new Proxy({} as Record<string, (...args: unknown[]) => unknown>, {
        get: (_target, prop: string) => () => {
          if (prop === 'run') {
            calls.push(steps);
            return true;
          }
          steps.push(prop);
          return proxy;
        },
      });
      return proxy;
    },
  } as unknown as Editor;

  return {
    editor,
    calls,
    cleanup: () => table.remove(),
  };
}

describe('TableMenuBar', () => {
  it('stays hidden when selection is outside a table', () => {
    const { editor, cleanup } = makeFakeTableEditor(false);
    render(<TableMenuBar editor={editor} />);
    expect(screen.queryByRole('toolbar', { name: 'Table actions' })).not.toBeInTheDocument();
    cleanup();
  });

  it('renders contextual table controls when inside a table and dispatches table commands', () => {
    const { editor, calls, cleanup } = makeFakeTableEditor(true);
    render(<TableMenuBar editor={editor} />);

    expect(screen.getByRole('toolbar', { name: 'Table actions' })).toBeInTheDocument();
    fireEvent.mouseDown(screen.getByRole('button', { name: 'Add row below' }));
    fireEvent.mouseDown(screen.getByRole('button', { name: 'Add column after' }));
    fireEvent.mouseDown(screen.getByRole('button', { name: 'Toggle header row' }));
    fireEvent.mouseDown(screen.getByRole('button', { name: 'Delete row' }));
    fireEvent.mouseDown(screen.getByRole('button', { name: 'Delete column' }));
    fireEvent.mouseDown(screen.getByRole('button', { name: 'Delete table' }));

    expect(calls).toEqual([
      ['focus', 'addRowAfter'],
      ['focus', 'addColumnAfter'],
      ['focus', 'toggleHeaderRow'],
      ['focus', 'deleteRow'],
      ['focus', 'deleteColumn'],
      ['focus', 'deleteTable'],
    ]);
    cleanup();
  });
});
