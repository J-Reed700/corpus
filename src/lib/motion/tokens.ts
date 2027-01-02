/** Durations shared with the CSS custom properties in `src/index.css` (`--duration-*`). */
export const MOTION_DURATION_MS = {
  instant: 80,
  fast: 120,
  base: 180,
  slow: 280,
} as const;

/** One tooltip cadence across the app shell and shared primitives. */
export const TOOLTIP_DELAY_MS = 350;
export const TOOLTIP_SKIP_DELAY_MS = 200;
