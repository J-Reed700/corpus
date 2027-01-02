import { useEffect, useMemo, useRef, useState } from 'react';

import { useVirtualizer } from '@tanstack/react-virtual';
import { ArrowLeft, PencilLine, Plus, Search, X } from 'lucide-react';
import { useSearchParams } from 'react-router';

import { PageHeader, SectionHeading } from '@/components/ui/layout/PageHeader';
import { Button } from '@/components/ui/primitives/button';
import { Dialog, DialogContent, DialogDescription, DialogTitle } from '@/components/ui/primitives/dialog';
import { CardAuthorDialog } from '@/features/learning/recall/flashcards/CardAuthorDialog';
import { isCardActive, isCardDue, supportsQuiz } from '@/features/learning/recall/flashcards/cardForm';
import { CardFormatDialog } from '@/features/learning/recall/flashcards/CardFormatDialog';
import { CardLifecycleDialogs, type CardTarget } from '@/features/learning/recall/flashcards/CardLifecycleDialogs';
import { DeckTarget } from '@/features/learning/recall/flashcards/DeckTarget';
import { FlashcardCardRow } from '@/features/learning/recall/flashcards/FlashcardCardRow';
import { FlashcardSession, type FlashcardMode } from '@/features/learning/recall/flashcards/FlashcardSession';
import { NewFlashcardDeck } from '@/features/learning/recall/flashcards/NewFlashcardDeck';
import { fromNow, interleaveByTopic } from '@/features/learning/recall/flashcards/retrieval';
import {
  useDeleteFlashcardDeck,
  useFlashcardDeck,
  useSetFlashcardSuspended,
} from '@/features/learning/recall/flashcards/useFlashcards';
import type { StudyCardDto } from '@/lib/bindings';
import { cn } from '@/lib/dom/utils';
import { Editable } from '@/shared/edits/Editable';
import { openEditor } from '@/shared/edits/editorStore';

interface Session { id: string; cards: StudyCardDto[]; mode: FlashcardMode }

type CardStatusFilter = 'all' | 'due' | 'weak' | 'new' | 'paused';

const DAY_MS = 86_400_000;
const VIRTUALIZE_THRESHOLD = 40;

function shuffled<T>(items: T[]): T[] {
  const result = [...items];
  for (let i = result.length - 1; i > 0; i--) {
    const j = Math.floor(Math.random() * (i + 1));
    [result[i], result[j]] = [result[j], result[i]];
  }
  return result;
}

/** Quiet 28-day monochrome study consistency & cadence strip derived from card review history. */
function StudyConsistencyStrip({ cards, now }: { cards: StudyCardDto[]; now: number }) {
  const days = useMemo(() => {
    const todayStart = Math.floor(now / DAY_MS) * DAY_MS;
    const buckets = Array.from({ length: 28 }, (_, offset) => {
      const dayStart = todayStart - (27 - offset) * DAY_MS;
      return { dayStart, count: 0 };
    });
    for (const card of cards) {
      if (card.reviewCount <= 0) continue;
      // Approximate last review timestamp from dueAt - intervalDays.
      const lastReviewedAt = card.dueAt > 0
        ? card.dueAt - Math.max(0, card.intervalDays) * DAY_MS
        : now;
      const diffDays = Math.floor((todayStart - Math.floor(lastReviewedAt / DAY_MS) * DAY_MS) / DAY_MS);
      const bucketIndex = 27 - diffDays;
      if (bucketIndex >= 0 && bucketIndex < 28) {
        buckets[bucketIndex].count += 1;
      }
    }
    const maxCount = Math.max(1, ...buckets.map((b) => b.count));
    const activeDays = buckets.filter((b) => b.count > 0).length;
    return { buckets, maxCount, activeDays };
  }, [cards, now]);

  const reviewedTotal = useMemo(
    () => cards.reduce((sum, card) => sum + (card.reviewCount > 0 ? 1 : 0), 0),
    [cards],
  );

  return (
    <section aria-label="Study consistency" className="mb-8 rounded-xl border border-border-subtle bg-surface px-4 py-3">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <span className="text-xxs font-semibold uppercase tracking-[.14em] text-text-muted">
          28-day cadence
        </span>
        <span className="text-xxs tabular-nums text-text-muted">
          {days.activeDays > 0
            ? `${days.activeDays} active ${days.activeDays === 1 ? 'day' : 'days'} · ${reviewedTotal} of ${cards.length} reviewed`
            : `${reviewedTotal} of ${cards.length} cards reviewed`}
        </span>
      </div>
      <div className="mt-2.5 grid grid-cols-14 gap-1 sm:grid-cols-28" role="list" aria-label="Daily review cadence">
        {days.buckets.map((bucket) => {
          const ratio = bucket.count / days.maxCount;
          const levelClass = bucket.count === 0
            ? 'bg-text-primary/[0.06]'
            : ratio >= 0.75
              ? 'bg-text-primary/70'
              : ratio >= 0.4
                ? 'bg-text-primary/40'
                : 'bg-text-primary/20';
          const dateLabel = new Date(bucket.dayStart).toLocaleDateString(undefined, { month: 'short', day: 'numeric' });
          return (
            <span
              key={bucket.dayStart}
              role="listitem"
              title={`${dateLabel}: ${bucket.count} ${bucket.count === 1 ? 'card' : 'cards'} reviewed`}
              className={cn('block h-3 rounded-[3px]', levelClass)}
            />
          );
        })}
      </div>
    </section>
  );
}

/** Virtualized wrapper used when a deck has many cards so scroll stays 60fps+. */
function VirtualizedDeckCards({
  cards,
  busy,
  onSwitchFormat,
  onToggleSuspended,
  onRequestReset,
  onRequestDelete,
}: {
  cards: StudyCardDto[];
  busy: boolean;
  onSwitchFormat: (card: StudyCardDto) => void;
  onToggleSuspended: (card: StudyCardDto) => void;
  onRequestReset: (card: StudyCardDto) => void;
  onRequestDelete: (card: StudyCardDto) => void;
}) {
  const scrollRef = useRef<HTMLDivElement>(null);
  const virtualizer = useVirtualizer({
    count: cards.length,
    getScrollElement: () => scrollRef.current,
    estimateSize: () => 56,
    getItemKey: (index) => cards[index]?.id ?? index,
    initialRect: { width: 760, height: 600 },
    useAnimationFrameWithResizeObserver: true,
    overscan: 8,
  });

  if (cards.length < VIRTUALIZE_THRESHOLD) {
    return (
      <div className="border-t border-border-subtle">
        {cards.map((card, index) => (
          <FlashcardCardRow
            key={card.id}
            card={card}
            index={index}
            busy={busy}
            onSwitchFormat={onSwitchFormat}
            onToggleSuspended={onToggleSuspended}
            onRequestReset={onRequestReset}
            onRequestDelete={onRequestDelete}
          />
        ))}
      </div>
    );
  }

  return (
    <div ref={scrollRef} className="max-h-[65vh] overflow-y-auto border-t border-border-subtle">
      <div style={{ height: `${virtualizer.getTotalSize()}px`, position: 'relative', width: '100%' }}>
        {virtualizer.getVirtualItems().map((virtualRow) => {
          const card = cards[virtualRow.index];
          if (!card) return null;
          return (
            <div
              key={virtualRow.key}
              data-index={virtualRow.index}
              ref={virtualizer.measureElement}
              style={{
                position: 'absolute',
                top: 0,
                left: 0,
                width: '100%',
                transform: `translateY(${virtualRow.start}px)`,
              }}
            >
              <FlashcardCardRow
                card={card}
                index={virtualRow.index}
                busy={busy}
                onSwitchFormat={onSwitchFormat}
                onToggleSuspended={onToggleSuspended}
                onRequestReset={onRequestReset}
                onRequestDelete={onRequestDelete}
              />
            </div>
          );
        })}
      </div>
    </div>
  );
}

/**
 * One flashcard deck inside Studio, addressed by `/studio?deck=<id>` so a
 * link from a conversation opens it directly. `?newDeck=1` shows the form
 * that generates one from library documents or starts a blank deck.
 */
export function FlashcardDeckView() {
  const [params, setParams] = useSearchParams();
  const id = params.get('deck');
  const creating = params.get('newDeck') === '1';
  const deck = useFlashcardDeck(id);
  const removeDeck = useDeleteFlashcardDeck();
  const toggleSuspended = useSetFlashcardSuspended();
  const [session, setSession] = useState<Session | null>(null);
  const [confirmDeleteDeck, setConfirmDeleteDeck] = useState(false);
  const [addingCard, setAddingCard] = useState(false);
  const [formatCard, setFormatCard] = useState<StudyCardDto | null>(null);
  const [resetCard, setResetCard] = useState<CardTarget | null>(null);
  const [deleteCard, setDeleteCard] = useState<CardTarget | null>(null);
  const [searchQuery, setSearchQuery] = useState('');
  const [statusFilter, setStatusFilter] = useState<CardStatusFilter>('all');
  const [now, setNow] = useState(Date.now);

  useEffect(() => {
    const timer = window.setInterval(() => setNow(Date.now()), 30_000);
    return () => window.clearInterval(timer);
  }, []);

  const current = deck.data;
  const allCards = useMemo(() => current?.cards ?? [], [current?.cards]);
  const activeCards = useMemo(() => allCards.filter(isCardActive), [allCards]);
  const pausedCount = allCards.length - activeCards.length;
  const due = useMemo(() => activeCards.filter((card) => isCardDue(card, now)).sort((a, b) => a.dueAt - b.dueAt), [activeCards, now]);
  const quizCards = useMemo(() => activeCards.filter(supportsQuiz), [activeCards]);
  const weakCards = useMemo(() => activeCards.filter((card) => card.lapses > 0).sort((a, b) => b.lapses - a.lapses), [activeCards]);
  const newCardsCount = useMemo(() => activeCards.filter((card) => card.reviewCount === 0).length, [activeCards]);
  const weakQuizCards = useMemo(() => weakCards.filter(supportsQuiz), [weakCards]);
  const weakTopics = useMemo(() => [...new Set(weakCards.map((card) => card.topic).filter(Boolean))].slice(0, 5), [weakCards]);

  const filteredCards = useMemo(() => {
    const query = searchQuery.trim().toLocaleLowerCase();
    return allCards.filter((card) => {
      if (statusFilter === 'due' && (!isCardActive(card) || !isCardDue(card, now))) return false;
      if (statusFilter === 'weak' && (!isCardActive(card) || card.lapses === 0)) return false;
      if (statusFilter === 'new' && (!isCardActive(card) || card.reviewCount > 0)) return false;
      if (statusFilter === 'paused' && !card.suspended) return false;
      if (!query) return true;
      return (
        card.question.toLocaleLowerCase().includes(query)
        || card.answer.toLocaleLowerCase().includes(query)
        || card.topic.toLocaleLowerCase().includes(query)
      );
    });
  }, [allCards, now, searchQuery, statusFilter]);

  const filterChips: Array<{ id: CardStatusFilter; label: string; count: number }> = [
    { id: 'all', label: 'All', count: allCards.length },
    { id: 'due', label: 'Due', count: due.length },
    { id: 'weak', label: 'Weak', count: weakCards.length },
    { id: 'new', label: 'New', count: newCardsCount },
    { id: 'paused', label: 'Paused', count: pausedCount },
  ];

  const start = (cards: StudyCardDto[], mode: FlashcardMode) => setSession({ id: crypto.randomUUID(), cards, mode });
  const back = () => { setSession(null); setParams({}); };
  const backButton = <Button variant="ghost" className="mb-5 -ml-3 gap-2" onClick={back}><ArrowLeft className="h-4 w-4" />Studio</Button>;
  const cardMutationError = toggleSuspended.error?.message;
  const cardActionBusy = toggleSuspended.isPending;

  let content;
  if (creating) {
    content = <NewFlashcardDeck onCreated={(deckId) => setParams({ deck: deckId })} onCancel={back} />;
  } else if (session && current) {
    content = <FlashcardSession key={session.id} title={current.title} cards={session.cards} mode={session.mode} targetAt={current.targetAt} onClose={() => setSession(null)} />;
  } else {
    content = <>
      {backButton}
      {deck.isPending && <p role="status" className="text-sm text-text-muted">Loading deck…</p>}
      {deck.isError && <div role="alert"><p className="text-sm text-danger-fg">{deck.error.message}</p><Button variant="secondary" className="mt-4" onClick={() => void deck.refetch()}>Retry</Button></div>}
      {current && <>
        <Editable content={{ kind: 'study.deck', key: current.id }} label={`deck: ${current.title}`}>
          <PageHeader
            title={current.title}
            meta={`${current.cards.length} ${current.cards.length === 1 ? 'card' : 'cards'} · ${due.length} due${pausedCount > 0 ? ` · ${pausedCount} paused` : ''}${current.focus ? ` · ${current.focus}` : ''}${current.targetAt && current.targetAt > now ? ` · target ${fromNow(current.targetAt, now)}` : ''}`}
            actions={
              <Button
                variant="ghost"
                size="sm"
                className="gap-1.5"
                onClick={(event) =>
                  openEditor(
                    { content: { kind: 'study.deck', key: current.id }, path: null, fragment: null },
                    { returnFocusTo: event.currentTarget },
                  )
                }
              >
                <PencilLine className="h-3.5 w-3.5" />
                Edit deck
              </Button>
            }
          />
          {current.studyGoal && <p className="mb-6 text-sm text-text-secondary">Learning goal · {current.studyGoal}</p>}
        </Editable>
        <div className="mb-8 flex flex-wrap gap-2">
          <Button disabled={due.length === 0} onClick={() => start(interleaveByTopic(due), 'flashcard')}>Review due{due.length > 0 ? ` (${due.length})` : ''}</Button>
          <Button variant="secondary" disabled={!quizCards.length} title={quizCards.length ? undefined : 'This deck has no active multiple-choice cards'} onClick={() => start(shuffled(quizCards), 'quiz')}>Practice quiz</Button>
          <Button variant="ghost" disabled={!activeCards.length} onClick={() => start(interleaveByTopic(activeCards), 'flashcard')}>Study all</Button>
        </div>
        <DeckTarget deck={current} now={now} />
        {allCards.length > 0 && <StudyConsistencyStrip cards={allCards} now={now} />}
        {due.length === 0 && activeCards.length > 0 && (
          <p className="mb-8 text-sm text-text-muted">
            Next review {new Date(Math.min(...activeCards.map((card) => card.dueAt))).toLocaleString(undefined, { dateStyle: 'medium', timeStyle: 'short' })}.
          </p>
        )}
        {weakTopics.length > 0 && (
          <section className="mb-8">
            <SectionHeading>Topics to revisit</SectionHeading>
            <p className="text-sm leading-relaxed text-text-secondary">{weakTopics.join(' · ')}</p>
            <div className="mt-3 flex flex-wrap gap-2">
              <Button variant="ghost" size="sm" className="-ml-3" onClick={() => start(shuffled(weakCards), 'flashcard')}>Review missed cards</Button>
              {weakQuizCards.length > 0 && <Button variant="ghost" size="sm" onClick={() => start(shuffled(weakQuizCards), 'quiz')}>Practice missed quiz cards</Button>}
            </div>
          </section>
        )}
        <div className="mb-3 flex items-center justify-between gap-3">
          <SectionHeading className="mb-0">Cards</SectionHeading>
          <Button variant="secondary" size="sm" className="gap-1.5" onClick={() => setAddingCard(true)}>
            <Plus className="h-3.5 w-3.5" />
            Add card
          </Button>
        </div>
        {allCards.length > 0 && (
          <div className="mb-3 flex flex-wrap items-center justify-between gap-2">
            <div className="relative min-w-[12rem] flex-1 sm:max-w-xs">
              <Search className="pointer-events-none absolute left-2.5 top-1/2 h-3.5 w-3.5 -translate-y-1/2 text-text-muted" aria-hidden="true" />
              <input
                type="search"
                aria-label="Search cards"
                value={searchQuery}
                onChange={(event) => setSearchQuery(event.target.value)}
                placeholder="Search question, answer, or topic…"
                className="h-8 w-full rounded-lg border border-border-default bg-surface pl-8 pr-7 text-xs text-text-primary outline-hidden placeholder:text-text-muted focus:border-accent"
              />
              {searchQuery && (
                <button
                  type="button"
                  aria-label="Clear search"
                  onClick={() => setSearchQuery('')}
                  className="absolute right-2 top-1/2 -translate-y-1/2 text-text-muted hover:text-text-primary"
                >
                  <X className="h-3.5 w-3.5" aria-hidden="true" />
                </button>
              )}
            </div>
            <div role="group" aria-label="Filter cards by status" className="flex flex-wrap items-center gap-1">
              {filterChips.map((chip) => (
                <button
                  key={chip.id}
                  type="button"
                  aria-pressed={statusFilter === chip.id}
                  onClick={() => setStatusFilter(chip.id)}
                  className={cn(
                    'inline-flex h-7 items-center gap-1 rounded-lg border px-2.5 text-xs font-medium transition-colors',
                    statusFilter === chip.id
                      ? 'border-accent/50 bg-accent-muted/45 text-accent'
                      : 'border-border-subtle bg-surface text-text-secondary hover:border-border-default hover:text-text-primary',
                  )}
                >
                  <span>{chip.label}</span>
                  <span className="font-mono text-xxs opacity-75 tabular-nums">{chip.count}</span>
                </button>
              ))}
            </div>
          </div>
        )}
        {cardMutationError && <p role="alert" className="mb-3 text-sm text-danger-fg">{cardMutationError}</p>}
        {allCards.length > 0 ? (
          filteredCards.length > 0 ? (
            <VirtualizedDeckCards
              cards={filteredCards}
              busy={cardActionBusy}
              onSwitchFormat={setFormatCard}
              onToggleSuspended={(target) =>
                toggleSuspended.mutate({ cardId: target.id, suspended: !target.suspended })
              }
              onRequestReset={(target) => setResetCard({ id: target.id, prompt: target.question })}
              onRequestDelete={(target) => setDeleteCard({ id: target.id, prompt: target.question })}
            />
          ) : (
            <div className="rounded-xl border border-dashed border-border-default p-6 text-center">
              <p className="text-sm text-text-secondary">No cards match your filter.</p>
              <Button variant="ghost" size="sm" className="mt-2" onClick={() => { setSearchQuery(''); setStatusFilter('all'); }}>
                Clear filters
              </Button>
            </div>
          )
        ) : (
          <div className="rounded-xl border border-dashed border-border-default p-6 text-center">
            <p className="text-sm text-text-secondary">No cards in this deck yet.</p>
            <Button variant="secondary" size="sm" className="mt-3 gap-1.5" onClick={() => setAddingCard(true)}>
              <Plus className="h-3.5 w-3.5" />
              Add your first card
            </Button>
          </div>
        )}
        <div className="mt-8 flex items-center justify-between gap-4">
          <p className="text-xs text-text-muted">
            {current.modelName === 'manual' ? 'Manually created' : `Generated with ${current.modelName}`}
          </p>
          <Button variant="ghost" size="sm" onClick={() => setConfirmDeleteDeck(true)}>Delete deck</Button>
        </div>
      </>}
    </>;
  }

  return <main className="h-full overflow-y-auto bg-bg"><div className="mx-auto w-full max-w-[800px] px-6 pb-16 pt-10">
    {content}

    {current && (
      <CardAuthorDialog
        deckId={current.id}
        defaultTopic={current.focus}
        open={addingCard}
        onOpenChange={setAddingCard}
      />
    )}

    <CardFormatDialog card={formatCard} onClose={() => setFormatCard(null)} />

    <CardLifecycleDialogs
      resetTarget={resetCard}
      deleteTarget={deleteCard}
      onCloseReset={() => setResetCard(null)}
      onCloseDelete={() => setDeleteCard(null)}
    />

    <Dialog open={confirmDeleteDeck} onOpenChange={(open) => { if (!removeDeck.isPending) setConfirmDeleteDeck(open); }}>
      <DialogContent>
        <DialogTitle>Delete {current?.title}?</DialogTitle>
        <DialogDescription>This removes the deck, its cards, and its review history. Your source documents stay in the library.</DialogDescription>
        {removeDeck.isError && <p role="alert" className="text-sm text-danger-fg">{removeDeck.error.message}</p>}
        <div className="flex justify-end gap-2">
          <Button variant="ghost" disabled={removeDeck.isPending} onClick={() => setConfirmDeleteDeck(false)}>Cancel</Button>
          <Button variant="destructive" disabled={removeDeck.isPending} onClick={() => { if (id) removeDeck.mutate(id, { onSuccess: () => { setConfirmDeleteDeck(false); back(); } }); }}>
            {removeDeck.isPending ? 'Deleting…' : 'Delete deck'}
          </Button>
        </div>
      </DialogContent>
    </Dialog>
  </div></main>;
}
