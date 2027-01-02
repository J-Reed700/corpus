import { render, screen } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { describe, expect, it } from 'vitest';

import { ProgressBar } from '../display/ProgressBar';
import { Input } from '../input';
import { PageHeader } from '../layout/PageHeader';
import { Badge } from '../primitives/badge';
import { Button } from '../primitives/button';
import { Card } from '../primitives/card';
import { Tabs, TabsContent, TabsList, TabsTrigger } from '../primitives/tabs';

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
});

describe('Card and PageHeader Option A styling', () => {
  it('renders Card with bg-surface, border-border-subtle, and shadow-sm', () => {
    render(<Card data-testid="card">Card body</Card>);
    const card = screen.getByTestId('card');
    expect(card.className).toContain('bg-surface');
    expect(card.className).toContain('border-border-subtle');
    expect(card.className).toContain('shadow-sm');
  });

  it('renders PageHeader title with crisp architectural sans typography', () => {
    render(<PageHeader title="Library" meta="3 documents" />);
    const heading = screen.getByRole('heading', { level: 1, name: 'Library' });
    expect(heading.className).toContain('font-sans');
    expect(heading.className).toContain('font-semibold');
    expect(heading.className).toContain('tracking-[-0.025em]');
  });
});

describe('Badge and ProgressBar primitives', () => {
  it('renders Badge as an inline span with muted semantic variants', () => {
    render(<Badge variant="warning">Needs review</Badge>);
    const badge = screen.getByText('Needs review');
    expect(badge.tagName).toBe('SPAN');
    expect(badge.className).toContain('bg-warning-muted');
    expect(badge.className).toContain('text-warning-fg');
    expect(badge.className).not.toContain('hover:opacity-90');
  });

  it('renders GPU-composited ProgressBar with scaleX transform and indeterminate state', () => {
    const { container, rerender } = render(<ProgressBar value={40} ariaLabel="Indexing" />);
    const bar = screen.getByRole('progressbar', { name: 'Indexing' });
    expect(bar).toHaveAttribute('aria-valuenow', '40');
    expect(bar).toHaveAttribute('aria-valuemax', '100');
    const indicator = container.querySelector('[data-slot="progress-indicator"]') as HTMLElement;
    expect(indicator.style.transform).toBe('scaleX(0.4)');

    rerender(<ProgressBar value={null} ariaLabel="Indexing" />);
    expect(screen.getByRole('progressbar', { name: 'Indexing' })).toHaveAttribute('data-state', 'indeterminate');
  });
});
