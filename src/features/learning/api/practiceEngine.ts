import type * as Wire from '@/lib/bindings';
import { apiCall } from '@/shared/ipc/transport';
import type { ApiResult } from '@/types';

/** Practice session & coding-program engine commands, returning typed `ApiResult`. */
export const practiceEngineApi = {
  practiceStartSession: (
    request: Wire.StartPracticeSessionRequestDto,
  ): Promise<ApiResult<Wire.PracticeSessionDto>> =>
    apiCall('start_practice_session', { request }),

  practiceGetSession: (
    request: Wire.PracticeSessionRequestDto,
  ): Promise<ApiResult<Wire.PracticeSessionDto>> =>
    apiCall('get_practice_session', { request }),

  practiceMoveStage: (
    request: Wire.MovePracticeStageRequestDto,
  ): Promise<ApiResult<Wire.PracticeSessionDto>> =>
    apiCall('move_practice_stage', { request }),

  practiceCheckPiece: (
    request: Wire.CheckPracticePieceRequestDto,
  ): Promise<ApiResult<Wire.PracticeSessionDto>> =>
    apiCall('check_practice_piece', { request }),

  practiceAskHint: (
    request: Wire.AskPracticeHintRequestDto,
  ): Promise<ApiResult<Wire.PracticeSessionDto>> =>
    apiCall('ask_practice_hint', { request }),

  practiceSendTurn: (
    request: Wire.SendPracticeTurnRequestDto,
  ): Promise<ApiResult<Wire.PracticeSessionDto>> =>
    apiCall('send_practice_turn', { request }),

  practiceRespond: (
    request: Wire.PracticeSessionRequestDto,
  ): Promise<ApiResult<Wire.PracticeSessionDto>> =>
    apiCall('respond_practice_session', { request }),

  practiceObserveDraft: (
    request: Wire.ObservePracticeDraftRequestDto,
  ): Promise<ApiResult<Wire.PracticeSessionDto>> =>
    apiCall('observe_practice_draft', { request }),

  practiceSetClock: (
    request: Wire.SetPracticeClockRequestDto,
  ): Promise<ApiResult<Wire.ClockDto>> =>
    apiCall('set_practice_clock', { request }),

  practiceSetSetting: (
    request: Wire.SetPracticeSettingRequestDto,
  ): Promise<ApiResult<Wire.PracticeSessionDto>> =>
    apiCall('set_practice_setting', { request }),

  practiceRevealSolution: (
    request: Wire.RevealPracticeSolutionRequestDto,
  ): Promise<ApiResult<Wire.PracticeSessionDto>> =>
    apiCall('reveal_practice_solution', { request }),

  practiceFinishSession: (
    request: Wire.FinishPracticeSessionRequestDto,
  ): Promise<ApiResult<Wire.PracticeSessionDto>> =>
    apiCall('finish_practice_session', { request }),

  practiceStartBuild: (
    request: Wire.StartPracticeBuildRequestDto,
  ): Promise<ApiResult<Wire.StartPracticeBuildResultDto>> =>
    apiCall('start_practice_build', { request }),

  practiceCancelBuild: (
    jobId: string,
  ): Promise<ApiResult<null>> =>
    apiCall('cancel_practice_build', { jobId }),

  practiceCheckCodingExample: (
    request: Wire.CheckCodingExampleRequestDto,
  ): Promise<ApiResult<Wire.PracticeSessionDto>> =>
    apiCall('check_coding_example', { request }),

  practiceRemoveCodingExample: (
    request: Wire.RemoveCodingExampleRequestDto,
  ): Promise<ApiResult<Wire.PracticeSessionDto>> =>
    apiCall('remove_coding_example', { request }),

  practiceRunCodingInput: (
    request: Wire.RunCodingInputRequestDto,
  ): Promise<ApiResult<Wire.PracticeSessionDto>> =>
    apiCall('run_coding_input', { request }),
};
