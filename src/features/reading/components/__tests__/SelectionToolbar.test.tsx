import { render, screen } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import { SelectionToolbar } from '../SelectionToolbar';

describe('SelectionToolbar viewport clamping', () => {
  const originalInnerWidth = window.innerWidth;
  const originalInnerHeight = window.innerHeight;

  beforeEach(() => {
    Object.defineProperty(window, 'innerWidth', { writable: true, configurable: true, value: 800 });
    Object.defineProperty(window, 'innerHeight', { writable: true, configurable: true, value: 600 });
  });

  afterEach(() => {
    Object.defineProperty(window, 'innerWidth', { writable: true, configurable: true, value: originalInnerWidth });
    Object.defineProperty(window, 'innerHeight', { writable: true, configurable: true, value: originalInnerHeight });
  });

  it('flips below the selection when rect.top < 56 and clamps horizontal edges within 12px', () => {
    render(
      <SelectionToolbar
        selection={{
          text: 'Top-left snippet',
          rect: new DOMRect(4, 20, 40, 18),
        }}
        onAddToJournal={vi.fn()}
      />,
    );

    const button = screen.getByRole('button', { name: 'Add to journal' });
    const toolbar = button.closest('[data-placement]') as HTMLElement;
    expect(toolbar).toHaveAttribute('data-placement', 'bottom');
    const top = Number.parseFloat(toolbar.style.top);
    const left = Number.parseFloat(toolbar.style.left);
    expect(top).toBeGreaterThanOrEqual(38);
    expect(left).toBeGreaterThanOrEqual(12);
  });

  it('positions above the selection when there is room and clamps right edge', () => {
    render(
      <SelectionToolbar
        selection={{
          text: 'Right-edge snippet',
          rect: new DOMRect(780, 200, 16, 18),
        }}
        onAddToJournal={vi.fn()}
      />,
    );

    const button = screen.getByRole('button', { name: 'Add to journal' });
    const toolbar = button.closest('[data-placement]') as HTMLElement;
    expect(toolbar).toHaveAttribute('data-placement', 'top');
    const left = Number.parseFloat(toolbar.style.left);
    expect(left).toBeLessThanOrEqual(800 - 12);
  });
});
