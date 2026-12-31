import { useLayoutEffect, useRef } from 'react';

import {
  type AttachSourceVariables,
  useLessonAttachMutation,
  useLessonAttachStatus,
} from '@/features/learning/sources/useSourceOperations';
import type { ClaimAttachReportDto } from '@/lib/bindings';

export type AddSourceVariables = AttachSourceVariables;

/**
 * "Add a source" over `attach_learning_claim_evidence`, or over
 * `attach_learning_lesson_source` for the whole lesson (§3.6, §5.3): the
 * stage it is at, live, and the report when it ends. Persists across unmount
 * via TanStack Query's `MutationCache`; explicit Cancel discards it.
 */
export function useAddSource(
  programId: string,
  lessonId: string,
  describeBanner?: (report: ClaimAttachReportDto) => string | null,
) {
  const status = useLessonAttachStatus(programId, lessonId);
  const { runAttach } = useLessonAttachMutation(programId, lessonId);
  const describeRef = useRef(describeBanner);
  useLayoutEffect(() => {
    describeRef.current = describeBanner;
  }, [describeBanner]);

  return {
    isPending: status.isPending,
    backendPending: status.backendPending,
    progress: status.progress,
    mutateAsync: (variables: AddSourceVariables) =>
      runAttach(variables, (report) => (describeRef.current ? describeRef.current(report) : null)),
    cancel: status.cancel,
    clearBanner: status.clearBanner,
  };
}
