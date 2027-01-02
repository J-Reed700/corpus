/**
 * Unified motion tokens and progressive View Transitions helper.
 *
 * Keeps TypeScript animations, CSS custom properties (`src/index.css`),
 * tooltip cadence, and spring configs aligned to one source of truth.
 */

export const MOTION_DURATION_MS = {
  instant: 80,
  fast: 120,
  base: 180,
  slow: 280,
} as const;

export const MOTION_DURATION_S = {
  instant: MOTION_DURATION_MS.instant / 1000,
  fast: MOTION_DURATION_MS.fast / 1000,
  base: MOTION_DURATION_MS.base / 1000,
  slow: MOTION_DURATION_MS.slow / 1000,
} as const;

export const MOTION_EASE = {
  out: 'cubic-bezier(0.23, 1, 0.32, 1)',
  in: 'cubic-bezier(0.4, 0, 1, 1)',
  inOut: 'cubic-bezier(0.77, 0, 0.175, 1)',
  drawer: 'cubic-bezier(0.32, 0.72, 0, 1)',
  linear: 'linear',
} as const;

export const MOTION_EASE_TUPLE = {
  out: [0.23, 1, 0.32, 1],
  in: [0.4, 0, 1, 1],
  inOut: [0.77, 0, 0.175, 1],
  drawer: [0.32, 0.72, 0, 1],
} as const;

export interface SpringConfig {
  readonly type: 'spring';
  readonly stiffness: number;
  readonly damping: number;
  readonly mass: number;
}

export const MOTION_SPRING = {
  snappy: { type: 'spring', stiffness: 460, damping: 34, mass: 0.8 },
  gentle: { type: 'spring', stiffness: 320, damping: 30, mass: 1 },
  sheet: { type: 'spring', stiffness: 380, damping: 36, mass: 0.9 },
} as const satisfies Record<string, SpringConfig>;

/** Unified tooltip cadence across the app shell and shared primitives. */
export const TOOLTIP_DELAY_MS = 350;
export const TOOLTIP_SKIP_DELAY_MS = 200;

interface ViewTransitionHandle {
  finished: Promise<void>;
  ready: Promise<void>;
  updateCallbackDone: Promise<void>;
  skipTransition: () => void;
}

interface DocumentWithViewTransition extends Document {
  startViewTransition?: (updateCallback: () => void | Promise<void>) => ViewTransitionHandle;
}

/** Whether the user has requested reduced motion via OS accessibility settings. */
export function prefersReducedMotion(): boolean {
  if (typeof window === 'undefined' || typeof window.matchMedia !== 'function') {
    return false;
  }
  return window.matchMedia('(prefers-reduced-motion: reduce)').matches;
}

/**
 * Progressive `document.startViewTransition` wrapper.
 *
 * Strictly guarded by feature detection, `prefers-reduced-motion`, and document
 * visibility. When unavailable or reduced motion is enabled, runs `update()`
 * synchronously before settling the returned promise so navigation and tests
 * never incur extra delay.
 */
export function runViewTransition(update: () => void | Promise<void>): Promise<void> {
  if (
    typeof document === 'undefined' ||
    prefersReducedMotion() ||
    document.visibilityState === 'hidden'
  ) {
    return Promise.resolve(update()).then(() => undefined);
  }

  const doc = document as DocumentWithViewTransition;
  if (typeof doc.startViewTransition !== 'function') {
    return Promise.resolve(update()).then(() => undefined);
  }

  const root = document.documentElement;
  root.setAttribute('data-view-transition', '');

  let transition: ViewTransitionHandle;
  try {
    transition = doc.startViewTransition(() => update());
  } catch {
    root.removeAttribute('data-view-transition');
    return Promise.resolve(update()).then(() => undefined);
  }

  return Promise.resolve(transition.finished)
    .catch(() => {
      // Skipped or superseded transitions are expected during rapid navigation.
    })
    .finally(() => {
      root.removeAttribute('data-view-transition');
    });
}
