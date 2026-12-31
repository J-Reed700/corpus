import { useCallback, useEffect, useLayoutEffect, useReducer, useRef, useState, type RefObject } from 'react';

import { useSearchParams } from 'react-router';

import { clearProgramBuilderDraft } from '@/features/learning/curriculum/programBuilderDraft';
import { readLastCourse, writeLastCourse } from '@/features/learning/workspace/lastCourse';
import { useAppNavigate } from '@/hooks/app/useAppNavigate';
import type { LearningProgramSummaryDto } from '@/lib/bindings';
import { getErrorMessage } from '@/lib/errors/errorUtils';
import { flushPendingSaves } from '@/lib/lifecycle/pendingSaves';
import type { StudyDestination } from '@/lib/lifecycle/studyActivity';

export type StudioScreen = 'programs' | 'builder' | 'import' | 'export-all';

const REVIEW_PARAMS = ['course', 'lesson', 'review', 'claim'] as const;
const DEEP_LINK_PARAMS = ['course', 'lesson', 'review', 'deck', 'newDeck', 'section', 'drills', 'new', 'builder', 'screen'] as const;

interface StudioRouteState {
  screen: StudioScreen;
  selectedId: string | null;
  destination: StudyDestination | undefined;
  userNavigated: boolean;
  pendingFocusLessonId: string | null;
  pendingScrollFlashcards: boolean;
}

type StudioRouteAction =
  | { type: 'open_program'; programId: string; destination?: StudyDestination; userNavigated?: boolean }
  | { type: 'open_screen'; screen: StudioScreen; userNavigated?: boolean }
  | { type: 'open_destination'; destination: StudyDestination }
  | { type: 'exit_to_library' }
  | { type: 'focus_flashcards' }
  | { type: 'clear_scroll_flashcards' }
  | { type: 'leave_review'; lessonId: string | null }
  | { type: 'clear_focus_lesson' }
  | { type: 'enter_deck' }
  | { type: 'enter_review_course'; programId: string };

function studioRouteReducer(state: StudioRouteState, action: StudioRouteAction): StudioRouteState {
  switch (action.type) {
    case 'open_program':
      return {
        ...state,
        screen: 'programs',
        selectedId: action.programId,
        destination: action.destination ?? state.destination,
        userNavigated: action.userNavigated ?? state.userNavigated,
      };
    case 'open_screen':
      return {
        ...state,
        screen: action.screen,
        selectedId: null,
        userNavigated: action.userNavigated ?? state.userNavigated,
      };
    case 'open_destination':
      return {
        ...state,
        screen: action.destination.screen ?? 'programs',
        selectedId: action.destination.programId ?? null,
        destination: { ...action.destination },
        userNavigated: true,
      };
    case 'exit_to_library':
      return {
        ...state,
        screen: 'programs',
        selectedId: null,
        userNavigated: true,
      };
    case 'focus_flashcards':
      return {
        ...state,
        screen: 'programs',
        selectedId: null,
        userNavigated: true,
        pendingScrollFlashcards: true,
      };
    case 'clear_scroll_flashcards':
      return state.pendingScrollFlashcards ? { ...state, pendingScrollFlashcards: false } : state;
    case 'leave_review':
      return { ...state, pendingFocusLessonId: action.lessonId };
    case 'clear_focus_lesson':
      return state.pendingFocusLessonId !== null ? { ...state, pendingFocusLessonId: null } : state;
    case 'enter_deck':
      return state.screen === 'programs' && state.selectedId === null
        ? state
        : { ...state, screen: 'programs', selectedId: null };
    case 'enter_review_course':
      return state.screen === 'programs' && state.selectedId === action.programId
        ? state
        : { ...state, screen: 'programs', selectedId: action.programId };
  }
}

export interface UseStudioRoutingArgs {
  generatePending: boolean;
  generateError: Error | null;
  generateBuilderFocused: boolean;
  generateHasLiveChannel: boolean;
  finishedProgramId: string | null;
  resetGenerate: () => void;
  setBuilderFocused: (focused: boolean) => void;
  clearFinished: () => void;
  programList: LearningProgramSummaryDto[] | undefined;
  flashcardsRef: RefObject<HTMLElement | null>;
}

/**
 * Single atomic URL + route state dispatcher for Learning Studio.
 * Replaces competing searchParams/destination/screen effects and eliminates
 * DOM-focus timeouts by restoring focus/scroll deterministically in layout.
 */
export function useStudioRouting({
  generatePending,
  generateError,
  generateBuilderFocused,
  generateHasLiveChannel,
  finishedProgramId,
  resetGenerate,
  setBuilderFocused,
  clearFinished,
  programList,
  flashcardsRef,
}: UseStudioRoutingArgs) {
  const [searchParams, setSearchParams] = useSearchParams();
  const navigate = useAppNavigate();
  const [navigationError, setNavigationError] = useState<string>();

  const hasDeepLink = DEEP_LINK_PARAMS.some((param) => searchParams.has(param));
  const [state, dispatch] = useReducer(studioRouteReducer, undefined, (): StudioRouteState => ({
    screen: !hasDeepLink && (generatePending || Boolean(generateError)) && generateBuilderFocused ? 'builder' : 'programs',
    selectedId: null,
    destination: undefined,
    userNavigated: false,
    pendingFocusLessonId: null,
    pendingScrollFlashcards: false,
  }));

  const pushedReviewRef = useRef(false);
  const routedDeckDestRef = useRef<StudyDestination | undefined>(undefined);

  const flashcardRoute = searchParams.has('deck') || searchParams.get('newDeck') === '1';
  const reviewCourse = searchParams.get('review') === 'claims' ? searchParams.get('course') : null;
  const reviewLesson = reviewCourse ? searchParams.get('lesson') : null;
  const reviewClaim = reviewLesson ? searchParams.get('claim') : null;
  const reviewing = Boolean(reviewCourse && reviewLesson);

  const openReview = useCallback((programId: string, lessonId: string, claimId?: string) => {
    pushedReviewRef.current = true;
    setSearchParams((current) => {
      const next = new URLSearchParams(current);
      next.set('course', programId);
      next.set('lesson', lessonId);
      next.set('review', 'claims');
      if (claimId) next.set('claim', claimId);
      else next.delete('claim');
      return next;
    });
  }, [setSearchParams]);

  const leaveReview = useCallback(() => {
    const lessonId = reviewLesson;
    dispatch({ type: 'leave_review', lessonId });
    if (pushedReviewRef.current) {
      pushedReviewRef.current = false;
      void navigate(-1);
    } else {
      setSearchParams((current) => {
        const next = new URLSearchParams(current);
        REVIEW_PARAMS.forEach((key) => next.delete(key));
        return next;
      }, { replace: true });
    }
  }, [navigate, reviewLesson, setSearchParams]);

  const openTask = useCallback(async (next: StudyDestination) => {
    try {
      if (!(await flushPendingSaves())) {
        throw new Error('Your work has not been saved yet. Try again after resolving the save error.');
      }
      setNavigationError(undefined);
      if (next.review === 'claims' && next.programId && next.lessonId) {
        dispatch({ type: 'open_destination', destination: next });
        openReview(next.programId, next.lessonId);
        return;
      }
      dispatch({ type: 'open_destination', destination: next });
    } catch (error) {
      setNavigationError(getErrorMessage(error));
    }
  }, [openReview]);

  // Single atomic URL dispatcher: translates every search-param intent into one
  // state transition + at most one searchParams cleanup.
  const searchKey = searchParams.toString();
  useEffect(() => {
    const params = new URLSearchParams(searchKey);

    if (params.get('review') === 'claims') {
      const courseId = params.get('course');
      if (courseId) dispatch({ type: 'enter_review_course', programId: courseId });
      return;
    }
    pushedReviewRef.current = false;

    if (params.has('deck') || params.get('newDeck') === '1') {
      dispatch({ type: 'enter_deck' });
      return;
    }

    const requestedCourse = params.get('course');
    if (requestedCourse) {
      const requestedLesson = params.get('lesson');
      const requestedTutor = params.get('tab') === 'tutor';
      setSearchParams((current) => {
        const next = new URLSearchParams(current);
        next.delete('course');
        next.delete('lesson');
        next.delete('tab');
        return next;
      }, { replace: true });
      const place: StudyDestination = { programId: requestedCourse };
      if (requestedLesson) place.lessonId = requestedLesson;
      if (requestedTutor) place.tab = 'tutor';
      else if (requestedLesson) place.tab = 'lessons';
      void openTask(place);
      return;
    }

    if (params.get('builder') === '1') {
      setBuilderFocused(true);
      dispatch({ type: 'open_screen', screen: 'builder' });
      setSearchParams((current) => {
        const next = new URLSearchParams(current);
        next.delete('builder');
        return next;
      }, { replace: true });
      return;
    }

    if (params.get('new') === '1') {
      if (!generatePending) resetGenerate();
      setBuilderFocused(true);
      dispatch({ type: 'open_screen', screen: 'builder' });
      setSearchParams((current) => {
        const next = new URLSearchParams(current);
        next.delete('new');
        return next;
      }, { replace: true });
      return;
    }

    const requestedScreen = params.get('screen');
    if (requestedScreen === 'export-all' || requestedScreen === 'import') {
      dispatch({ type: 'open_screen', screen: requestedScreen, userNavigated: true });
      setSearchParams((current) => {
        const next = new URLSearchParams(current);
        next.delete('screen');
        return next;
      }, { replace: true });
      return;
    }

    if (params.get('section') === 'flashcards') {
      setBuilderFocused(false);
      dispatch({ type: 'focus_flashcards' });
      setSearchParams((current) => {
        const next = new URLSearchParams(current);
        next.delete('section');
        return next;
      }, { replace: true });
      return;
    }

    if (params.get('drills') === 'open' && programList) {
      setSearchParams((current) => {
        const next = new URLSearchParams(current);
        next.delete('drills');
        return next;
      }, { replace: true });
      const active = programList.filter((item) => item.status === 'active');
      const last = readLastCourse();
      const target = active.find((item) => item.id === last) ?? active[0];
      if (target) void openTask({ programId: target.id, tab: 'drills' });
    }
  }, [generatePending, openTask, programList, resetGenerate, searchKey, setBuilderFocused, setSearchParams]);

  // Sync URL for StudyDestination opened programmatically (e.g. StudyActivityPanel -> flashcards deck),
  // after selectedId has updated so the save-guard blocker is disarmed before URL navigation.
  useEffect(() => {
    const dest = state.destination;
    if (
      !dest ||
      dest.review ||
      routedDeckDestRef.current === dest ||
      state.screen !== (dest.screen ?? 'programs') ||
      state.selectedId !== (dest.programId ?? null)
    ) {
      return;
    }
    routedDeckDestRef.current = dest;
    const next = new URLSearchParams(
      dest.flashcards ? (dest.deckId ? { deck: dest.deckId } : { section: 'flashcards' }) : {},
    );
    if (next.toString() !== searchKey) setSearchParams(next, { replace: true });
  }, [searchKey, setSearchParams, state.destination, state.screen, state.selectedId]);

  const shouldAutoOpenBuilder =
    !state.userNavigated &&
    !hasDeepLink &&
    !state.destination &&
    state.screen === 'programs' &&
    state.selectedId === null &&
    !flashcardRoute &&
    !reviewing &&
    (generatePending || Boolean(generateError)) &&
    generateBuilderFocused &&
    !generateHasLiveChannel;

  const activeScreen: StudioScreen = shouldAutoOpenBuilder ? 'builder' : state.screen;

  // Persist builder screen on auto-open so dismissing an error keeps the user on builder.
  useLayoutEffect(() => {
    if (shouldAutoOpenBuilder) {
      dispatch({ type: 'open_screen', screen: 'builder', userNavigated: false });
    }
  }, [shouldAutoOpenBuilder]);

  // Open newly finished course when outline generation completes on the builder screen.
  useLayoutEffect(() => {
    if (!finishedProgramId) return;
    clearProgramBuilderDraft();
    clearFinished();
    if (activeScreen === 'builder') {
      dispatch({ type: 'open_program', programId: finishedProgramId });
    }
  }, [activeScreen, clearFinished, finishedProgramId]);

  // Deterministic post-commit DOM focus & scroll (replaces setTimeout(0) + rAF race).
  useLayoutEffect(() => {
    if (!reviewing && state.pendingFocusLessonId) {
      const row = document.getElementById(`lesson-${state.pendingFocusLessonId}`);
      row?.scrollIntoView({ block: 'center' });
      (row?.querySelector<HTMLElement>('button') ?? row)?.focus();
      dispatch({ type: 'clear_focus_lesson' });
    }
  }, [reviewing, state.pendingFocusLessonId]);

  useLayoutEffect(() => {
    if (state.pendingScrollFlashcards && !state.selectedId && activeScreen === 'programs' && !flashcardRoute) {
      flashcardsRef.current?.scrollIntoView({ block: 'start' });
      dispatch({ type: 'clear_scroll_flashcards' });
    }
  }, [activeScreen, flashcardRoute, flashcardsRef, state.pendingScrollFlashcards, state.selectedId]);

  useEffect(() => {
    if (state.selectedId) writeLastCourse(state.selectedId);
  }, [state.selectedId]);

  const openProgram = useCallback((programId: string, userNavigated = true) => {
    dispatch({ type: 'open_program', programId, userNavigated });
  }, []);

  const openScreen = useCallback((screen: StudioScreen, userNavigated = true) => {
    dispatch({ type: 'open_screen', screen, userNavigated });
  }, []);

  const exitToLibrary = useCallback(() => {
    dispatch({ type: 'exit_to_library' });
  }, []);

  return {
    activeScreen,
    selectedId: state.selectedId,
    destination: state.destination,
    navigationError,
    flashcardRoute,
    reviewCourse,
    reviewLesson,
    reviewClaim,
    reviewing,
    openTask,
    openReview,
    leaveReview,
    openProgram,
    openScreen,
    exitToLibrary,
  };
}
