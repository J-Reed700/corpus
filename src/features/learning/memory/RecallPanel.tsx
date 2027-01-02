import { useEffect, useMemo, useRef, useState, type FormEvent } from 'react';

import { useVirtualizer } from '@tanstack/react-virtual';
import { Check, Layers, LoaderCircle, Pause, PencilLine, Play, RotateCcw, Save, Shuffle, Trash2 } from 'lucide-react';
import { useInRouterContext } from 'react-router';

import { Checkbox } from '@/components/ui/Checkbox';
import { Button } from '@/components/ui/primitives/button';
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from '@/components/ui/primitives/select';
import { Textarea } from '@/components/ui/textarea';
import {
  useAcceptLearningCardDraft,
  useDiscardLearningCardDraft,
  useGenerateLearningCardDrafts,
  useReviewLearningStudyCard,
  useSaveLearningCardDraft,
} from '@/features/learning/memory/useLearningMemory';
import { CardText, cardPreview } from '@/features/learning/recall/CardText';
import { CardLifecycleDialogs, type CardTarget } from '@/features/learning/recall/flashcards/CardLifecycleDialogs';
import { fromNow, MAX_ATTEMPTS, RELEARN_GAP } from '@/features/learning/recall/flashcards/retrieval';
import { useSetFlashcardSuspended } from '@/features/learning/recall/flashcards/useFlashcards';
import { SourceLine } from '@/features/learning/sources/SourceLine';
import { useAppNavigate } from '@/hooks/app/useAppNavigate';
import type { LearningCardDraftDto, LearningCardOriginDto, LearningMemoryDto, LearningProgramDto, StudyCardDto } from '@/lib/bindings';
import { Editable } from '@/shared/edits/Editable';
import { openEditor } from '@/shared/edits/editorStore';

function CardSources({ sourceIds, program }: { sourceIds: string[]; program: LearningProgramDto }) {
  if (!sourceIds.length) return <p className="mt-3 text-xs text-text-muted">No external source attached</p>;
  const hasMatch = sourceIds.some((id) => program.sources.some((source) => source.id === id));
  if (!hasMatch) return <p className="mt-3 text-xs text-text-muted">The source snapshot for this draft is not available.</p>;
  return <SourceLine ids={sourceIds} sources={program.sources} />;
}

function DraftEditor({ draftId, lessonId, program, initial, origin = 'manual', pending, error, onSave, onCancel }: {
  draftId: string | null; lessonId: string; program: LearningProgramDto; initial?: Pick<LearningCardDraftDto, 'question' | 'answer' | 'explanation' | 'sourceIds'>;
  origin?: 'generated' | 'manual';
  pending: boolean; error?: string; onSave: (value: Omit<NonNullable<typeof initial>, 'id'>) => void; onCancel?: () => void;
}) {
  const lesson = program.modules.flatMap((module) => module.lessons).find((item) => item.id === lessonId);
  const requiresSource = origin === 'generated' && Boolean(lesson?.blocks.some((block) => block.sourceIds.length > 0));
  const eligibleSources = origin === 'generated'
    ? program.sources.filter((source) => lesson?.blocks.some((block) => block.sourceIds.includes(source.id)))
    : program.sources;
  const eligibleSourceIds = new Set(eligibleSources.map((source) => source.id));
  const [question, setQuestion] = useState(initial?.question ?? '');
  const [answer, setAnswer] = useState(initial?.answer ?? '');
  const [explanation, setExplanation] = useState(initial?.explanation ?? '');
  const [sourceIds, setSourceIds] = useState<string[]>(initial?.sourceIds.filter((id) => eligibleSourceIds.has(id)) ?? []);
  const submit = (event: FormEvent) => { event.preventDefault(); onSave({ question: question.trim(), answer: answer.trim(), explanation: explanation.trim(), sourceIds }); };
  return <form onSubmit={submit} className="space-y-4 rounded-xl border border-border-subtle bg-bg p-4 sm:p-5">
    <Textarea id={`draft-question-${draftId ?? 'manual'}-${lessonId}`} label="Question" required value={question} onChange={(e) => setQuestion(e.target.value)} rows={2} className="min-h-16" />
    <Textarea id={`draft-answer-${draftId ?? 'manual'}-${lessonId}`} label="Answer" required value={answer} onChange={(e) => setAnswer(e.target.value)} rows={2} className="min-h-16" />
    <Textarea id={`draft-explanation-${draftId ?? 'manual'}-${lessonId}`} label="Why this answer works" required value={explanation} onChange={(e) => setExplanation(e.target.value)} rows={3} className="min-h-20" />
    <fieldset><legend className="text-xs font-semibold text-text-primary">Source provenance</legend><p className="mt-1 text-xs text-text-muted">{origin === 'generated' ? (requiresSource ? 'Generated cards must keep at least one source referenced in this lesson.' : 'This card is based on the prepared lesson. No external source is required.') : 'Select excerpts that support this card, or leave it as a personal mnemonic.'}</p><div className="mt-2.5 flex flex-wrap gap-2">{eligibleSources.map((source) => <div key={source.id} className="rounded-lg border border-border-subtle bg-surface px-2.5 py-1.5"><Checkbox checked={sourceIds.includes(source.id)} onCheckedChange={(checked) => setSourceIds((current) => checked ? [...current, source.id] : current.filter((id) => id !== source.id))} label={source.title} /></div>)}{eligibleSources.length === 0 && <span className="text-xs text-text-muted">{origin === 'generated' ? 'No source is attached to this prepared lesson.' : 'No program sources'}</span>}</div>{requiresSource && !sourceIds.length && <p className="mt-2 text-xs text-warning-fg">Choose at least one lesson source to save this generated draft.</p>}</fieldset>
    {error && <p role="alert" className="text-xs text-danger-fg">{error}</p>}
    <CardSources sourceIds={sourceIds} program={program} />
    <div className="flex justify-end gap-2">{onCancel && <Button type="button" variant="ghost" disabled={pending} onClick={onCancel}>Cancel</Button>}<Button type="submit" disabled={pending || !question.trim() || !answer.trim() || !explanation.trim() || (requiresSource && !sourceIds.length)}><Save size={13} />{pending ? 'Saving…' : draftId ? 'Save draft edits' : 'Save card draft'}</Button></div>
  </form>;
}

function AcceptedCardEditor({
  card,
  origin,
  busy,
  onToggleSuspended,
  onRequestReset,
  onRequestDelete,
}: {
  card: StudyCardDto;
  origin: LearningCardOriginDto;
  busy: boolean;
  onToggleSuspended: (card: StudyCardDto) => void;
  onRequestReset: (card: StudyCardDto) => void;
  onRequestDelete: (card: StudyCardDto) => void;
}) {
  const isPaused = Boolean(card.suspended);
  const hasProgress = card.reviewCount > 0 || card.lapses > 0;
  return <Editable content={{ kind: 'study.card', key: card.id }} label={`card: ${card.question.split('\n')[0]}`}>
    <article className="rounded-xl border border-border-subtle bg-surface-sunken/40 p-4">
      <div className="flex items-start justify-between gap-3">
        <div className="min-w-0 flex-1">
          <div className="flex flex-wrap items-center gap-2 text-xxs font-semibold uppercase tracking-wider text-success-fg">
            <span>Accepted · {origin.origin} source</span>
            {isPaused && <span className="rounded-full bg-warning-muted px-2 py-0.5 text-warning-fg">Paused</span>}
          </div>
          <div role="heading" aria-level={4} className={`mt-1 font-medium leading-6 ${isPaused ? 'text-text-muted line-through' : 'text-text-primary'}`}><CardText text={card.question} /></div>
          <p className="mt-2 text-xs text-text-muted">Answer and supporting excerpts are available after revealing this card during review.</p>
        </div>
        <div className="flex shrink-0 items-center gap-1">
          <Button
            type="button"
            variant="outline"
            size="icon"
            disabled={busy}
            onClick={(event) => openEditor({ content: { kind: 'study.card', key: card.id }, path: null, fragment: null }, { returnFocusTo: event.currentTarget })}
            aria-label={`Edit accepted card: ${cardPreview(card.question)}`}
          >
            <PencilLine size={14} />
          </Button>
          <Button
            type="button"
            variant="outline"
            size="icon"
            disabled={busy}
            onClick={() => onToggleSuspended(card)}
            aria-label={`${isPaused ? 'Resume' : 'Pause'} accepted card: ${cardPreview(card.question)}`}
          >
            {isPaused ? <Play size={14} /> : <Pause size={14} />}
          </Button>
          {hasProgress && (
            <Button
              type="button"
              variant="outline"
              size="icon"
              disabled={busy}
              onClick={() => onRequestReset(card)}
              aria-label={`Reset progress for accepted card: ${cardPreview(card.question)}`}
            >
              <RotateCcw size={14} />
            </Button>
          )}
          <Button
            type="button"
            variant="outline"
            size="icon"
            disabled={busy}
            onClick={() => onRequestDelete(card)}
            aria-label={`Delete accepted card: ${cardPreview(card.question)}`}
            className="text-danger-fg hover:text-danger-fg"
          >
            <Trash2 size={14} />
          </Button>
        </div>
      </div>
    </article>
  </Editable>;
}

const VIRTUALIZE_ACCEPTED_THRESHOLD = 30;

function AcceptedCardsList({
  items,
  busy,
  onToggleSuspended,
  onRequestReset,
  onRequestDelete,
}: {
  items: Array<{ card: StudyCardDto; origin: LearningCardOriginDto }>;
  busy: boolean;
  onToggleSuspended: (card: StudyCardDto) => void;
  onRequestReset: (card: StudyCardDto) => void;
  onRequestDelete: (card: StudyCardDto) => void;
}) {
  const scrollRef = useRef<HTMLDivElement>(null);
  const virtualizer = useVirtualizer({
    count: items.length,
    getScrollElement: () => scrollRef.current,
    estimateSize: () => 116,
    getItemKey: (index) => items[index]?.card.id ?? index,
    initialRect: { width: 720, height: 520 },
    useAnimationFrameWithResizeObserver: true,
    overscan: 6,
  });

  if (items.length < VIRTUALIZE_ACCEPTED_THRESHOLD) {
    return (
      <div className="mt-3 space-y-2.5">
        {items.map(({ card, origin }) => (
          <AcceptedCardEditor
            key={card.id}
            card={card}
            origin={origin}
            busy={busy}
            onToggleSuspended={onToggleSuspended}
            onRequestReset={onRequestReset}
            onRequestDelete={onRequestDelete}
          />
        ))}
      </div>
    );
  }

  return (
    <div ref={scrollRef} className="mt-3 max-h-[55vh] overflow-y-auto pr-1">
      <div style={{ height: `${virtualizer.getTotalSize()}px`, position: 'relative', width: '100%' }}>
        {virtualizer.getVirtualItems().map((virtualRow) => {
          const entry = items[virtualRow.index];
          if (!entry) return null;
          return (
            <div
              key={virtualRow.key}
              data-index={virtualRow.index}
              ref={virtualizer.measureElement}
              className="pb-2.5"
              style={{
                position: 'absolute',
                top: 0,
                left: 0,
                width: '100%',
                transform: `translateY(${virtualRow.start}px)`,
              }}
            >
              <AcceptedCardEditor
                card={entry.card}
                origin={entry.origin}
                busy={busy}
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

/** Opens the program's deck in Studio's full study session, which needs the app's router. */
function FullSessionLink({ deckId }: { deckId: string }) {
  return useInRouterContext() ? <FullSessionButton deckId={deckId} /> : null;
}

function FullSessionButton({ deckId }: { deckId: string }) {
  const navigate = useAppNavigate();
  return <button type="button" onClick={() => void navigate(`/studio?deck=${encodeURIComponent(deckId)}`)} className="mt-2 text-left text-xs font-medium text-accent underline-offset-2 hover:underline">Open the full study session: type your answer, rate your confidence, relearn misses, set a test date</button>;
}

export function RecallPanel({ program, lessonId, memory, memoryLoading, memoryError, onRetryMemory }: {
  program: LearningProgramDto; lessonId?: string; memory: LearningMemoryDto | undefined; memoryLoading: boolean; memoryError?: string; onRetryMemory: () => void;
}) {
  const generation = useGenerateLearningCardDrafts(program.summary.id, lessonId);
  const saveDraft = useSaveLearningCardDraft();
  const acceptDraft = useAcceptLearningCardDraft();
  const discardDraft = useDiscardLearningCardDraft();
  const review = useReviewLearningStudyCard();
  const toggleSuspended = useSetFlashcardSuspended();
  const [count, setCount] = useState(3);
  const [manualOpen, setManualOpen] = useState(false);
  const [resetTarget, setResetTarget] = useState<CardTarget | null>(null);
  const [deleteTarget, setDeleteTarget] = useState<CardTarget | null>(null);
  const [draftSaveTarget, setDraftSaveTarget] = useState<string | null>(null);
  const [revealed, setRevealed] = useState(false);
  const [attempt, setAttempt] = useState('');
  const [reviewedIds, setReviewedIds] = useState<string[]>([]);
  // Successive relearning: a miss comes back after a few other cards until it
  // is recalled once, as in the full study session (retrieval.ts).
  const [relearn, setRelearn] = useState<{ card: StudyCardDto; readyAfter: number; attempts: number }[]>([]);
  const [reviewsDone, setReviewsDone] = useState(0);
  const [reviewedCard, setReviewedCard] = useState<StudyCardDto | null>(null);
  const [reviewError, setReviewError] = useState('');
  const [reviewScope, setReviewScope] = useState<'interleaved' | 'lesson'>('interleaved');
  const [nowMs, setNowMs] = useState(() => Date.now());
  const reviewRequest = useRef<{ cardId: string; rating: 'again' | 'hard' | 'good' | 'easy'; id: string } | null>(null);

  useEffect(() => {
    setNowMs(Date.now());
  }, [memory?.studyDeck?.cards]);

  const allDueCards = useMemo(
    () => (memory?.studyDeck?.cards ?? [])
      .filter((card) => !card.suspended && card.dueAt <= nowMs && !reviewedIds.includes(card.id))
      .sort((a, b) => a.dueAt - b.dueAt),
    [memory?.studyDeck?.cards, nowMs, reviewedIds],
  );

  const cardLessonMap = useMemo(
    () => new Map((memory?.acceptedCards ?? []).map((origin) => [origin.cardId, origin.lessonId])),
    [memory?.acceptedCards],
  );

  const dueCards = useMemo(() => {
    if (reviewScope === 'lesson') {
      return allDueCards.filter((card) => cardLessonMap.get(card.id) === lessonId);
    }
    const lessonGroups = new Map<string, StudyCardDto[]>();
    for (const card of allDueCards) {
      const lId = cardLessonMap.get(card.id) ?? 'unassigned';
      const group = lessonGroups.get(lId) ?? [];
      group.push(card);
      lessonGroups.set(lId, group);
    }
    const groupArrays = Array.from(lessonGroups.values()).map((cards) => [...cards]);
    const result: StudyCardDto[] = [];
    let remaining = allDueCards.length;
    while (remaining > 0) {
      for (const group of groupArrays) {
        if (group.length > 0) {
          result.push(group.shift()!);
          remaining--;
        }
      }
    }
    return result;
  }, [allDueCards, cardLessonMap, lessonId, reviewScope]);

  const dueLessonsCount = useMemo(() => {
    const ids = new Set<string>();
    for (const card of allDueCards) {
      const lId = cardLessonMap.get(card.id);
      if (lId) ids.add(lId);
    }
    return ids.size;
  }, [allDueCards, cardLessonMap]);

  const cardById = useMemo(
    () => new Map((memory?.studyDeck?.cards ?? []).map((card) => [card.id, card])),
    [memory?.studyDeck?.cards],
  );
  const originByCardId = useMemo(
    () => new Map((memory?.acceptedCards ?? []).map((origin) => [origin.cardId, origin])),
    [memory?.acceptedCards],
  );
  const lessonById = useMemo(
    () => new Map(program.modules.flatMap((module) => module.lessons).map((lesson) => [lesson.id, lesson])),
    [program.modules],
  );

  const relearnItem = relearn.find((item) => item.readyAfter <= reviewsDone) ?? (dueCards.length ? undefined : relearn[0]);
  const currentCard = relearnItem?.card ?? dueCards[0];
  const currentCardOrigin = currentCard ? originByCardId.get(currentCard.id) : undefined;
  const currentCardLesson = currentCardOrigin?.lessonId ? lessonById.get(currentCardOrigin.lessonId) : undefined;
  const selectedLesson = lessonId ? lessonById.get(lessonId) : undefined;
  const acceptedLessonCards = useMemo(() => {
    const lessonOrigins = (memory?.acceptedCards ?? []).filter((origin) => origin.lessonId === lessonId);
    const resolved: Array<{ card: StudyCardDto; origin: LearningCardOriginDto }> = [];
    for (const origin of lessonOrigins) {
      const card = cardById.get(origin.cardId);
      if (card) resolved.push({ card, origin });
    }
    return resolved;
  }, [cardById, lessonId, memory?.acceptedCards]);
  const draftActionError = acceptDraft.error?.message || discardDraft.error?.message;
  const draftPending = saveDraft.isPending || acceptDraft.isPending || discardDraft.isPending;
  const generatingDrafts = generation.isPending;
  const generationError = generation.error;
  const runGeneration = () => {
    if (!lessonId || selectedLesson?.preparation !== 'ready') return;
    generation.generate(count);
  };

  const currentCardId = currentCard?.id;
  useEffect(() => {
    setRevealed(false);
    setAttempt('');
    if (!currentCardId) return;
    setReviewError('');
    reviewRequest.current = null;
  }, [currentCardId]);

  const saveDraftValue = (draftId: string | null, value: { question: string; answer: string; explanation: string; sourceIds: string[] }) => {
    if (!lessonId) return;
    setDraftSaveTarget(draftId ?? 'manual');
    saveDraft.mutate({ draftId, programId: program.summary.id, lessonId, ...value }, { onSuccess: () => { setDraftSaveTarget(null); if (draftId === null) setManualOpen(false); } });
  };
  const acceptCard = (draftId: string) => {
    discardDraft.reset();
    acceptDraft.mutate({ programId: program.summary.id, draftId });
  };
  const discardCard = (draftId: string) => {
    acceptDraft.reset();
    discardDraft.mutate({ programId: program.summary.id, draftId });
  };
  const rateCard = (rating: 'again' | 'hard' | 'good' | 'easy') => {
    if (!currentCard || review.isPending) return;
    setReviewedCard(null);
    setReviewError('');
    if (reviewRequest.current?.cardId !== currentCard.id || reviewRequest.current?.rating !== rating) {
      reviewRequest.current = { cardId: currentCard.id, rating, id: crypto.randomUUID() };
    }
    const request = { reviewId: reviewRequest.current.id, cardId: currentCard.id, expectedReviews: currentCard.reviewCount, selectedOption: null, rating } as const;
    const attempts = (relearnItem?.attempts ?? 0) + 1;
    review.mutate(request, { onSuccess: (updated) => {
      setNowMs(Date.now());
      setReviewedIds((ids) => [...ids, currentCard.id]);
      setRelearn((items) => {
        const rest = items.filter((item) => item.card.id !== currentCard.id);
        return rating === 'again' && attempts < MAX_ATTEMPTS ? [...rest, { card: updated, readyAfter: reviewsDone + 1 + RELEARN_GAP, attempts }] : rest;
      });
      setReviewsDone((done) => done + 1);
      setReviewedCard(updated); setRevealed(false); setAttempt(''); reviewRequest.current = null;
    }, onError: (error) => setReviewError(error.message) });
  };

  if (memoryLoading && !memory) return <div role="status" className="rounded-xl border border-border-subtle bg-surface p-8 text-sm text-text-muted shadow-sm"><LoaderCircle size={15} className="mr-2 inline animate-spin" />Loading recall data…</div>;
  if (memoryError && !memory) return <div className="rounded-xl border border-danger/25 bg-surface p-8 shadow-sm"><h3 className="font-sans text-lg font-semibold tracking-[-0.02em] text-text-primary">Recall data could not load</h3><p role="alert" className="mt-2 text-sm text-danger-fg">{memoryError}</p><button type="button" onClick={onRetryMemory} className="mt-4 rounded-lg border border-border-default bg-surface px-4 py-2 text-sm shadow-control">Retry</button></div>;
  if (!lessonId) return <div className="rounded-xl border border-dashed border-border-default bg-surface p-8 shadow-sm"><h3 className="font-sans text-lg font-semibold tracking-[-0.02em] text-text-primary">Choose a lesson to make recall cards</h3><p className="mt-2 text-sm text-text-secondary">Select a lesson to create a grounded card draft or review its accepted cards.</p></div>;

  return <div className="space-y-5">
    <section className="rounded-xl border border-border-subtle bg-surface p-4 shadow-sm sm:p-6"><header className="flex flex-wrap items-start justify-between gap-4"><div><div className="text-xxs font-semibold uppercase tracking-[.16em] text-accent">Recall studio · FSRS 6</div><h3 className="mt-1 font-sans text-xl font-semibold tracking-tight text-text-primary">Keep the ideas close</h3><p className="mt-1.5 max-w-2xl text-sm leading-6 text-text-secondary">Draft cards from a ready lesson, edit each one, and accept only what you want to remember.</p></div><div className="text-right"><div className="flex items-baseline justify-end gap-2"><span className="text-xs text-text-muted">Due now</span><strong className="font-sans text-2xl font-semibold tabular-nums tracking-tight text-text-primary">{dueCards.length}</strong></div><div className="mt-0.5 text-xxs text-text-muted">{memory?.studyDeck?.cards.length ?? 0} accepted cards total</div></div></header>
      <p className="mt-3 border-t border-border-subtle pt-3 text-xs leading-5 text-text-muted"><span className="font-medium text-text-secondary">Schedule: FSRS 6.</span> Cards are spaced with FSRS 6 and its default parameters. A review interval does not promise or measure a retention rate.</p>
      <div className="mt-4 flex flex-wrap items-center gap-2.5 border-t border-border-subtle pt-4">
        <label className="text-xs font-medium text-text-secondary" htmlFor="draft-card-count">Generate grounded drafts</label>
        <Select value={String(count)} onValueChange={(value) => setCount(Number(value))}>
          <SelectTrigger id="draft-card-count" aria-label="Generate grounded drafts" className="w-28">
            <SelectValue />
          </SelectTrigger>
          <SelectContent>
            {Array.from({ length: 7 }, (_, index) => index + 2).map((value) => (
              <SelectItem key={value} value={String(value)}>{value} cards</SelectItem>
            ))}
          </SelectContent>
        </Select>
        <Button type="button" disabled={generatingDrafts || program.summary.status !== 'active' || selectedLesson?.preparation !== 'ready'} onClick={runGeneration}><Layers size={14} aria-hidden="true" />{generatingDrafts ? 'Generating…' : 'Generate drafts'}</Button>
        <Button type="button" variant="outline" disabled={program.summary.status !== 'active' || selectedLesson?.preparation !== 'ready'} onClick={() => setManualOpen((value) => !value)}><PencilLine size={13} />{manualOpen ? 'Close manual draft' : 'Create manually'}</Button>
      </div>
      {program.summary.status === 'draft' && <p className="mt-3 text-xs text-text-muted">Accept the program before generating cards.</p>}
      {program.summary.status === 'active' && selectedLesson?.preparation !== 'ready' && <p className="mt-3 text-xs text-text-muted">Prepare this lesson before generating grounded card drafts.</p>}
      {generationError && <div role="alert" className="mt-4 flex flex-wrap items-center justify-between gap-3 rounded-xl border border-danger/30 bg-danger-muted p-3 text-sm text-danger-fg"><span>Draft generation failed: {generationError}</span><div className="flex items-center gap-3"><button type="button" onClick={runGeneration} className="inline-flex items-center gap-1 text-xs font-medium underline"><RotateCcw size={12} /> Retry</button><button type="button" onClick={generation.clearError} className="text-xs font-medium underline">Dismiss</button></div></div>}
      {manualOpen && <div className="mt-4"><DraftEditor draftId={null} lessonId={lessonId} program={program} origin="manual" pending={saveDraft.isPending} error={draftSaveTarget === 'manual' ? saveDraft.error?.message : undefined} onSave={(value) => saveDraftValue(null, value)} onCancel={() => setManualOpen(false)} /></div>}
      {draftActionError && <p role="alert" className="mt-3 text-xs text-danger-fg">{draftActionError}</p>}
      <div className="mt-5"><h4 className="font-sans text-base font-semibold tracking-tight text-text-primary">Draft cards <span className="ml-1 text-xs font-normal text-text-muted">{memory?.drafts?.filter((draft) => draft.lessonId === lessonId).length ?? 0}</span></h4>
        {(memory?.drafts?.filter((draft) => draft.lessonId === lessonId) ?? []).length ? <div className="mt-3 space-y-3">{memory?.drafts?.filter((draft) => draft.lessonId === lessonId).map((draft) => <article key={draft.id} aria-label={`Draft card: ${draft.question}`} className="space-y-2"><DraftEditor draftId={draft.id} lessonId={lessonId} program={program} initial={draft} origin={draft.origin} pending={draftPending} error={draftSaveTarget === draft.id ? saveDraft.error?.message : undefined} onSave={(value) => saveDraftValue(draft.id, value)} /><div className="flex justify-end gap-2"><Button type="button" disabled={draftPending || program.summary.status !== 'active' || selectedLesson?.preparation !== 'ready'} onClick={() => acceptCard(draft.id)}><Check size={13} />Accept card</Button><Button type="button" variant="outline" disabled={draftPending} onClick={() => discardCard(draft.id)}><Trash2 size={13} />Discard</Button></div></article>)}</div> : !manualOpen && !generatingDrafts ? <p className="mt-2 rounded-xl border border-dashed border-border-default p-5 text-sm text-text-muted">No drafts for this lesson yet. Generate source-grounded suggestions or write one yourself.</p> : null}
      </div>
    </section>

    <section className="rounded-xl border border-border-subtle bg-surface p-4 shadow-sm sm:p-6">
      <div className="flex flex-wrap items-end justify-between gap-4">
        <div>
          <div className="text-xxs font-semibold uppercase tracking-[.16em] text-accent">In-Studio review</div>
          <h3 className="mt-1 font-sans text-xl font-semibold tracking-tight text-text-primary">Due cards</h3>
          <p className="mt-1 text-xs text-text-secondary">Answer from memory first, then check and rate it. A card you miss comes back later in this review until you recall it.</p>
          {memory?.studyDeck && <FullSessionLink deckId={memory.studyDeck.id} />}
        </div>
        <div className="flex flex-wrap items-center gap-2.5">
          <div role="group" aria-label="Review scope" className="inline-flex flex-wrap items-center gap-0.5 rounded-lg border border-border-subtle bg-surface-sunken p-0.5 text-xs">
            <button
              type="button"
              aria-pressed={reviewScope === 'interleaved'}
              onClick={() => setReviewScope('interleaved')}
              className={`inline-flex h-7 items-center rounded-md px-2.5 text-xs font-medium transition-colors ${
                reviewScope === 'interleaved'
                  ? 'bg-surface text-text-primary shadow-2xs'
                  : 'text-text-secondary hover:text-text-primary'
              }`}
            >
              Interleaved course mix
            </button>
            <button
              type="button"
              aria-pressed={reviewScope === 'lesson'}
              onClick={() => setReviewScope('lesson')}
              className={`inline-flex h-7 items-center rounded-md px-2.5 text-xs font-medium transition-colors ${
                reviewScope === 'lesson'
                  ? 'bg-surface text-text-primary shadow-2xs'
                  : 'text-text-secondary hover:text-text-primary'
              }`}
            >
              This lesson only
            </button>
          </div>
          <span className="rounded-full bg-surface-sunken px-3 py-1 text-xs text-text-muted">{dueCards.length} due · {memory?.studyDeck?.cards.length ?? 0} total</span>
        </div>
      </div>
      {reviewedCard && <p role="status" className="mt-4 rounded-xl bg-success-muted px-4 py-3 text-sm text-success-fg">{reviewedCard.intervalDays >= 1 ? `Review saved. Next interval: ${reviewedCard.intervalDays} days.` : `Review saved. Next review ${fromNow(reviewedCard.dueAt, nowMs)}.`}</p>}
      {reviewError && <p role="alert" className="mt-4 rounded-xl border border-danger/30 bg-danger-muted px-4 py-3 text-sm text-danger-fg">{reviewError}</p>}
      {currentCard ? <article aria-label="Current review card" className="mt-5 min-w-0 rounded-xl border border-border-subtle bg-surface-sunken/35 p-4 wrap-anywhere sm:p-6">
        <div className="flex flex-wrap items-center justify-between gap-2 border-b border-border-subtle pb-3">
          <div className="flex flex-wrap items-center gap-2">
            <div className="text-xxs font-semibold uppercase tracking-[.15em] text-text-muted">Recall prompt</div>
            {currentCardLesson && (
              <span className="inline-flex items-center gap-1 rounded-full border border-border-subtle bg-surface px-2.5 py-0.5 text-xxs font-medium text-text-secondary">
                <span className="text-text-muted">Lesson:</span>
                <span>{currentCardLesson.title}</span>
              </span>
            )}
          </div>
          {dueLessonsCount > 1 && (
            <span className="inline-flex items-center gap-1.5 rounded-full bg-accent-muted px-2.5 py-0.5 text-xxs font-semibold text-accent">
              <Shuffle size={11} />
              Interleaved across {dueLessonsCount} lessons
            </span>
          )}
        </div>
        {relearnItem && !revealed && <p className="mt-3 text-xs text-text-muted">Back again: you missed this earlier in this review. Answer it from memory once more.</p>}<CardText className="mt-3 font-serif text-xl leading-7 text-text-primary" text={currentCard.question} />{!revealed ? <div className="mt-5"><Textarea label="Your answer · commit to one before you look" value={attempt} onChange={(event) => setAttempt(event.target.value)} rows={3} placeholder="Type what you remember…" /><Button type="button" disabled={review.isPending} onClick={() => setRevealed(true)} className="mt-3">{attempt.trim() ? 'Check my answer' : "I don't know yet: show me"}</Button></div> : <div className="mt-5 border-t border-border-subtle pt-5">{attempt.trim() && <div className="mb-4 rounded-lg bg-surface p-3"><div className="text-xs font-semibold uppercase tracking-[.12em] text-text-muted">Your answer</div><p className="mt-1 whitespace-pre-wrap text-sm leading-6 text-text-secondary">{attempt.trim()}</p></div>}<div className="text-xs font-semibold uppercase tracking-[.12em] text-accent">Answer</div><CardText className="mt-2 text-base font-medium leading-6 text-text-primary" text={currentCard.answer} />{currentCard.explanation && <CardText className="mt-2 text-sm leading-6 text-text-secondary" text={currentCard.explanation} />}<CardSources sourceIds={memory?.acceptedCards?.find((origin) => origin.cardId === currentCard.id)?.sourceIds ?? []} program={program} /><div className="mt-5"><div className="mb-2 text-xs text-text-muted">How did recall feel?</div><div className="flex flex-wrap gap-2">{(['again', 'hard', 'good', 'easy'] as const).map((rating) => <Button key={rating} type="button" variant="outline" size="sm" disabled={review.isPending} onClick={() => rateCard(rating)} className="capitalize">{review.isPending ? 'Saving…' : rating}</Button>)}</div></div></div>}</article> : <div className="mt-5 rounded-xl border border-dashed border-border-default p-6 text-center"><h4 className="font-sans text-lg font-semibold tracking-tight text-text-primary">{memory?.studyDeck?.cards.length ? 'You are caught up' : 'No accepted cards yet'}</h4><p className="mt-1.5 text-sm leading-6 text-text-secondary">{memory?.studyDeck?.cards.length ? 'There are no due cards in this program right now.' : 'Accepted cards will appear here when their scheduled review is due.'}</p></div>}
      {memory?.acceptedCards?.length ? <div className="mt-6 border-t border-border-subtle pt-5"><h4 className="font-sans text-base font-semibold tracking-tight text-text-primary">Accepted cards for this lesson</h4>{toggleSuspended.isError && <p role="alert" className="mt-2 text-xs text-danger-fg">{toggleSuspended.error.message}</p>}{acceptedLessonCards.length > 0 ? <AcceptedCardsList items={acceptedLessonCards} busy={toggleSuspended.isPending} onToggleSuspended={(target) => toggleSuspended.mutate({ cardId: target.id, suspended: !target.suspended })} onRequestReset={(target) => setResetTarget({ id: target.id, prompt: target.question })} onRequestDelete={(target) => setDeleteTarget({ id: target.id, prompt: target.question })} /> : <p className="mt-2 text-xs text-text-muted">No accepted cards yet for this lesson.</p>}</div> : null}
    </section>

    <CardLifecycleDialogs
      resetTarget={resetTarget}
      deleteTarget={deleteTarget}
      onCloseReset={() => setResetTarget(null)}
      onCloseDelete={() => setDeleteTarget(null)}
    />
  </div>;
}
