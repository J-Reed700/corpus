import { useMemo, useState } from 'react';

import { CheckCircle2, Layers, TrendingUp, X } from 'lucide-react';

import { fsrsRetrievability } from '@/features/learning/recall/flashcards/retrieval';
import { cn } from '@/lib/dom/utils';

export interface SpacedRepetitionCard {
  id: string;
  dueAt: number;
  intervalDays: number;
  reviewCount: number;
  stability?: number | null;
}

export type IntervalTierId = 'initial' | 'tier-1-2' | 'tier-3-6' | 'tier-7-13' | 'tier-14-plus';

export interface SpacedRepetitionCurveProps {
  cards: SpacedRepetitionCard[];
  selectedTierId?: IntervalTierId | null;
  onSelectTier?: (tierId: IntervalTierId | null) => void;
}

interface TierDefinition {
  id: IntervalTierId;
  label: string;
  rangeDescription: string;
  filter: (card: SpacedRepetitionCard) => boolean;
  colorClass: string;
  barClass: string;
}

export const INTERVAL_TIERS: readonly TierDefinition[] = [
  {
    id: 'initial',
    label: 'Initial (< 1 day)',
    rangeDescription: 'New or recently missed',
    filter: (c) => c.intervalDays < 1,
    colorClass: 'text-text-muted',
    barClass: 'bg-text-muted/50',
  },
  {
    id: 'tier-1-2',
    label: '1–2 days',
    rangeDescription: 'Short gaps',
    filter: (c) => c.intervalDays >= 1 && c.intervalDays < 3,
    colorClass: 'text-warning-fg',
    barClass: 'bg-warning',
  },
  {
    id: 'tier-3-6',
    label: '3–6 days',
    rangeDescription: 'Building stability',
    filter: (c) => c.intervalDays >= 3 && c.intervalDays < 7,
    colorClass: 'text-accent',
    barClass: 'bg-accent',
  },
  {
    id: 'tier-7-13',
    label: '1 week (7–13 days)',
    rangeDescription: 'Consolidating',
    filter: (c) => c.intervalDays >= 7 && c.intervalDays < 14,
    colorClass: 'text-success-fg',
    barClass: 'bg-success/65',
  },
  {
    id: 'tier-14-plus',
    label: '2+ weeks (14+ days)',
    rangeDescription: 'Mature intervals',
    filter: (c) => c.intervalDays >= 14,
    colorClass: 'text-text-primary',
    barClass: 'bg-success',
  },
];

export function matchesIntervalTier(card: Pick<SpacedRepetitionCard, 'intervalDays'>, tierId: IntervalTierId): boolean {
  const tier = INTERVAL_TIERS.find((item) => item.id === tierId);
  return tier ? tier.filter({ id: '', dueAt: 0, reviewCount: 0, intervalDays: card.intervalDays }) : true;
}

const CHART_LEFT = 48;
const CHART_RIGHT = 572;
const CHART_TOP = 26;
const CHART_BOTTOM = 190;
const CHART_WIDTH = CHART_RIGHT - CHART_LEFT;
const CHART_HEIGHT = CHART_BOTTOM - CHART_TOP;

function xForDay(day: number, horizon: number): number {
  return CHART_LEFT + (Math.max(0, Math.min(horizon, day)) / horizon) * CHART_WIDTH;
}

function yForRetention(retention: number): number {
  return CHART_BOTTOM - Math.max(0, Math.min(1, retention)) * CHART_HEIGHT;
}

interface ForecastPoint {
  day: number;
  mean: number;
  p25: number;
  p75: number;
}

function quantile(sorted: number[], q: number): number {
  if (sorted.length === 0) return 0;
  const pos = (sorted.length - 1) * q;
  const base = Math.floor(pos);
  const rest = pos - base;
  const next = sorted[base + 1];
  return next !== undefined ? sorted[base] + rest * (next - sorted[base]) : sorted[base];
}

function computeAggregateForecast(stabilities: number[], horizonDays: number): ForecastPoint[] {
  const steps = horizonDays === 90 ? 45 : 30;
  const points: ForecastPoint[] = [];
  for (let i = 0; i <= steps; i++) {
    const day = (i / steps) * horizonDays;
    const values = stabilities.map((s) => fsrsRetrievability(day, s)).sort((a, b) => a - b);
    const mean = values.reduce((sum, v) => sum + v, 0) / values.length;
    points.push({
      day,
      mean,
      p25: quantile(values, 0.25),
      p75: quantile(values, 0.75),
    });
  }
  return points;
}

function polylinePath(points: Array<{ x: number; y: number }>): string {
  return points.map((pt, idx) => `${idx === 0 ? 'M' : 'L'} ${pt.x.toFixed(1)} ${pt.y.toFixed(1)}`).join(' ');
}

export function SpacedRepetitionCurve({ cards, selectedTierId = null, onSelectTier }: SpacedRepetitionCurveProps) {
  const [horizonDays, setHorizonDays] = useState<30 | 90>(30);

  const stabilities = useMemo(
    () => cards
      .map((card) => card.stability)
      .filter((s): s is number => typeof s === 'number' && Number.isFinite(s) && s > 0),
    [cards],
  );
  const hasRealStability = stabilities.length > 0;

  const forecast = useMemo(
    () => (hasRealStability ? computeAggregateForecast(stabilities, horizonDays) : []),
    [hasRealStability, stabilities, horizonDays],
  );

  const unreviewedPath = useMemo(() => {
    const steps = 30;
    const pts = Array.from({ length: steps + 1 }, (_, i) => {
      const day = (i / steps) * horizonDays;
      // Reference single-exposure decay with S = 1 day.
      const r = fsrsRetrievability(day, 1);
      return { x: xForDay(day, horizonDays), y: yForRetention(r) };
    });
    return polylinePath(pts);
  }, [horizonDays]);

  const meanPath = useMemo(() => {
    if (!forecast.length) return '';
    return polylinePath(forecast.map((pt) => ({ x: xForDay(pt.day, horizonDays), y: yForRetention(pt.mean) })));
  }, [forecast, horizonDays]);

  const bandPath = useMemo(() => {
    if (stabilities.length < 2 || !forecast.length) return '';
    const upper = forecast.map((pt) => ({ x: xForDay(pt.day, horizonDays), y: yForRetention(pt.p75) }));
    const lower = forecast.slice().reverse().map((pt) => ({ x: xForDay(pt.day, horizonDays), y: yForRetention(pt.p25) }));
    return `${polylinePath(upper)} ${lower.map((pt) => `L ${pt.x.toFixed(1)} ${pt.y.toFixed(1)}`).join(' ')} Z`;
  }, [forecast, horizonDays, stabilities.length]);

  const medianStability = useMemo(() => {
    if (!stabilities.length) return null;
    const sorted = [...stabilities].sort((a, b) => a - b);
    return quantile(sorted, 0.5);
  }, [stabilities]);

  const endRetentionPct = forecast.length > 0 ? Math.round(forecast[forecast.length - 1].mean * 100) : null;

  const tierDistribution = useMemo(() => {
    const total = cards.length;
    return INTERVAL_TIERS.map((tier) => {
      const matching = cards.filter(tier.filter);
      const count = matching.length;
      const percentage = total > 0 ? Math.round((count / total) * 100) : 0;
      return {
        ...tier,
        count,
        percentage,
      };
    });
  }, [cards]);

  const matureCardsCount = useMemo(
    () => cards.filter((c) => c.intervalDays >= 14).length,
    [cards],
  );

  const ticks = horizonDays === 90 ? [0, 7, 14, 30, 60, 90] : [0, 1, 3, 7, 14, 30];
  const interactiveTiers = Boolean(onSelectTier);
  const selectedTier = selectedTierId ? INTERVAL_TIERS.find((t) => t.id === selectedTierId) : null;

  return (
    <section
      aria-label="How your reviews are spaced"
      className="rounded-xl border border-border-subtle bg-surface-sunken/35 p-4"
    >
      {/* Header */}
      <div className="flex flex-wrap items-center justify-between gap-2.5">
        <div>
          <div className="inline-flex items-center gap-1.5 text-xxs font-semibold uppercase tracking-[.14em] text-accent">
            <TrendingUp size={13} aria-hidden="true" />
            <span>Spaced practice · FSRS</span>
          </div>
          <h3 className="mt-0.5 font-sans text-base font-semibold tracking-tight text-text-primary">
            How your reviews are spaced
          </h3>
        </div>

        <div className="flex flex-wrap items-center gap-2">
          <span className="inline-flex items-center gap-1.5 rounded-full bg-surface px-2.5 py-0.5 text-xs font-medium text-text-secondary">
            <Layers size={12} className="text-accent" aria-hidden="true" />
            <span>{cards.length} scheduled cards</span>
          </span>
          {cards.length > 0 && (
            <span className="inline-flex items-center gap-1 rounded-full bg-success-muted px-2.5 py-0.5 text-xs font-medium text-success-fg">
              <CheckCircle2 size={12} aria-hidden="true" />
              <span>{matureCardsCount} mature (14+ days)</span>
            </span>
          )}
        </div>
      </div>

      <p className="mt-1 text-xs leading-relaxed text-text-secondary">
        {hasRealStability
          ? `Computed directly from FSRS stability across ${stabilities.length} reviewed ${stabilities.length === 1 ? 'card' : 'cards'} using R(t) = (1 + (19/81) · t / S)^-0.5.${medianStability != null ? ` Median stability: ${medianStability.toFixed(1)} days.` : ''}${endRetentionPct != null ? ` Projected mean retrievability at day ${horizonDays}: ${endRetentionPct}%.` : ''}`
          : 'Memories fade without use, and each successful recall lets the next gap grow. Review at least one card to plot your deck’s live FSRS retrievability curve; the curve below is an illustration.'}
      </p>

      {/* Forecast Chart (left) + Clickable Interval Histogram (right) */}
      <div className="mt-3.5 grid items-start gap-4 border-t border-border-subtle pt-3.5 lg:grid-cols-[1.2fr_1fr]">
        <div className="rounded-lg bg-surface p-3">
          <div className="flex flex-wrap items-center justify-between gap-2 pb-2">
            <div className="flex items-center gap-2">
              <span className="text-xs font-medium text-text-primary">
                {hasRealStability ? `${horizonDays}-Day Retention Forecast` : 'Retention vs. Time (Illustration)'}
              </span>
              {hasRealStability && (
                <div role="group" aria-label="Forecast horizon" className="inline-flex rounded-md border border-border-subtle bg-surface-sunken p-0.5 text-xxs">
                  {([30, 90] as const).map((days) => (
                    <button
                      key={days}
                      type="button"
                      aria-pressed={horizonDays === days}
                      onClick={() => setHorizonDays(days)}
                      className={cn(
                        'rounded px-1.5 py-0.5 font-mono text-xxs transition-colors',
                        horizonDays === days ? 'bg-surface font-semibold text-text-primary shadow-2xs' : 'text-text-muted hover:text-text-primary',
                      )}
                    >
                      {days}d
                    </button>
                  ))}
                </div>
              )}
            </div>
            <div className="flex flex-wrap items-center gap-3 text-xxs">
              <span className="inline-flex items-center gap-1.5 text-text-muted">
                <span className="inline-block h-0.5 w-3 border-b border-dashed border-text-muted" />
                <span>1-day baseline</span>
              </span>
              <span className="inline-flex items-center gap-1.5 font-medium text-accent">
                <span className="inline-block h-0.5 w-3 bg-accent" />
                <span>{hasRealStability ? 'Your deck mean R(t)' : 'Spaced reviews'}</span>
              </span>
            </div>
          </div>

          <div className="overflow-x-auto">
            <svg
              viewBox="0 0 600 220"
              className="h-36 w-full min-w-[380px] select-none"
              aria-label={hasRealStability
                ? `FSRS ${horizonDays}-day aggregate retrievability forecast for ${stabilities.length} cards`
                : 'Illustration: recall fading without review, and gaps growing with each review'}
              role="img"
            >
              {/* Horizontal grid lines */}
              {[1, 0.75, 0.5, 0.25].map((pct) => {
                const y = yForRetention(pct);
                return (
                  <g key={pct}>
                    <line x1={CHART_LEFT} y1={y} x2={CHART_RIGHT} y2={y} stroke="currentColor" strokeOpacity="0.08" />
                    <text x={CHART_LEFT - 7} y={y + 3.5} textAnchor="end" className="fill-text-muted text-xxs tabular-nums">
                      {Math.round(pct * 100)}%
                    </text>
                  </g>
                );
              })}
              <text x={CHART_LEFT - 7} y={CHART_BOTTOM + 4} textAnchor="end" className="fill-text-muted text-xxs tabular-nums">0%</text>

              {/* 90% FSRS desired retention guide */}
              <line
                x1={CHART_LEFT}
                y1={yForRetention(0.9)}
                x2={CHART_RIGHT}
                y2={yForRetention(0.9)}
                className="stroke-success/55"
                strokeWidth="1"
                strokeDasharray="3 3"
              />
              <text x={CHART_RIGHT - 2} y={yForRetention(0.9) - 4} textAnchor="end" className="fill-success-fg text-xxs">
                90% target
              </text>

              {/* X Axis line & ticks */}
              <line x1={CHART_LEFT} y1={CHART_BOTTOM} x2={CHART_RIGHT} y2={CHART_BOTTOM} stroke="currentColor" strokeOpacity="0.2" strokeWidth="1" />
              {ticks.map((day) => {
                const x = xForDay(day, horizonDays);
                return (
                  <g key={day}>
                    {day > 0 && (
                      <line x1={x} y1={CHART_TOP} x2={x} y2={CHART_BOTTOM} stroke="currentColor" strokeOpacity="0.06" strokeDasharray="2 2" />
                    )}
                    <text x={x} y={CHART_BOTTOM + 16} textAnchor="middle" className="fill-text-secondary text-xxs tabular-nums">
                      {day === 0 ? 'Now' : `D${day}`}
                    </text>
                  </g>
                );
              })}

              {/* 1-day stability reference decay */}
              <path
                d={unreviewedPath}
                fill="none"
                className="stroke-text-muted/60"
                strokeWidth="1.5"
                strokeDasharray="4 4"
              />

              {hasRealStability ? (
                <>
                  {/* Interquartile envelope when 2+ cards have stability */}
                  {bandPath && (
                    <path d={bandPath} className="fill-accent/12" stroke="none" />
                  )}
                  {/* Mean aggregate retrievability curve */}
                  <path
                    d={meanPath}
                    fill="none"
                    className="stroke-accent"
                    strokeWidth="2.5"
                    strokeLinecap="round"
                    strokeLinejoin="round"
                  />
                  {/* Endpoint marker */}
                  {forecast.length > 0 && (
                    <circle
                      cx={xForDay(horizonDays, horizonDays)}
                      cy={yForRetention(forecast[forecast.length - 1].mean)}
                      r="3.5"
                      className="fill-accent"
                    />
                  )}
                </>
              ) : (
                <>
                  {/* Illustrative expanding spaced-repetition resets when 0 cards have stability */}
                  <path d="M 48 26 Q 90 70, 128 96" fill="none" className="stroke-accent" strokeWidth="2.25" />
                  <line x1="128" y1="96" x2="128" y2="26" className="stroke-accent" strokeWidth="1.25" strokeDasharray="2 2" />
                  <circle cx="128" cy="26" r="3" className="fill-accent" />

                  <path d="M 128 26 Q 172 62, 214 78" fill="none" className="stroke-accent" strokeWidth="2.25" />
                  <line x1="214" y1="78" x2="214" y2="26" className="stroke-accent" strokeWidth="1.25" strokeDasharray="2 2" />
                  <circle cx="214" cy="26" r="3" className="fill-accent" />

                  <path d="M 214 26 Q 272 52, 326 66" fill="none" className="stroke-accent" strokeWidth="2.25" />
                  <line x1="326" y1="66" x2="326" y2="26" className="stroke-accent" strokeWidth="1.25" strokeDasharray="2 2" />
                  <circle cx="326" cy="26" r="3" className="fill-accent" />

                  <path d="M 326 26 Q 430 44, 572 54" fill="none" className="stroke-accent" strokeWidth="2.25" />
                  <circle cx="572" cy="54" r="3" className="fill-accent" />
                </>
              )}
            </svg>
          </div>
        </div>

        {/* Clickable Interval Distribution Histogram */}
        <div className="flex flex-col justify-between rounded-lg bg-surface p-3">
          <div className="flex items-center justify-between gap-2 border-b border-border-subtle pb-2">
            <h4 className="font-sans text-xs font-semibold text-text-primary">
              Your Cards Across Interval Tiers
            </h4>
            {selectedTier && onSelectTier ? (
              <button
                type="button"
                onClick={() => onSelectTier(null)}
                className="inline-flex items-center gap-1 rounded-full bg-accent-muted px-2 py-0.5 text-xxs font-medium text-accent hover:bg-accent-muted/80"
              >
                <span>{selectedTier.label}</span>
                <X size={11} aria-hidden="true" />
              </button>
            ) : (
              <span className="text-xxs tabular-nums text-text-muted">
                {cards.length} total card{cards.length === 1 ? '' : 's'}
              </span>
            )}
          </div>

          <div className="mt-2.5 flex flex-col gap-1.5">
            {tierDistribution.map((tier) => {
              const active = selectedTierId === tier.id;
              const inner = (
                <>
                  <div className="flex items-center justify-between gap-2">
                    <div className="flex min-w-0 items-baseline gap-1.5">
                      <span className={cn('shrink-0 text-xs font-medium', active ? 'text-accent' : 'text-text-primary')}>
                        {tier.label}
                      </span>
                      <span className="hidden min-w-0 truncate text-xxs text-text-muted sm:inline">
                        · {tier.rangeDescription}
                      </span>
                    </div>
                    <div className="flex shrink-0 items-center gap-1.5 tabular-nums">
                      <span className={cn('text-xs font-semibold', tier.colorClass)}>
                        {tier.count}
                      </span>
                      <span className="text-xxs text-text-muted">
                        ({tier.percentage}%)
                      </span>
                    </div>
                  </div>

                  <div className="mt-1 h-1.5 overflow-hidden rounded-full bg-surface-sunken">
                    <div
                      className={cn('h-full w-full origin-left transition-transform duration-200 ease-out motion-reduce:transition-none', tier.barClass)}
                      style={{ transform: `scaleX(${Math.max(0, Math.min(1, tier.percentage / 100))})` }}
                    />
                  </div>
                </>
              );

              if (interactiveTiers) {
                return (
                  <button
                    key={tier.id}
                    type="button"
                    aria-pressed={active}
                    onClick={() => onSelectTier?.(active ? null : tier.id)}
                    className={cn(
                      'w-full rounded-lg px-2 py-1.5 text-left transition-colors focus-visible:outline-hidden focus-visible:ring-2 focus-visible:ring-ring',
                      active
                        ? 'bg-accent-muted/40 ring-1 ring-accent/40'
                        : 'hover:bg-surface-raised',
                    )}
                  >
                    {inner}
                  </button>
                );
              }

              return (
                <div key={tier.id} className="py-1">
                  {inner}
                </div>
              );
            })}
          </div>

          {interactiveTiers && cards.length > 0 && (
            <p className="mt-2 text-xxs text-text-muted">
              Click a tier bar to filter cards below.
            </p>
          )}

          {cards.length === 0 && (
            <p className="mt-2 text-center text-xs text-text-muted">
              No review cards yet. Answer a lesson’s checks or add cards, and they appear here by the gap until their next review.
            </p>
          )}
        </div>
      </div>
    </section>
  );
}
