import VaultAPI, { type ApiClient } from '@/lib/api/api';
import type * as Wire from '@/lib/bindings';
import { unwrapApiResult } from '@/types/api/result';

/** Program's own commands, routed through `ApiClient` (defaulting to `VaultAPI`). */
export const programApi = {
  startBuild: async (
    request: Wire.StartPracticeBuildRequestDto,
    api: ApiClient = VaultAPI,
  ): Promise<Wire.StartPracticeBuildResultDto> => unwrapApiResult(await api.practiceStartBuild(request)),

  cancelBuild: async (
    jobId: string,
    api: ApiClient = VaultAPI,
  ): Promise<null> => unwrapApiResult(await api.practiceCancelBuild(jobId)),

  checkExample: async (
    request: Wire.CheckCodingExampleRequestDto,
    api: ApiClient = VaultAPI,
  ): Promise<Wire.PracticeSessionDto> => unwrapApiResult(await api.practiceCheckCodingExample(request)),

  removeExample: async (
    request: Wire.RemoveCodingExampleRequestDto,
    api: ApiClient = VaultAPI,
  ): Promise<Wire.PracticeSessionDto> => unwrapApiResult(await api.practiceRemoveCodingExample(request)),

  runInput: async (
    request: Wire.RunCodingInputRequestDto,
    api: ApiClient = VaultAPI,
  ): Promise<Wire.PracticeSessionDto> => unwrapApiResult(await api.practiceRunCodingInput(request)),

  /** The revision of the activity whose draft the learner's code is saved under. */
  async activityRevision(
    programId: string,
    activityId: string,
    api: ApiClient = VaultAPI,
  ): Promise<number> {
    const workspace = unwrapApiResult(await api.getLearningPracticalWorkspace(programId));
    const activity = workspace.activities.find((candidate) => candidate.id === activityId);
    if (!activity) throw new Error('This problem is no longer in the course.');
    return activity.revision;
  },
};
