import VaultAPI, { type ApiClient } from '@/lib/api/api';
import type * as Wire from '@/lib/bindings';
import { unwrapApiResult, type ApiResult } from '@/types/api/result';

/**
 * One wrapper per practice session engine command, routed through `ApiClient`
 * (defaulting to `VaultAPI`). Commands return `ApiResult<T>` so callers handle
 * failures explicitly; `observeDraft` unwraps for `useObservation` (which is
 * outside this refactor slice), while `observeDraftResult` exposes the raw
 * `ApiResult<T>`.
 */
export const sessionApi = {
  startSession: (
    request: Wire.StartPracticeSessionRequestDto,
    api: ApiClient = VaultAPI,
  ): Promise<ApiResult<Wire.PracticeSessionDto>> => api.practiceStartSession(request),

  getSession: (
    request: Wire.PracticeSessionRequestDto,
    api: ApiClient = VaultAPI,
  ): Promise<ApiResult<Wire.PracticeSessionDto>> => api.practiceGetSession(request),

  moveStage: (
    request: Wire.MovePracticeStageRequestDto,
    api: ApiClient = VaultAPI,
  ): Promise<ApiResult<Wire.PracticeSessionDto>> => api.practiceMoveStage(request),

  check: (
    request: Wire.CheckPracticePieceRequestDto,
    api: ApiClient = VaultAPI,
  ): Promise<ApiResult<Wire.PracticeSessionDto>> => api.practiceCheckPiece(request),

  askHint: (
    request: Wire.AskPracticeHintRequestDto,
    api: ApiClient = VaultAPI,
  ): Promise<ApiResult<Wire.PracticeSessionDto>> => api.practiceAskHint(request),

  sendTurn: (
    request: Wire.SendPracticeTurnRequestDto,
    api: ApiClient = VaultAPI,
  ): Promise<ApiResult<Wire.PracticeSessionDto>> => api.practiceSendTurn(request),

  respond: (
    request: Wire.PracticeSessionRequestDto,
    api: ApiClient = VaultAPI,
  ): Promise<ApiResult<Wire.PracticeSessionDto>> => api.practiceRespond(request),

  observeDraftResult: (
    request: Wire.ObservePracticeDraftRequestDto,
    api: ApiClient = VaultAPI,
  ): Promise<ApiResult<Wire.PracticeSessionDto>> => api.practiceObserveDraft(request),

  observeDraft: async (
    request: Wire.ObservePracticeDraftRequestDto,
    api: ApiClient = VaultAPI,
  ): Promise<Wire.PracticeSessionDto> => unwrapApiResult(await api.practiceObserveDraft(request)),

  setClock: (
    request: Wire.SetPracticeClockRequestDto,
    api: ApiClient = VaultAPI,
  ): Promise<ApiResult<Wire.ClockDto>> => api.practiceSetClock(request),

  setSetting: (
    request: Wire.SetPracticeSettingRequestDto,
    api: ApiClient = VaultAPI,
  ): Promise<ApiResult<Wire.PracticeSessionDto>> => api.practiceSetSetting(request),

  revealSolution: (
    request: Wire.RevealPracticeSolutionRequestDto,
    api: ApiClient = VaultAPI,
  ): Promise<ApiResult<Wire.PracticeSessionDto>> => api.practiceRevealSolution(request),

  finish: (
    request: Wire.FinishPracticeSessionRequestDto,
    api: ApiClient = VaultAPI,
  ): Promise<ApiResult<Wire.PracticeSessionDto>> => api.practiceFinishSession(request),
};
