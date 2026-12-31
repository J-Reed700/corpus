import { useRef, useState } from 'react';

import { useQueryClient } from '@tanstack/react-query';
import { ArrowLeft } from 'lucide-react';

import { LearningModelNotice } from '@/features/learning/curriculum/LearningModelNotice';
import { ProgramBuilder } from '@/features/learning/curriculum/ProgramBuilder';
import { ProgramWorkspace } from '@/features/learning/curriculum/ProgramWorkspace';
import { registerLearningAffected } from '@/features/learning/edits/affected';
import type { FrameworkAction } from '@/features/learning/habits';
import { ClaimReviewScreen } from '@/features/learning/lessons/review/ClaimReviewScreen';
import { ExportAllCourses } from '@/features/learning/portability/ExportAllCourses';
import { ImportCourseFlow } from '@/features/learning/portability/ImportCourseFlow';
import { FlashcardDeckView } from '@/features/learning/recall/flashcards/FlashcardDeckView';
import { readLastCourse } from '@/features/learning/workspace/lastCourse';
import { ProgramLibrary } from '@/features/learning/workspace/ProgramLibrary';
import { StudyActivityPanel } from '@/features/learning/workspace/StudyActivityPanel';
import {
  LEARNING_PROGRAMS_KEY,
  learningProgramKey,
  useAcceptLearningProgram,
  useCompleteLearningLesson,
  useGenerateLearningProgram,
  useLearningProgram,
  useLearningPrograms,
  usePrepareLearningAhead,
  usePrepareLearningLesson,
  usePrepareLearningModule,
} from '@/features/learning/workspace/useLearningStudio';
import { useStudioNavigationGuard } from '@/features/learning/workspace/useStudioNavigationGuard';
import { useStudioRouting } from '@/features/learning/workspace/useStudioRouting';
import { useReaderRoom } from '@/features/reading';
import { ReaderPane } from '@/features/reading/viewers';
import { useStopSpeechOnChange } from '@/features/speech';
import { getErrorMessage } from '@/lib/errors/errorUtils';
import type { StudyDestination } from '@/lib/lifecycle/studyActivity';

import './learningStudio.css';

registerLearningAffected();

type ProgramMutationState = { error: Error | null; variables: { programId: string } | undefined; submittedAt: number };

const mutationErrorFor = (programId: string, mutation: ProgramMutationState) =>
  mutation.variables?.programId === programId ? mutation.error : null;

function latestErrorFor(programId: string, mutations: ProgramMutationState[]): Error | undefined {
  const latest = mutations.reduce<ProgramMutationState | undefined>(
    (best, mutation) => (mutation.variables && (!best || mutation.submittedAt > best.submittedAt) ? mutation : best),
    undefined,
  );
  return (latest && mutationErrorFor(programId, latest)) || undefined;
}

export function LearningStudioPage() {
  const client = useQueryClient();
  const flashcardsRef = useRef<HTMLElement>(null);
  const rowRef = useRef<HTMLDivElement>(null);
  const [workspaceReaderKey, setWorkspaceReaderKey] = useState('');

  const generate = useGenerateLearningProgram();
  const programs = useLearningPrograms();

  const routing = useStudioRouting({
    generatePending: generate.isPending,
    generateError: generate.error,
    generateBuilderFocused: generate.builderFocused,
    generateHasLiveChannel: generate.hasLiveChannel,
    finishedProgramId: generate.finishedProgramId,
    resetGenerate: generate.reset,
    setBuilderFocused: generate.setBuilderFocused,
    clearFinished: generate.clearFinished,
    programList: programs.data,
    flashcardsRef,
  });

  const {
    activeScreen,
    selectedId,
    destination,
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
  } = routing;

  useStopSpeechOnChange(`${activeScreen}:${selectedId}`);
  const navigation = useStudioNavigationGuard(selectedId !== null);
  const detail = useLearningProgram(selectedId);
  const accept = useAcceptLearningProgram();
  const prepare = usePrepareLearningLesson();
  const prepareModule = usePrepareLearningModule();
  const prepareAhead = usePrepareLearningAhead();
  const complete = useCompleteLearningLesson();
  const room = useReaderRoom(rowRef, undefined, [activeScreen, flashcardRoute]);

  const refresh = () => {
    void programs.refetch();
    if (selectedId) void detail.refetch();
  };

  // Landing on an imported course is resuming it: the workspace opens at its current lesson.
  const openImported = (programId: string) => {
    openProgram(programId, false);
    void client.invalidateQueries({ queryKey: LEARNING_PROGRAMS_KEY });
    void client.invalidateQueries({ queryKey: learningProgramKey(programId) });
  };

  const handleSelectFramework = (action: FrameworkAction) => {
    if (action === 'interleaving') {
      flashcardsRef.current?.scrollIntoView({ block: 'start' });
      return;
    }
    const activePrograms = programs.data?.filter((p) => p.status === 'active') ?? [];
    if (!activePrograms.length) return;
    const last = readLastCourse();
    const targetProgram = activePrograms.find((p) => p.id === last) ?? activePrograms[0];
    const destinationMap: Record<Exclude<FrameworkAction, 'interleaving'>, StudyDestination> = {
      'recall-dump': { programId: targetProgram.id, tab: 'recall', recallView: 'brain-dump' },
      'spaced-repetition': { programId: targetProgram.id, tab: 'recall', recallView: 'evolution' },
      feynman: { programId: targetProgram.id, tab: 'workbench', attemptMode: 'feynman' },
      'dual-coding': { programId: targetProgram.id, tab: 'canvas' },
      'handwritten-notes': { programId: targetProgram.id, tab: 'notebook' },
    };
    void openTask(destinationMap[action]);
  };

  const renderContent = () => {
    if (flashcardRoute && !selectedId && activeScreen === 'programs') {
      return <FlashcardDeckView />;
    }
    if (activeScreen === 'import' || activeScreen === 'export-all') {
      return (
        <div className="studio-page-scroll h-full min-h-0 overflow-y-auto bg-bg">
          <div className="mx-auto max-w-3xl">
            <button
              type="button"
              onClick={exitToLibrary}
              className="mb-2 inline-flex min-h-10 items-center gap-2 text-sm text-text-muted hover:text-text-primary"
            >
              <ArrowLeft size={16} /> All programs
            </button>
            {activeScreen === 'import' ? <ImportCourseFlow headingLevel={2} onImported={openImported} /> : <ExportAllCourses />}
          </div>
        </div>
      );
    }
    if (activeScreen === 'builder') {
      return (
        <div className="h-full min-h-0 overflow-y-auto bg-bg px-5 py-7 sm:px-8">
          <LearningModelNotice />
          <ProgramBuilder
            activeDepth={generate.courseDepth}
            onOpenDraft={() => {
              if (generate.progress?.programId) {
                generate.setBuilderFocused(false);
                openProgram(generate.progress.programId);
              }
            }}
            progress={generate.progress}
            cancelling={generate.cancelling}
            onStop={() => { void generate.cancel(); }}
            cancelError={generate.cancelError}
            pending={generate.isPending}
            error={generate.error ?? undefined}
            onDismissError={generate.dismissError}
            onGenerate={(request) => generate.mutate(request)}
            onCancel={() => {
              generate.setBuilderFocused(false);
              exitToLibrary();
            }}
          />
        </div>
      );
    }

    const programDetail = detail.data;
    const reviewTitle = reviewing
      ? programDetail?.modules.flatMap((module) => module.lessons).find((lesson) => lesson.id === reviewLesson)?.title ?? 'Lesson'
      : '';

    return (
      <>
        {reviewing && (
          <div className="h-full min-h-0">
            {reviewCourse && reviewLesson && programDetail?.summary.id === reviewCourse ? (
              <ClaimReviewScreen
                key={`${reviewCourse}:${reviewLesson}:${reviewClaim}`}
                programId={reviewCourse}
                lessonId={reviewLesson}
                focusClaimId={reviewClaim}
                lessonTitle={reviewTitle}
                courseRevision={programDetail.summary.revision}
                onBack={leaveReview}
              />
            ) : detail.isError ? (
              <div role="alert" className="m-6 rounded-xl bg-danger-muted p-4 text-sm text-text-primary">
                <p>{getErrorMessage(detail.error)}</p>
                <button type="button" onClick={leaveReview} className="mt-3 underline">Back to the course</button>
              </div>
            ) : (
              <p role="status" className="p-6 text-sm text-text-muted">Loading the review…</p>
            )}
          </div>
        )}
        {/* The course page stays mounted behind the review, so leaving it returns to the same tab and scroll. */}
        <div ref={rowRef} hidden={reviewing} className="flex h-full min-h-0 w-full min-w-0 overflow-hidden">
          <div className={`studio-page-scroll h-full min-h-0 min-w-0 flex-1 overflow-y-auto bg-bg ${selectedId ? 'studio-page-scroll--workspace' : ''}`}>
            {!selectedId && <LearningModelNotice />}
            {navigation.error && (
              <p role="alert" className="mx-auto mb-4 max-w-[1360px] rounded-xl border border-danger/25 bg-danger-muted/40 p-3 text-sm text-text-primary">
                {navigation.error}
              </p>
            )}
            {selectedId ? (
              detail.isLoading ? (
                <div className="mx-auto flex max-w-5xl items-center justify-center rounded-xl border border-border-subtle bg-surface p-16 text-sm text-text-muted shadow-sm">
                  Loading your program…
                </div>
              ) : detail.isError || !programDetail ? (
                <div className="mx-auto max-w-3xl rounded-xl border border-danger/25 bg-danger-muted/30 p-8">
                  <h2 className="font-sans text-xl font-semibold tracking-[-0.025em] text-text-primary">This program could not be opened</h2>
                  <p className="mt-2 text-sm text-text-secondary">{getErrorMessage(detail.error)}</p>
                  <div className="mt-5 flex gap-2">
                    <button type="button" onClick={refresh} className="studio-button studio-button-primary">Retry</button>
                    <button type="button" onClick={exitToLibrary} className="studio-button">All programs</button>
                  </div>
                </div>
              ) : (
                <ProgramWorkspace
                  key={selectedId}
                  destination={destination?.programId === selectedId ? destination : undefined}
                  initialTangentId={destination?.tangentId}
                  outlineGeneration={generate.progress?.programId === selectedId ? generate : undefined}
                  program={programDetail}
                  onBack={() => {
                    exitToLibrary();
                    void client.invalidateQueries({ queryKey: LEARNING_PROGRAMS_KEY });
                  }}
                  onOpenProgram={openImported}
                  onReview={openReview}
                  onReaderContextChange={setWorkspaceReaderKey}
                  acceptance={{
                    onAccept: (title) => {
                      const expectedRevision = programDetail.summary.revision;
                      void (async () => {
                        try {
                          const accepted = await accept.mutateAsync({ programId: selectedId, expectedRevision, title });
                          const first = accepted.modules[0];
                          if (first) {
                            await prepareModule.mutateAsync({
                              programId: accepted.summary.id,
                              moduleId: first.id,
                              expectedRevision: accepted.summary.revision,
                            });
                          }
                        } catch {
                          /* error tracked by mutation state */
                        }
                      })();
                    },
                    pending: accept.isPending,
                    error: mutationErrorFor(selectedId, accept) ? getErrorMessage(accept.error) : undefined,
                  }}
                  preparation={{
                    onPrepare: (lesson) =>
                      prepare.mutate({ programId: selectedId, lessonId: lesson.id, expectedRevision: programDetail.summary.revision }),
                    onPrepareModule: (module) =>
                      prepareModule.mutate({ programId: selectedId, moduleId: module.id, expectedRevision: programDetail.summary.revision }),
                    onLessonOpened: (lessonId) => prepareAhead.mutate({ programId: selectedId, lessonId }),
                    pending: prepare.isPending || prepareModule.isPending,
                    error: latestErrorFor(selectedId, [prepare, prepareModule, prepareAhead]),
                  }}
                  completion={{
                    onComplete: (lesson) =>
                      complete.mutate({ programId: selectedId, lessonId: lesson.id, expectedRevision: programDetail.summary.revision }),
                    pending: complete.isPending,
                    error: mutationErrorFor(selectedId, complete) ?? undefined,
                  }}
                />
              )
            ) : (
              <ProgramLibrary
                programs={programs.data}
                loading={programs.isLoading}
                error={programs.isError ? getErrorMessage(programs.error) : undefined}
                onRetry={refresh}
                onOpen={(id) => {
                  openProgram(id);
                  void client.invalidateQueries({ queryKey: learningProgramKey(id) });
                }}
                onBuild={() => {
                  generate.setBuilderFocused(true);
                  openScreen('builder');
                }}
                onImport={() => openScreen('import')}
                onExport={() => openScreen('export-all')}
                onSelectFramework={handleSelectFramework}
                onOpenDestination={(next) => void openTask(next)}
                flashcardsRef={flashcardsRef}
                outlineGeneration={{
                  isPending: generate.isPending,
                  progress: generate.progress,
                  goal: generate.goal,
                  cancelling: generate.cancelling,
                  cancelError: generate.cancelError,
                  error: generate.error,
                  onOpenBuilder: () => {
                    generate.setBuilderFocused(true);
                    openScreen('builder');
                  },
                  onOpenDraft: () => {
                    if (generate.progress?.programId) {
                      generate.setBuilderFocused(false);
                      openProgram(generate.progress.programId);
                    }
                  },
                  onCancel: () => { void generate.cancel(); },
                  onDismissError: generate.dismissError,
                }}
              />
            )}
          </div>
          <ReaderPane
            rowWidth={room.width}
            availableWidth={room.available}
            resetKey={`${selectedId ?? ''}:${reviewing}:${selectedId ? workspaceReaderKey : ''}`}
          />
        </div>
      </>
    );
  };

  return (
    <div className="learning-studio flex h-full min-h-0 flex-col">
      <StudyActivityPanel onOpen={(next) => void openTask(next)} />
      {navigationError && (
        <p role="alert" className="px-6 py-3 text-sm text-danger-fg">
          Could not save before opening this task: {navigationError}
        </p>
      )}
      <div className="min-h-0 flex-1">{renderContent()}</div>
    </div>
  );
}
