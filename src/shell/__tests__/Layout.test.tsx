import { render, screen } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { MemoryRouter, Route, Routes } from 'react-router';
import { beforeEach, describe, expect, it, vi } from 'vitest';

import { TooltipProvider } from '@/components/ui/primitives/tooltip';

import { Layout } from '../Layout';

vi.mock('@/features/model/components/Downloads/DownloadsDrawerOnDemand', () => ({ DownloadsDrawerOnDemand: () => null }));
vi.mock('@/features/model/components/Downloads/HeaderDownloadsIndicator', () => ({
  HeaderDownloadsIndicator: () => null,
}));
vi.mock('@/features/model/components/RailEnginePill', () => ({ RailEnginePill: () => null }));
vi.mock('@/features/files/components/IndexingStatus/IndexingStatusRail', () => ({ IndexingStatusRail: () => null }));
vi.mock('@/features/iris', () => ({
  Iris: () => null,
  useIrisStore: (selector: (s: { enabled: boolean }) => unknown) => selector({ enabled: true }),
}));
vi.mock('../RailSpacesSection', () => ({ RailSpacesSection: () => null }));

// The rail renders `null` under the mock above (and on a real idle vault), so
// this list is still the complete set of buttons Layout puts in the nav.
const NAV_LABELS = ['Home', 'Search', 'Library', 'Journal', 'Chat', 'References', 'Explorer', 'Studio', 'Review', 'Memory', 'Import', 'Keyboard shortcuts', 'Settings', 'Collapse sidebar'];

describe('Layout', () => {
  let user: ReturnType<typeof userEvent.setup>;

  const renderLayout = (initialPath = '/home') =>
    render(
      <TooltipProvider>
        <MemoryRouter initialEntries={[initialPath]}>
          <Routes>
            <Route element={<Layout />}>
              <Route path="*" element={<div data-testid="outlet" />} />
            </Route>
          </Routes>
        </MemoryRouter>
      </TooltipProvider>,
    );

  beforeEach(() => {
    user = userEvent.setup();
    vi.clearAllMocks();
    localStorage.clear();
  });

  it('collapses the labeled rail at any desktop width and remembers it', async () => {
    const { unmount } = renderLayout();
    const rail = () => screen.getByRole('navigation', { name: 'Main navigation' }).closest('aside')!;
    expect(rail()).toHaveClass('w-[212px]');

    await user.click(screen.getByRole('button', { name: 'Collapse sidebar' }));
    expect(rail()).not.toHaveClass('w-[212px]');
    expect(screen.getByRole('button', { name: 'Expand sidebar' })).toBeInTheDocument();
    expect(localStorage.getItem('layout.railCompact')).toBe('1');

    unmount();
    renderLayout();
    expect(rail()).not.toHaveClass('w-[212px]');
    await user.click(screen.getByRole('button', { name: 'Expand sidebar' }));
    expect(rail()).toHaveClass('w-[212px]');
  });

  it('provides subtle Back and Forward history navigation affordances in the chrome', async () => {
    renderLayout('/home');
    await user.click(screen.getByLabelText('Library'));
    expect(screen.getByLabelText('Library')).toHaveAttribute('aria-current', 'page');

    await user.click(screen.getByRole('button', { name: 'Back' }));
    expect(screen.getByLabelText('Home')).toHaveAttribute('aria-current', 'page');

    await user.click(screen.getByRole('button', { name: 'Forward' }));
    expect(screen.getByLabelText('Library')).toHaveAttribute('aria-current', 'page');
  });

  it('renders every navigation item once, in rail order', () => {
    renderLayout();
    const nav = screen.getByRole('navigation', { name: 'Main navigation' });
    const buttons = Array.from(nav.querySelectorAll('button')).map((b) => b.getAttribute('aria-label'));
    expect(buttons).toEqual(NAV_LABELS);
  });

  it('has no Activity button: what is running is shown by Iris', () => {
    renderLayout();
    expect(screen.queryByRole('button', { name: /^Activity/ })).not.toBeInTheDocument();
  });

  it('marks the current route with aria-current', () => {
    renderLayout('/search');
    expect(screen.getByLabelText('Search')).toHaveAttribute('aria-current', 'page');
    expect(screen.getByLabelText('Home')).not.toHaveAttribute('aria-current');
  });

  it('maps /daily to the Journal item', () => {
    renderLayout('/daily');
    expect(screen.getByLabelText('Journal')).toHaveAttribute('aria-current', 'page');
  });

  it('marks Review while a review is open, whatever its query says', () => {
    renderLayout('/review?review=r1');
    expect(screen.getByLabelText('Review')).toHaveAttribute('aria-current', 'page');
    expect(screen.getByLabelText('Studio')).not.toHaveAttribute('aria-current');
  });

  it('navigates when an item is clicked', async () => {
    renderLayout('/home');
    await user.click(screen.getByLabelText('Library'));
    expect(screen.getByLabelText('Library')).toHaveAttribute('aria-current', 'page');
    expect(screen.getByLabelText('Home')).not.toHaveAttribute('aria-current');
  });

  it('renders the routed content', () => {
    renderLayout('/chat');
    expect(screen.getByTestId('outlet')).toBeInTheDocument();
  });

  it('styles Sourcework wordmark, Find anything control, and active rail pill for Option A', () => {
    renderLayout('/home');
    const brand = screen.getByLabelText('Sourcework');
    expect(brand.textContent).toBe('Sourcework');
    expect(brand.querySelector('span:last-child')?.className).toContain('font-sans');
    expect(brand.querySelector('span:last-child')?.className).toContain('font-semibold');

    const paletteBtn = screen.getByRole('button', { name: 'Search and commands' });
    expect(paletteBtn.className).toContain('bg-surface');
    expect(paletteBtn.className).toContain('shadow-control');

    const activePill = screen.getByTestId('rail-active-pill');
    expect(activePill.className).toContain('bg-surface');
    expect(activePill.className).toContain('shadow-sm');
    expect(activePill.className).toContain('ring-1');
  });

  it('slides the active rail highlight pill across primary and footer items and cleans up ResizeObserver', async () => {
    const observe = vi.fn();
    const disconnect = vi.fn();
    const OriginalResizeObserver = globalThis.ResizeObserver;
    globalThis.ResizeObserver = class {
      observe = observe;
      unobserve = vi.fn();
      disconnect = disconnect;
    } as unknown as typeof ResizeObserver;

    const rect = (top: number, height: number, left = 10, width = 192): DOMRect =>
      ({
        top,
        bottom: top + height,
        left,
        right: left + width,
        width,
        height,
        x: left,
        y: top,
        toJSON: () => ({}),
      }) as DOMRect;

    const rectSpy = vi.spyOn(HTMLElement.prototype, 'getBoundingClientRect').mockImplementation(function (
      this: HTMLElement,
    ) {
      const label = this.getAttribute('aria-label');
      if (label === 'Main navigation') return rect(100, 600, 10, 192);
      if (label === 'Home') return rect(100, 32);
      if (label === 'Library') return rect(164, 32);
      if (label === 'Settings') return rect(620, 32);
      return rect(100, 420, 10, 192);
    });

    try {
      const { unmount } = renderLayout('/home');
      const pill = screen.getByTestId('rail-active-pill');
      expect(pill.style.transform).toBe('translateY(0px)');
      expect(pill.style.height).toBe('32px');
      expect(observe).toHaveBeenCalled();

      await user.click(screen.getByLabelText('Library'));
      expect(pill.style.transform).toBe('translateY(64px)');
      expect(pill.className).toContain('transition-[transform,height]');

      await user.click(screen.getByLabelText('Settings'));
      expect(pill.style.transform).toBe('translateY(520px)');
      expect(pill.style.height).toBe('32px');

      unmount();
      expect(disconnect).toHaveBeenCalled();
    } finally {
      rectSpy.mockRestore();
      globalThis.ResizeObserver = OriginalResizeObserver;
    }
  });

  it('opens Keyboard shortcuts from the rail button and from pressing ?', async () => {
    renderLayout('/home');

    await user.click(screen.getByRole('button', { name: 'Keyboard shortcuts' }));
    expect(await screen.findByRole('heading', { name: 'Keyboard shortcuts' })).toBeInTheDocument();

    await user.click(screen.getByRole('button', { name: 'Close' }));
    expect(screen.queryByRole('heading', { name: 'Keyboard shortcuts' })).not.toBeInTheDocument();

    await user.keyboard('?');
    expect(await screen.findByRole('heading', { name: 'Keyboard shortcuts' })).toBeInTheDocument();
  });
});
