import { render, screen } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { describe, expect, it, vi } from 'vitest';

import { SpacedRepetitionCurve, type SpacedRepetitionCard } from '@/features/learning/recall/SpacedRepetitionCurve';

const cardsWithStability: SpacedRepetitionCard[] = [
  { id: 'c1', dueAt: 1000, intervalDays: 4, reviewCount: 2, stability: 5.0 },
  { id: 'c2', dueAt: 2000, intervalDays: 16, reviewCount: 5, stability: 18.0 },
  { id: 'c3', dueAt: 3000, intervalDays: 0, reviewCount: 0, stability: null },
];

describe('SpacedRepetitionCurve', () => {
  it('computes a real FSRS retrievability forecast when cards have stability and switches 30d/90d horizons', async () => {
    const user = userEvent.setup();
    render(<SpacedRepetitionCurve cards={cardsWithStability} />);

    expect(screen.getByText('30-Day Retention Forecast')).toBeVisible();
    expect(screen.getByText(/Median stability: 11\.5 days/)).toBeVisible();
    expect(screen.getByText(/Projected mean retrievability at day 30:/)).toBeVisible();

    await user.click(screen.getByRole('button', { name: '90d' }));
    expect(screen.getByText('90-Day Retention Forecast')).toBeVisible();
    expect(screen.getByText(/Projected mean retrievability at day 90:/)).toBeVisible();
  });

  it('falls back to the illustrative curve when 0 cards have stability', () => {
    render(
      <SpacedRepetitionCurve
        cards={[{ id: 'new-1', dueAt: 0, intervalDays: 0, reviewCount: 0, stability: null }]}
      />,
    );
    expect(screen.getByText('Retention vs. Time (Illustration)')).toBeVisible();
    expect(screen.getByText(/the curve below is an illustration/)).toBeVisible();
  });

  it('filters cards when clicking an interval histogram tier bar', async () => {
    const user = userEvent.setup();
    const onSelectTier = vi.fn();
    render(
      <SpacedRepetitionCurve
        cards={cardsWithStability}
        selectedTierId={null}
        onSelectTier={onSelectTier}
      />,
    );

    await user.click(screen.getByRole('button', { name: /3–6 days/ }));
    expect(onSelectTier).toHaveBeenCalledWith('tier-3-6');
  });
});
