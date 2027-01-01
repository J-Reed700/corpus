//! Tauri IPC commands for coding sessions: thin wrappers over `sourcework_learning::practice::coding::session`
//! (docs/design/2026-11-08-coding-sessions-and-one-practice-area.md section 7.5).

use async_trait::async_trait;
use sha2::Digest;
use tauri::State;

use crate::features::learning::practical_repository::LearningPracticalRepository;
use crate::features::learning::practical_runs::start_coding_run;
use crate::interfaces::di::states::LearningState;
use sourcework_core::domain::learning::practice::work::{Exercise, KindId, Rung};
use sourcework_core::shared::error::{AppError, Result as CoreResult};
use sourcework_core::shared::ipc::ApiError;
use sourcework_learning::drills::runner::{runner_for, CodeRunner};
use sourcework_learning::embedded_runtime::BuiltinRuntimes;
use sourcework_learning::practical_dto::LearningPracticalRunDto;
use sourcework_learning::practical_runs::CodingRunStart;
use sourcework_learning::practice::coding::dto::{
    StartPracticeBuildRequestDto, StartPracticeBuildResultDto,
};
use sourcework_learning::practice::coding::examples::ExampleCheck;
use sourcework_learning::practice::coding::jobs::{
    practice_build_request, PRACTICE_BUILD, PRACTICE_BUILD_STEPS,
};
use sourcework_learning::practice::coding::problem::{CaseResult, Problem};
use sourcework_learning::practice::coding::session::{
    CodingAids, CodingRuns, CodingSessions, LiveCodingAids, SystemClock,
};
use sourcework_learning::practice::kinds::program::dto::{
    CheckCodingExampleRequestDto, RemoveCodingExampleRequestDto, RunCodingInputRequestDto,
};
use sourcework_learning::practice::kinds::program::toolchain::BuiltinToolchains;
use sourcework_learning::practice::session::counterpart::Reply;
use sourcework_learning::practice::session::debrief::Debrief;
use sourcework_learning::practice::session::dto::{
    AskPracticeHintRequestDto, CheckPracticePieceRequestDto, ClockDto,
    FinishPracticeSessionRequestDto, ListPracticeSessionsRequestDto, MovePracticeStageRequestDto,
    ObservePracticeDraftRequestDto, PracticeDueDto, PracticeDueRequestDto, PracticeSessionDto,
    PracticeSessionRequestDto, PracticeSessionSummaryDto, RevealPracticeSolutionRequestDto,
    SendPracticeTurnRequestDto, SetPracticeClockRequestDto, SetPracticeSettingRequestDto,
    StartPracticeSessionRequestDto,
};
use sourcework_learning::practice::session::kind::{Hint, Kind, Kinds};
use sourcework_learning::practice::session::live::{LiveAids, LiveDebriefer};
use sourcework_learning::practice::session::observation::Observation;
use sourcework_learning::practice::session::policy::{Cue, Policy};
use sourcework_learning::practice::session::ports::{Aids, Debriefer};
use sourcework_learning::practice::session::record::DebriefSession;
use std::sync::Arc;

fn repo_of(state: &LearningState) -> LearningPracticalRepository {
    LearningPracticalRepository::new(state.database().clone())
}

fn unused<T>() -> CoreResult<T> {
    Err(AppError::InvalidState(
        "This command does not use the model or the runner.".into(),
    ))
}

/// Aids for a command that never asks the model or the runner.
struct NoAids;

#[async_trait]
impl CodingAids for NoAids {
    async fn check_example(&self, _: &Problem, _: &[String], _: &str) -> CoreResult<ExampleCheck> {
        unused()
    }
    async fn reference_answer(&self, _: &Problem, _: &[String]) -> CoreResult<CaseResult> {
        unused()
    }
}

#[async_trait]
impl Aids for NoAids {
    fn model_name(&self) -> &str {
        ""
    }
    async fn hint(
        &self,
        _: &Kind,
        _: &Exercise,
        _: &Observation,
        _: Rung,
        _: bool,
    ) -> CoreResult<Hint> {
        unused()
    }
    async fn reply(
        &self,
        _: &Kind,
        _: &Exercise,
        _: &Policy,
        _: &Cue,
        _: &Observation,
    ) -> CoreResult<Option<Reply>> {
        unused()
    }
}

/// A debriefer for a command that never finishes a session.
struct NoDebrief;

#[async_trait]
impl Debriefer for NoDebrief {
    async fn debrief(&self, _: &Kind, _: &DebriefSession) -> CoreResult<Debrief> {
        unused()
    }
}

/// The kinds of work the app registers, running programs on the built-in runtimes. Built once, at plugin setup.
pub(crate) fn kinds_of(runtimes: &BuiltinRuntimes) -> CoreResult<Kinds> {
    Kinds::new([sourcework_learning::practice::kinds::program::kind(
        Arc::new(BuiltinToolchains::new(runtimes.clone())),
    )])
}

/// Runs a coding run on the built-in runtime and waits for it.
struct DesktopRuns<'a> {
    state: &'a LearningState,
    runtimes: &'a BuiltinRuntimes,
}

#[async_trait]
impl CodingRuns for DesktopRuns<'_> {
    async fn start(
        &self,
        start: &CodingRunStart,
        payload_hash: &str,
    ) -> CoreResult<LearningPracticalRunDto> {
        start_coding_run(
            &repo_of(self.state),
            &self.state.practical_run_registry(),
            self.state.background(),
            self.runtimes,
            start,
            payload_hash,
        )
        .await
    }
}

/// The runner for the language of the session's problem.
async fn runner_of(
    repo: &LearningPracticalRepository,
    program_id: &str,
    session_id: &str,
    runtimes: &BuiltinRuntimes,
) -> Result<Box<dyn CodeRunner>, ApiError> {
    let language = repo
        .coding_session(program_id, session_id)
        .await
        .map_err(ApiError::from)?
        .problem
        .spec
        .language;
    runner_for(&language, runtimes).ok_or_else(|| {
        ApiError::from(AppError::ServiceNotAvailable(format!(
            "No built-in runtime for {language}."
        )))
    })
}

/// Binds `$sessions` to the session services around `$aids` and `$debriefer`.
macro_rules! sessions {
    ($sessions:ident, $state:expr, $runtimes:expr, $kinds:expr, $repo:expr, $aids:expr, $own:expr, $debriefer:expr) => {
        let runs = DesktopRuns {
            state: &$state,
            runtimes: &$runtimes,
        };
        let $sessions = CodingSessions {
            repo: &$repo,
            kinds: &$kinds,
            aids: $aids,
            own: $own,
            runs: &runs,
            debriefer: $debriefer,
            clock: &SystemClock,
        };
    };
}

/// Binds `$sessions` for a command that reaches neither the model nor `CodingAids`
/// (coding runs still execute through `DesktopRuns`).
macro_rules! plain_sessions {
    ($sessions:ident, $state:expr, $runtimes:expr, $kinds:expr, $repo:expr) => {
        sessions!($sessions, $state, $runtimes, $kinds, $repo, &NoAids, &NoAids, &NoDebrief);
    };
}

/// Binds `$sessions` for a command that executes code on the session's runner
/// without requiring a loaded Learning model.
macro_rules! runner_sessions {
    ($sessions:ident, $request:expr, $state:expr, $runtimes:expr, $kinds:expr, $repo:expr) => {
        let runner = runner_of(
            &$repo,
            &$request.program_id,
            &$request.session_id,
            &$runtimes,
        )
        .await?;
        let own = LiveCodingAids {
            runner: runner.as_ref(),
            cancel: $state.background().token(),
        };
        sessions!($sessions, $state, $runtimes, $kinds, $repo, &NoAids, &own, &NoDebrief);
    };
}

/// Binds `$sessions` for a command that asks the Learning model without
/// requiring a code runner.
macro_rules! llm_sessions {
    ($sessions:ident, $state:expr, $runtimes:expr, $kinds:expr, $repo:expr) => {
        let pin = $state
            .learning_llm(Default::default())
            .await
            .map_err(ApiError::from)?;
        let aids = LiveAids {
            llm: pin.llm.as_ref(),
            cancel: $state.background().token(),
        };
        sessions!($sessions, $state, $runtimes, $kinds, $repo, &aids, &NoAids, &NoDebrief);
    };
    ($sessions:ident, $state:expr, $runtimes:expr, $kinds:expr, $repo:expr, debrief) => {
        let pin = $state
            .learning_llm(Default::default())
            .await
            .map_err(ApiError::from)?;
        let aids = LiveAids {
            llm: pin.llm.as_ref(),
            cancel: $state.background().token(),
        };
        let debriefer = LiveDebriefer {
            llm: pin.llm.as_ref(),
        };
        sessions!($sessions, $state, $runtimes, $kinds, $repo, &aids, &NoAids, &debriefer);
    };
}

/// Queues a coding problem build job that generates and proves a problem before saving it.
#[tauri::command]
#[specta::specta]
pub async fn start_practice_build(
    request: StartPracticeBuildRequestDto,
    state: State<'_, LearningState>,
) -> Result<StartPracticeBuildResultDto, ApiError> {
    let requested = serde_json::to_value(practice_build_request(&request).map_err(ApiError::from)?)
        .map_err(|e| ApiError::internal(format!("Failed to serialize build request: {e}")))?;
    let payload_hash = format!(
        "{:x}",
        sha2::Sha256::digest(requested.to_string().as_bytes())
    );
    let new_job = sourcework_runtime::jobs::NewJob {
        kind: PRACTICE_BUILD.into(),
        subject_id: Some(format!("{}:coding", request.program_id)),
        operation_id: request.operation_id.clone(),
        payload_hash,
        requested,
        progress_total: PRACTICE_BUILD_STEPS,
        message: "Waiting to build coding problem".into(),
    };
    let job = state
        .jobs()
        .submit(&new_job)
        .await
        .map_err(ApiError::from)?;
    state.jobs().submitted(&job.id).await;
    Ok(StartPracticeBuildResultDto { job_id: job.id })
}

/// Cancels a coding problem build the learner backed out of, so it stops
/// using the model and is not picked up again after a reload. A build that
/// has already finished is left as it is.
#[tauri::command]
#[specta::specta]
pub async fn cancel_practice_build(
    job_id: String,
    state: State<'_, LearningState>,
) -> Result<(), ApiError> {
    let job = state
        .jobs()
        .store()
        .get(&job_id)
        .await
        .map_err(ApiError::from)?;
    if job.kind != PRACTICE_BUILD {
        return Err(ApiError::from(AppError::InvalidState(
            "That job is not a coding problem build.".into(),
        )));
    }
    match state.jobs().cancel(&job_id).await {
        Ok(_) | Err(AppError::InvalidState(_)) => Ok(()),
        Err(error) => Err(ApiError::from(error)),
    }
}

#[tauri::command]
#[specta::specta]
pub async fn start_practice_session(
    request: StartPracticeSessionRequestDto,
    state: State<'_, LearningState>,
    runtimes: State<'_, BuiltinRuntimes>,
    kinds: State<'_, Kinds>,
) -> Result<PracticeSessionDto, ApiError> {
    let repo = repo_of(&state);
    plain_sessions!(sessions, state, runtimes, kinds, repo);
    sessions.start(&request).await.map_err(ApiError::from)
}

#[tauri::command]
#[specta::specta]
pub async fn get_practice_session(
    request: PracticeSessionRequestDto,
    state: State<'_, LearningState>,
    runtimes: State<'_, BuiltinRuntimes>,
    kinds: State<'_, Kinds>,
) -> Result<PracticeSessionDto, ApiError> {
    let repo = repo_of(&state);
    plain_sessions!(sessions, state, runtimes, kinds, repo);
    sessions.get(&request).await.map_err(ApiError::from)
}

#[tauri::command]
#[specta::specta]
pub async fn list_practice_sessions(
    request: ListPracticeSessionsRequestDto,
    state: State<'_, LearningState>,
    runtimes: State<'_, BuiltinRuntimes>,
    kinds: State<'_, Kinds>,
) -> Result<Vec<PracticeSessionSummaryDto>, ApiError> {
    let repo = repo_of(&state);
    plain_sessions!(sessions, state, runtimes, kinds, repo);
    sessions.list(&request).await.map_err(ApiError::from)
}

#[tauri::command]
#[specta::specta]
pub async fn move_practice_stage(
    request: MovePracticeStageRequestDto,
    state: State<'_, LearningState>,
    runtimes: State<'_, BuiltinRuntimes>,
    kinds: State<'_, Kinds>,
) -> Result<PracticeSessionDto, ApiError> {
    let repo = repo_of(&state);
    plain_sessions!(sessions, state, runtimes, kinds, repo);
    sessions.move_stage(&request).await.map_err(ApiError::from)
}

#[tauri::command]
#[specta::specta]
pub async fn check_coding_example(
    request: CheckCodingExampleRequestDto,
    state: State<'_, LearningState>,
    runtimes: State<'_, BuiltinRuntimes>,
    kinds: State<'_, Kinds>,
) -> Result<PracticeSessionDto, ApiError> {
    let repo = repo_of(&state);
    runner_sessions!(sessions, request, state, runtimes, kinds, repo);
    sessions
        .check_example(&request)
        .await
        .map_err(ApiError::from)
}

#[tauri::command]
#[specta::specta]
pub async fn remove_coding_example(
    request: RemoveCodingExampleRequestDto,
    state: State<'_, LearningState>,
    runtimes: State<'_, BuiltinRuntimes>,
    kinds: State<'_, Kinds>,
) -> Result<PracticeSessionDto, ApiError> {
    let repo = repo_of(&state);
    plain_sessions!(sessions, state, runtimes, kinds, repo);
    sessions
        .remove_example(&request)
        .await
        .map_err(ApiError::from)
}

#[tauri::command]
#[specta::specta]
pub async fn check_practice_piece(
    request: CheckPracticePieceRequestDto,
    state: State<'_, LearningState>,
    runtimes: State<'_, BuiltinRuntimes>,
    kinds: State<'_, Kinds>,
) -> Result<PracticeSessionDto, ApiError> {
    let repo = repo_of(&state);
    plain_sessions!(sessions, state, runtimes, kinds, repo);
    sessions.run(&request).await.map_err(ApiError::from)
}

/// The learner's code on one input of their choosing, with no verdict.
#[tauri::command]
#[specta::specta]
pub async fn run_coding_input(
    request: RunCodingInputRequestDto,
    state: State<'_, LearningState>,
    runtimes: State<'_, BuiltinRuntimes>,
    kinds: State<'_, Kinds>,
) -> Result<PracticeSessionDto, ApiError> {
    let repo = repo_of(&state);
    runner_sessions!(sessions, request, state, runtimes, kinds, repo);
    sessions.run_input(&request).await.map_err(ApiError::from)
}

#[tauri::command]
#[specta::specta]
pub async fn ask_practice_hint(
    request: AskPracticeHintRequestDto,
    state: State<'_, LearningState>,
    runtimes: State<'_, BuiltinRuntimes>,
    kinds: State<'_, Kinds>,
) -> Result<PracticeSessionDto, ApiError> {
    let repo = repo_of(&state);
    llm_sessions!(sessions, state, runtimes, kinds, repo);
    sessions.ask_hint(&request).await.map_err(ApiError::from)
}

#[tauri::command]
#[specta::specta]
pub async fn send_practice_turn(
    request: SendPracticeTurnRequestDto,
    state: State<'_, LearningState>,
    runtimes: State<'_, BuiltinRuntimes>,
    kinds: State<'_, Kinds>,
) -> Result<PracticeSessionDto, ApiError> {
    let repo = repo_of(&state);
    plain_sessions!(sessions, state, runtimes, kinds, repo);
    sessions.send_turn(&request).await.map_err(ApiError::from)
}

#[tauri::command]
#[specta::specta]
pub async fn respond_practice_session(
    request: PracticeSessionRequestDto,
    state: State<'_, LearningState>,
    runtimes: State<'_, BuiltinRuntimes>,
    kinds: State<'_, Kinds>,
) -> Result<PracticeSessionDto, ApiError> {
    let repo = repo_of(&state);
    llm_sessions!(sessions, state, runtimes, kinds, repo);
    sessions.respond(&request).await.map_err(ApiError::from)
}

#[tauri::command]
#[specta::specta]
pub async fn observe_practice_draft(
    request: ObservePracticeDraftRequestDto,
    state: State<'_, LearningState>,
    runtimes: State<'_, BuiltinRuntimes>,
    kinds: State<'_, Kinds>,
) -> Result<PracticeSessionDto, ApiError> {
    let repo = repo_of(&state);
    plain_sessions!(sessions, state, runtimes, kinds, repo);
    sessions
        .observe_draft(&request)
        .await
        .map_err(ApiError::from)
}

#[tauri::command]
#[specta::specta]
pub async fn set_practice_clock(
    request: SetPracticeClockRequestDto,
    state: State<'_, LearningState>,
    runtimes: State<'_, BuiltinRuntimes>,
    kinds: State<'_, Kinds>,
) -> Result<ClockDto, ApiError> {
    let repo = repo_of(&state);
    plain_sessions!(sessions, state, runtimes, kinds, repo);
    sessions.set_clock(&request).await.map_err(ApiError::from)
}

#[tauri::command]
#[specta::specta]
pub async fn set_practice_setting(
    request: SetPracticeSettingRequestDto,
    state: State<'_, LearningState>,
    runtimes: State<'_, BuiltinRuntimes>,
    kinds: State<'_, Kinds>,
) -> Result<PracticeSessionDto, ApiError> {
    let repo = repo_of(&state);
    plain_sessions!(sessions, state, runtimes, kinds, repo);
    sessions.set_setting(&request).await.map_err(ApiError::from)
}

#[tauri::command]
#[specta::specta]
pub async fn reveal_practice_solution(
    request: RevealPracticeSolutionRequestDto,
    state: State<'_, LearningState>,
    runtimes: State<'_, BuiltinRuntimes>,
    kinds: State<'_, Kinds>,
) -> Result<PracticeSessionDto, ApiError> {
    let repo = repo_of(&state);
    plain_sessions!(sessions, state, runtimes, kinds, repo);
    sessions
        .reveal_solution(&request)
        .await
        .map_err(ApiError::from)
}

#[tauri::command]
#[specta::specta]
pub async fn finish_practice_session(
    request: FinishPracticeSessionRequestDto,
    state: State<'_, LearningState>,
    runtimes: State<'_, BuiltinRuntimes>,
    kinds: State<'_, Kinds>,
) -> Result<PracticeSessionDto, ApiError> {
    let repo = repo_of(&state);
    llm_sessions!(sessions, state, runtimes, kinds, repo, debrief);
    sessions.finish(&request).await.map_err(ApiError::from)
}

#[tauri::command]
#[specta::specta]
pub async fn practice_due(
    request: PracticeDueRequestDto,
    state: State<'_, LearningState>,
    runtimes: State<'_, BuiltinRuntimes>,
    kinds: State<'_, Kinds>,
) -> Result<PracticeDueDto, ApiError> {
    let code_fits = crate::features::learning::practice_fit::fits(
        &super::practice::practice_repo(&state),
        &kinds,
        &request.program_id,
    )
    .await
    .map_err(ApiError::from)?
    .contains(&KindId::new(
        sourcework_learning::practice::kinds::program::KIND,
    ));
    let repo = repo_of(&state);
    plain_sessions!(sessions, state, runtimes, kinds, repo);
    sessions
        .due(&request, code_fits)
        .await
        .map_err(ApiError::from)
}
