/**
 * The study session's order and bookkeeping, kept free of React so it can be
 * tested. Each choice follows the learning research the session is built on:
 *
 * - Retrieval first, then feedback: an attempt from memory before the answer is
 *   shown is what makes a card stick (Roediger & Karpicke 2006), and feedback
 *   after it roughly doubles the gain (Rowland 2014).
 * - Successive relearning: a missed card comes back later in the same session
 *   until it is recalled once, then again in later sessions (Rawson &
 *   Dunlosky 2011; one correct recall in each of three spaced sessions kept
 *   68% after a week against 26% for three in one session, Rawson et al. 2018).
 * - Interleaving: topics are mixed rather than blocked, so each card also
 *   asks which kind of question it is (Brunmair & Richter 2019, g = 0.42).
 * - Confidence before the answer: an error made with confidence is the one
 *   most often fixed once corrected (the hypercorrection effect, Butterfield &
 *   Metcalfe 2001), so those are named, and comparing confidence with results
 *   shows where the learner over- or under-trusts their memory.
 */
import type { StudyCardDto, StudyRating } from '@/lib/bindings';

export type Confidence = 'guess' | 'unsure' | 'sure';

export const CONFIDENCE_LABEL: Record<Confidence, string> = {
  guess: 'Guessing',
  unsure: 'Not sure',
  sure: 'I know this',
};

/** A missed card comes back after this many other cards, so the recall is not just short-term echo. */
export const RELEARN_GAP = 3;
/** Attempts per card per session before it is left for the next session. */
export const MAX_ATTEMPTS = 4;

export interface Attempt {
  cardId: string;
  topic: string;
  question: string;
  rating: StudyRating;
  confidence: Confidence | null;
  /** The card's first attempt in this session. */
  firstTry: boolean;
}

export interface SessionQueue {
  /** Cards still to answer, next first. */
  pending: StudyCardDto[];
  attempts: Attempt[];
}

/** Topics in turn, each topic's cards in their given order. */
export function interleaveByTopic(cards: StudyCardDto[]): StudyCardDto[] {
  const groups = new Map<string, StudyCardDto[]>();
  for (const card of cards) {
    const key = card.topic.trim() || card.deckId;
    const group = groups.get(key) ?? [];
    group.push(card);
    groups.set(key, group);
  }
  const lists = [...groups.values()];
  const result: StudyCardDto[] = [];
  for (let round = 0; result.length < cards.length; round++) {
    for (const list of lists) if (round < list.length) result.push(list[round]);
  }
  return result;
}

export function startQueue(cards: StudyCardDto[]): SessionQueue {
  const seen = new Set<string>();
  return { pending: cards.filter(card => !seen.has(card.id) && seen.add(card.id)), attempts: [] };
}

export function attemptsFor(queue: SessionQueue, cardId: string): number {
  return queue.attempts.filter(attempt => attempt.cardId === cardId).length;
}

/** A recall that failed: Again on a flashcard, or a wrong quiz choice. */
export function isMiss(rating: StudyRating): boolean {
  return rating === 'again';
}

/**
 * The queue after the current card was answered. `saved` is the card as the
 * backend returned it, so a relearning attempt sends its new review count.
 */
export function answer(queue: SessionQueue, saved: StudyCardDto, rating: StudyRating, confidence: Confidence | null): SessionQueue {
  const [current, ...rest] = queue.pending;
  if (!current) return queue;
  const tries = attemptsFor(queue, current.id);
  const attempts = [...queue.attempts, { cardId: current.id, topic: current.topic, question: current.question, rating, confidence, firstTry: tries === 0 }];
  if (!isMiss(rating) || tries + 1 >= MAX_ATTEMPTS) return { pending: rest, attempts };
  const at = Math.min(RELEARN_GAP, rest.length);
  return { pending: [...rest.slice(0, at), saved, ...rest.slice(at)], attempts };
}

export interface SessionSummary {
  cards: number;
  recalledFirstTry: number;
  /** Missed at first, then recalled later in the session. */
  relearned: number;
  /** Still missed after every attempt this session. */
  stillMissed: string[];
  /** Questions answered wrongly with confidence: the best ones to study now. */
  confidentErrors: string[];
  /** How often each confidence level was right on a first try. */
  calibration: { confidence: Confidence; right: number; total: number }[];
}

export function summarize(attempts: Attempt[]): SessionSummary {
  const byCard = new Map<string, Attempt[]>();
  for (const attempt of attempts) byCard.set(attempt.cardId, [...(byCard.get(attempt.cardId) ?? []), attempt]);
  let recalledFirstTry = 0;
  let relearned = 0;
  const stillMissed: string[] = [];
  const confidentErrors: string[] = [];
  for (const cardAttempts of byCard.values()) {
    const first = cardAttempts[0];
    const last = cardAttempts[cardAttempts.length - 1];
    if (!isMiss(first.rating)) recalledFirstTry++;
    else if (!isMiss(last.rating)) relearned++;
    else stillMissed.push(first.question);
    if (cardAttempts.some(attempt => attempt.confidence === 'sure' && isMiss(attempt.rating))) confidentErrors.push(first.question);
  }
  const firsts = attempts.filter(attempt => attempt.firstTry && attempt.confidence);
  const calibration = (['sure', 'unsure', 'guess'] as const)
    .map(confidence => {
      const rated = firsts.filter(attempt => attempt.confidence === confidence);
      return { confidence, right: rated.filter(attempt => !isMiss(attempt.rating)).length, total: rated.length };
    })
    .filter(row => row.total > 0);
  return { cards: byCard.size, recalledFirstTry, relearned, stillMissed, confidentErrors, calibration };
}

/**
 * Key points of an answer written as a Markdown list, one per item, so an
 * attempt can be checked point by point. Empty when the answer is prose.
 */
export function keyPoints(answer: string): string[] {
  const items = answer.split('\n').map(line => /^\s*(?:[-*+•]|\d+[.)])\s+(.+)$/.exec(line)?.[1]?.trim()).filter((item): item is string => Boolean(item));
  return items.length >= 2 ? items : [];
}

/** The rating the ticked key points suggest: most covered is a recall, few is a miss. */
export function suggestedRating(covered: number, total: number): StudyRating | null {
  if (total === 0) return null;
  const share = covered / total;
  if (share >= 0.85) return 'good';
  if (share >= 0.5) return 'hard';
  return 'again';
}

/** Seconds a learner should aim to answer in aloud: short for facts, longer for interview answers. */
export function answerSeconds(card: StudyCardDto): number {
  const points = keyPoints(card.answer).length;
  if (points === 0 && card.answer.length < 160) return 0;
  return /design or plan|system design/i.test(card.topic) ? 300 : 120;
}

/** "in 3 h", "in 25 min", "now": when a time is from `now`, for a next-session hint. */
export function fromNow(at: number, now: number): string {
  const minutes = Math.round((at - now) / 60_000);
  if (minutes <= 1) return 'now';
  if (minutes < 90) return `in ${minutes} min`;
  const hours = Math.round(minutes / 60);
  if (hours < 36) return `in ${hours} h`;
  return `in ${Math.round(hours / 24)} days`;
}

const DAY_MS = 86_400_000;
const MINUTE_MS = 60_000;
const FSRS_FACTOR = 19 / 81;
const FSRS_DECAY = -0.5;
const FSRS_INITIAL_STABILITY: Record<StudyRating, number> = {
  again: 0.40255,
  hard: 1.18385,
  good: 3.173,
  easy: 11.4,
};
// Standard FSRS stability growth constants (w8, w9, w10, w15 hard penalty, w16 easy bonus).
const FSRS_W8 = 1.54575;
const FSRS_W9 = 0.1192;
const FSRS_W10 = 1.01925;
const FSRS_W15 = 0.29;
const FSRS_W16 = 2.61;

/**
 * FSRS retrievability decay: R(t, S) = (1 + (19/81) * t / S)^-0.5.
 * Returns a fraction in (0, 1].
 */
export function fsrsRetrievability(elapsedDays: number, stabilityDays: number): number {
  if (!Number.isFinite(stabilityDays) || stabilityDays <= 0) return 0;
  const t = Math.max(0, elapsedDays);
  return Math.pow(1 + (FSRS_FACTOR * t) / stabilityDays, FSRS_DECAY);
}

/** Compact interval label for rating previews (e.g. `<1m`, `10m`, `4d`, `11d`, `2mo`). */
export function formatIntervalLabel(days: number): string {
  if (!Number.isFinite(days) || days <= 1 / 1440) return '<1m';
  const minutes = Math.round(days * 1440);
  if (minutes < 60) return `${Math.max(1, minutes)}m`;
  const hours = Math.round(days * 24);
  if (hours < 24) return `${hours}h`;
  const roundedDays = Math.max(1, Math.round(days));
  if (roundedDays < 30) return `${roundedDays}d`;
  if (roundedDays < 365) return `${Math.max(1, Math.round(roundedDays / 30))}mo`;
  const years = roundedDays / 365;
  return years >= 10 ? `${Math.round(years)}y` : `${years.toFixed(1).replace(/\.0$/, '')}y`;
}

export interface FsrsPreviewCard {
  intervalDays: number;
  reviewCount: number;
  lapses: number;
  dueAt: number;
  stability?: number | null;
}

/**
 * Computes live FSRS next-interval previews for each rating (`again`, `hard`,
 * `good`, `easy`) from the card's current state, pulling intervals in when a
 * deck target date is active (mirroring the Rust FSRS-6 scheduler).
 */
export function previewFsrsIntervals(
  card: FsrsPreviewCard,
  options?: { now?: number; targetAt?: number | null; inSessionRelearn?: boolean },
): Record<StudyRating, { days: number; label: string }> {
  const now = options?.now ?? Date.now();
  const targetAt = options?.targetAt ?? null;
  const inSessionRelearn = options?.inSessionRelearn ?? true;
  const isNew = card.reviewCount === 0 && (card.stability == null || card.stability <= 0);

  let rawDays: Record<StudyRating, number>;
  if (isNew) {
    rawDays = {
      again: inSessionRelearn ? 0.0005 : 10 / 1440,
      hard: 10 / 1440,
      good: Math.round(FSRS_INITIAL_STABILITY.good + 0.5),
      easy: Math.round(FSRS_INITIAL_STABILITY.easy),
    };
  } else {
    const s = Math.max(0.5, card.stability ?? Math.max(1, card.intervalDays));
    const approxLastReview = card.dueAt > 0 ? card.dueAt - Math.max(1, card.intervalDays) * DAY_MS : now - s * DAY_MS;
    const elapsedDays = Math.max(0.25, (now - approxLastReview) / DAY_MS);
    const r = fsrsRetrievability(elapsedDays, s);
    const lapseRatio = card.lapses / Math.max(1, card.reviewCount);
    const difficulty = Math.min(9.5, Math.max(2.5, 5 + lapseRatio * 4));
    const growth = Math.exp(FSRS_W8) * (11 - difficulty) * Math.pow(s, -FSRS_W9) * (Math.exp(FSRS_W10 * (1 - r)) - 1);
    const goodDays = Math.max(Math.round(s) + 1, Math.round(s * (1 + growth)));
    const hardDays = Math.max(1, Math.min(goodDays - 1, Math.round(s * (1 + growth * FSRS_W15))));
    const easyDays = Math.max(goodDays + 1, Math.round(s * (1 + growth * FSRS_W16)));
    rawDays = {
      again: inSessionRelearn ? 0.0005 : 10 / 1440,
      hard: hardDays,
      good: goodDays,
      easy: easyDays,
    };
  }

  // Mirror schedule.rs target-date compression when a target is ahead.
  if (targetAt && targetAt > now) {
    const leftMs = targetAt - now;
    const finalWindowMs = 90 * MINUTE_MS;
    if (leftMs > finalWindowMs) {
      const capDays: Record<StudyRating, number> = {
        again: inSessionRelearn ? 0.0005 : 10 / 1440,
        hard: Math.max(30 * MINUTE_MS, leftMs / 4) / DAY_MS,
        good: Math.max(60 * MINUTE_MS, leftMs / 2) / DAY_MS,
        easy: Math.max(90 * MINUTE_MS, (leftMs * 3) / 4) / DAY_MS,
      };
      for (const rating of ['again', 'hard', 'good', 'easy'] as const) {
        rawDays[rating] = Math.min(rawDays[rating], capDays[rating]);
      }
    }
  }

  return {
    again: { days: rawDays.again, label: formatIntervalLabel(rawDays.again) },
    hard: { days: rawDays.hard, label: formatIntervalLabel(rawDays.hard) },
    good: { days: rawDays.good, label: formatIntervalLabel(rawDays.good) },
    easy: { days: rawDays.easy, label: formatIntervalLabel(rawDays.easy) },
  };
}

/** Human-readable elapsed session duration (e.g. `42s`, `3m 12s`, `1h 5m`). */
export function formatSessionDuration(ms: number): string {
  const totalSeconds = Math.max(1, Math.round(ms / 1000));
  if (totalSeconds < 60) return `${totalSeconds}s`;
  const minutes = Math.floor(totalSeconds / 60);
  const seconds = totalSeconds % 60;
  if (minutes < 60) return seconds > 0 ? `${minutes}m ${seconds}s` : `${minutes}m`;
  const hours = Math.floor(minutes / 60);
  const remMinutes = minutes % 60;
  return remMinutes > 0 ? `${hours}h ${remMinutes}m` : `${hours}h`;
}

export interface PlanStep {
  at: number;
  title: string;
  detail: string;
}

/**
 * The sessions to fit in before a target such as an interview: the first pass
 * now, then each time cards come due, one before sleep (sleep between sessions
 * makes relearning faster and longer lasting, Mazza et al. 2016), and a short
 * warm-up of retrieval only, with no new material, before the target.
 */
export function prepPlan(now: number, target: number, nextDue: number | null): PlanStep[] {
  const left = target - now;
  if (left <= 0) return [];
  const hour = 3_600_000;
  const steps: PlanStep[] = [{ at: now, title: 'First pass, now', detail: 'Answer every card from memory before you look. Misses come back until you recall each one once.' }];
  const evening = new Date(target);
  evening.setDate(evening.getDate() - 1);
  evening.setHours(21, 30, 0, 0);
  const sleepSession = evening.getTime() > now + hour && evening.getTime() < target - 8 * hour;
  // Cards due within two hours of the session before sleep are reviewed in it.
  if (nextDue && nextDue > now && nextDue < target - 2 * hour && !(sleepSession && Math.abs(nextDue - evening.getTime()) < 2 * hour)) {
    steps.push({ at: nextDue, title: 'Next session, when cards come due', detail: 'Only the cards that are due. Hours between sessions, not minutes, is what makes recall last.' });
  }
  if (sleepSession) {
    steps.push({ at: evening.getTime(), title: 'Before you sleep', detail: 'A short session on what is due. Sleep after it consolidates what you just recalled.' });
  }
  if (left > 3 * hour) {
    steps.push({ at: target - 2 * hour, title: 'Warm-up', detail: 'Ten minutes: say your key answers and stories out loud. Nothing new.' });
  }
  steps.push({ at: target, title: 'Target', detail: 'Stop drilling in the last hour. Rest, read your notes once, and arrive early.' });
  return steps.sort((a, b) => a.at - b.at);
}
