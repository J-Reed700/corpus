import { render, screen } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { describe, expect, it, vi } from 'vitest';

import { Input } from '../input';
import { PageHeader } from '../layout/PageHeader';
import { Button } from '../primitives/button';
import { Card } from '../primitives/card';
import { Tabs, TabsContent, TabsList, TabsTrigger } from '../primitives/tabs';
import { TOOLTIP_DELAY_MS, TOOLTIP_SKIP_DELAY_MS } from '../primitives/tooltip';

describe('Button', () => {
  it('uses action tokens for primary CTA and compact h-8 rounded-lg defaults', () => {
    render(<Button>Save changes</Button>);
    const btn = screen.getByRole('button', { name: 'Save changes' });
    expect(btn.className).toContain('bg-action');
    expect(btn.className).toContain('text-action-fg');
    expect(btn.className).toContain('h-8');
    expect(btn.className).toContain('rounded-lg');
  });

  it('supports outline, secondary, ghost, destructive, and link variants', () => {
    const { rerender } = render(<Button variant="outline">Outline</Button>);
    expect(screen.getByRole('button').className).toContain('border-border-default');
    expect(screen.getByRole('button').className).toContain('shadow-control');

    rerender(<Button variant="secondary">Secondary</Button>);
    expect(screen.getByRole('button').className).toContain('shadow-control');

    rerender(<Button variant="destructive">Delete</Button>);
    expect(screen.getByRole('button').className).toContain('bg-danger');

    rerender(<Button variant="link">Learn more</Button>);
    expect(screen.getByRole('button').className).toContain('text-accent');
  });

  it('renders via asChild without breaking slot composition', () => {
    render(
      <Button asChild>
        <a href="#settings">Open settings</a>
      </Button>,
    );
    const link = screen.getByRole('link', { name: 'Open settings' });
    expect(link).toHaveAttribute('href', '#settings');
    expect(link.className).toContain('bg-action');
  });
});

describe('Input desktop density sizes', () => {
  it('defaults to h-8 rounded-lg and supports sm and lg sizes', () => {
    const { rerender } = render(<Input label="Query" />);
    expect(screen.getByLabelText('Query').className).toContain('h-8');
    expect(screen.getByLabelText('Query').className).toContain('rounded-lg');

    rerender(<Input label="Query" size="sm" />);
    expect(screen.getByLabelText('Query').className).toContain('h-7');

    rerender(<Input label="Query" size="lg" />);
    expect(screen.getByLabelText('Query').className).toContain('h-10');
  });
});

describe('Tabs variants', () => {
  it('defaults to segmented pill variant and switches panels', async () => {
    const user = userEvent.setup();
    render(
      <Tabs defaultValue="general">
        <TabsList>
          <TabsTrigger value="general">General</TabsTrigger>
          <TabsTrigger value="models">Models</TabsTrigger>
        </TabsList>
        <TabsContent value="general">General content</TabsContent>
        <TabsContent value="models">Models content</TabsContent>
      </Tabs>,
    );

    const tablist = screen.getByRole('tablist');
    expect(tablist).toHaveAttribute('data-variant', 'pill');
    const generalTrigger = screen.getByRole('tab', { name: 'General' });
    expect(generalTrigger).toHaveAttribute('data-variant', 'pill');
    expect(generalTrigger.className).toContain('data-[state=active]:bg-surface');
    expect(generalTrigger.className).toContain('data-[state=active]:shadow-sm');
    expect(generalTrigger.className).toContain('data-[state=active]:ring-1');
    expect(screen.getByText('General content')).toBeInTheDocument();

    await user.click(screen.getByRole('tab', { name: 'Models' }));
    expect(screen.getByText('Models content')).toBeInTheDocument();
  });

  it('propagates underline variant from Tabs or TabsList to triggers', () => {
    render(
      <Tabs variant="underline" defaultValue="overview">
        <TabsList>
          <TabsTrigger value="overview">Overview</TabsTrigger>
          <TabsTrigger value="sources">Sources</TabsTrigger>
        </TabsList>
        <TabsContent value="overview">Overview panel</TabsContent>
      </Tabs>,
    );

    expect(screen.getByRole('tablist')).toHaveAttribute('data-variant', 'underline');
    const trigger = screen.getByRole('tab', { name: 'Overview' });
    expect(trigger).toHaveAttribute('data-variant', 'underline');
    expect(trigger.className).toContain('data-[state=active]:border-accent');
  });

  it('allows TabsList to set underline variant independently', () => {
    render(
      <Tabs defaultValue="one">
        <TabsList variant="underline">
          <TabsTrigger value="one">One</TabsTrigger>
        </TabsList>
        <TabsContent value="one">Panel one</TabsContent>
      </Tabs>,
    );

    expect(screen.getByRole('tablist')).toHaveAttribute('data-variant', 'underline');
    expect(screen.getByRole('tab', { name: 'One' })).toHaveAttribute('data-variant', 'underline');
  });
  it('renders a ResizeObserver sliding indicator that moves across tabs and disconnects on unmount', async () => {
    const user = userEvent.setup();
    const observe = vi.fn();
    const disconnect = vi.fn();
    const OriginalResizeObserver = globalThis.ResizeObserver;
    globalThis.ResizeObserver = class {
      observe = observe;
      unobserve = vi.fn();
      disconnect = disconnect;
    } as unknown as typeof ResizeObserver;

    const makeRect = (left: number, width: number, top = 0, height = 28): DOMRect =>
      ({
        left,
        top,
        width,
        height,
        right: left + width,
        bottom: top + height,
        x: left,
        y: top,
        toJSON: () => ({}),
      }) as DOMRect;

    const rectSpy = vi.spyOn(HTMLElement.prototype, 'getBoundingClientRect').mockImplementation(function (
      this: HTMLElement,
    ) {
      if (this.getAttribute('role') === 'tablist') return makeRect(10, 200, 0, 32);
      if (this.textContent === 'General') return makeRect(14, 72, 2, 28);
      if (this.textContent === 'Models') return makeRect(90, 68, 2, 28);
      return makeRect(0, 0, 0, 0);
    });

    try {
      const { unmount } = render(
        <Tabs defaultValue="general">
          <TabsList>
            <TabsTrigger value="general">General</TabsTrigger>
            <TabsTrigger value="models">Models</TabsTrigger>
          </TabsList>
          <TabsContent value="general">General content</TabsContent>
          <TabsContent value="models">Models content</TabsContent>
        </Tabs>,
      );

      expect(observe).toHaveBeenCalled();
      expect(screen.getByRole('tablist')).toHaveAttribute('data-indicator-active', 'true');
      const indicator = screen.getByTestId('tabs-active-indicator');
      expect(indicator.style.width).toBe('72px');
      expect(indicator.style.transform).toBe('translate(4px, 2px)');

      await user.click(screen.getByRole('tab', { name: 'Models' }));
      expect(screen.getByTestId('tabs-active-indicator').style.width).toBe('68px');
      expect(screen.getByTestId('tabs-active-indicator').style.transform).toBe('translate(80px, 2px)');

      unmount();
      expect(disconnect).toHaveBeenCalled();
    } finally {
      rectSpy.mockRestore();
      globalThis.ResizeObserver = OriginalResizeObserver;
    }
  });
});

describe('Card, PageHeader, and Tooltip cadence', () => {
  it('renders Card with bg-surface, border-border-subtle, and shadow-sm', () => {
    render(<Card data-testid="card">Card body</Card>);
    const card = screen.getByTestId('card');
    expect(card.className).toContain('bg-surface');
    expect(card.className).toContain('border-border-subtle');
    expect(card.className).toContain('shadow-sm');
  });

  it('renders PageHeader title in architectural (default) and editorial serif variants', () => {
    const { rerender } = render(<PageHeader title="Library" meta="3 documents" />);
    const heading = screen.getByRole('heading', { level: 1, name: 'Library' });
    expect(heading.className).toContain('font-sans');
    expect(heading.className).toContain('font-semibold');
    expect(heading.className).toContain('tracking-[-0.025em]');
    expect(heading.closest('header')).toHaveAttribute('data-variant', 'architectural');

    rerender(<PageHeader title="Journal" variant="editorial" />);
    const editorialHeading = screen.getByRole('heading', { level: 1, name: 'Journal' });
    expect(editorialHeading.className).toContain('font-serif');
    expect(editorialHeading.className).toContain('editorial-display');
    expect(editorialHeading.closest('header')).toHaveAttribute('data-variant', 'editorial');
  });

  it('normalizes shared tooltip cadence to 350ms with 200ms skipDelayDuration', () => {
    expect(TOOLTIP_DELAY_MS).toBe(350);
    expect(TOOLTIP_SKIP_DELAY_MS).toBe(200);
  });
});
