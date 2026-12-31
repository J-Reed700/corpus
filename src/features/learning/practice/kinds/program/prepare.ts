import type { ApiClient } from '@/lib/api/api';
import type * as Wire from '@/lib/bindings';

import { programApi } from './programApi';

/** The revision of the activity the learner's code is saved under; 0 for a finished session, which saves nothing. */
export function prepareProgram(programId: string, session: Wire.PracticeSessionDto, api?: ApiClient): Promise<number> {
  if (session.finished) return Promise.resolve(0);
  return api
    ? programApi.activityRevision(programId, session.activityId, api)
    : programApi.activityRevision(programId, session.activityId);
}
