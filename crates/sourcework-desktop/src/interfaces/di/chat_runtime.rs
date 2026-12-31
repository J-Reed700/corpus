//! Adapts desktop composition to the explicit chat workflow contracts through
//! dedicated narrow adapter structs (holding only the 1–6 handles each port
//! actually uses) composed into [`DesktopChatRuntime`], instead of
//! implementing every chat trait directly on the monolithic [`Container`].

use crate::features::conversation::chat::cancellation::TurnCancellationRegistry;
use crate::features::conversation::chat::ports::*;
use crate::features::conversation::chat::retrieval::PlannerHealth;
use crate::features::conversation::chat::ResearchWaiters;
use crate::features::conversation::handoff::HandoffsInFlight;
use crate::features::conversation::memory::CompactionSlots;
use crate::features::conversation::repository::{BranchRepository, ConversationRepository};
use crate::features::conversation::use_cases::CreateConversationUseCase;
use crate::features::conversation::ConversationServiceTrait;
use crate::features::embedding::runtime::ActiveEmbedding;
use crate::features::explorer::index::manager::FolderIndexManager;
use crate::features::explorer::prompt::ExplorerTurn as FolderTurn;
use crate::features::function_calling::{FunctionExecutorTrait, FunctionRegistryTrait};
use crate::features::git_review::service::GitReviewService;
use crate::features::git_review::turn::ReviewTurn;
use crate::features::learning::references::course_index::CourseIndexes;
use crate::features::learning::repository::LearningRepository;
use crate::features::learning::tutor::CourseTurn;
use crate::features::llm::di::{chat_model_choice, ModelRequest, ModelSelection, RoleModels};
use crate::features::settings::use_cases::GetSettingsUseCase;
use crate::features::summaries::di::{build_summary_search, SummaryTier};
use crate::features::summaries::repository::SqliteSummaryRepository;
use crate::features::vault::writeback::{spawn_sync_workspace_note, VaultWriterHandle};
use crate::features::web::services::web::WebService;
use crate::features::web::snapshots::WebPageSnapshotService;
use crate::infrastructure::security::SecurityContext;
use crate::interfaces::di::container::port_bindings::{ChatThreadDeleter, SqliteSynthesisEntries};
use crate::interfaces::di::Container;
use async_trait::async_trait;
use sourcework_core::application::contracts::settings::SettingsDto;
use sourcework_core::application::contracts::tools::{
    FunctionCall, FunctionResult, ToolDefinition,
};
use sourcework_core::application::contracts::turn_focus::TurnFocus;
use sourcework_core::application::contracts::web::FetchUrlContentOutput;
use sourcework_core::application::ports::conversation_context::ConversationContextPort;
use sourcework_core::application::ports::conversation_memory::ConversationMemoryPort;
use sourcework_core::application::ports::document_scope::DocumentScopePort;
use sourcework_core::application::ports::hybrid_search::HybridSearchTrait;
use sourcework_core::application::ports::llm_port::{
    ModelRequirements, ModelRole, OptionalLlmLoader, PinnedModel,
};
use sourcework_core::application::ports::query_interpreter::QueryInterpreter;
use sourcework_core::application::ports::summary_search::SummarySearchPort;
use sourcework_core::application::ports::{
    ChatImagesPort, ChunkRepositoryPort, ConversationHistoryPort, DocumentRepository,
    EmbeddingPort, HubSpokeTriggerPort, LLMPort, SettingsRepositoryPort,
};
use sourcework_core::application::services::model_contract::kept::{KeptNames, TurnNames};
use sourcework_core::domain::models::model_ref::ModelRef;
use sourcework_core::shared::error::Result;
use sourcework_core::shared::runtime::background::BackgroundTasks;
use sourcework_runtime::jobs::JobRuntime;
use sourcework_runtime::persistence::Database;
use std::path::PathBuf;
use std::sync::Arc;
use tracing::warn;

/// Narrow adapter for [`ChatModels`]: holds only the database (for per-chat
/// model choices), [`RoleModels`], and [`ActiveEmbedding`].
#[derive(Clone)]
pub(crate) struct DesktopChatModels {
    database: Database,
    role_models: RoleModels,
    active_embedding: ActiveEmbedding,
}

#[async_trait]
impl ChatModels for DesktopChatModels {
    async fn chat_llm_for(
        &self,
        conversation_id: &str,
        request_override: Option<&ModelRef>,
        requirements: ModelRequirements,
    ) -> Result<PinnedModel> {
        let (choice, title) = chat_model_choice(&self.database, conversation_id).await?;
        self.role_models
            .llm_for(&ModelRequest {
                role: ModelRole::Chat,
                selection: ModelSelection::Chat {
                    choice,
                    request_override: request_override.cloned(),
                },
                requirements,
                work: title,
                conversation_id: Some(conversation_id.to_owned()),
            })
            .await
    }

    async fn learning_llm(&self, requirements: ModelRequirements) -> Result<PinnedModel> {
        self.role_models
            .llm_for(&ModelRequest::for_role(ModelRole::Learning, requirements))
            .await
    }

    async fn default_chat_llm(&self) -> Result<Arc<dyn LLMPort>> {
        Ok(self
            .role_models
            .llm_for(&ModelRequest::default_chat())
            .await?
            .llm)
    }

    async fn get_or_load_router_llm(&self) -> Result<Arc<dyn LLMPort>> {
        self.role_models.router_llm().await
    }

    async fn get_or_load_utility_llm(&self) -> Result<Option<Arc<dyn LLMPort>>> {
        self.role_models.utility_llm().await
    }

    async fn unprompted_llm(&self) -> Result<Option<Arc<dyn LLMPort>>> {
        self.role_models.unprompted_llm().await
    }

    fn utility_llm_loader(&self) -> OptionalLlmLoader {
        let models = self.role_models.clone();
        Arc::new(move || {
            let models = models.clone();
            Box::pin(async move { models.utility_llm().await })
        })
    }

    async fn get_or_load_embedding(&self) -> Result<Arc<dyn EmbeddingPort>> {
        self.active_embedding.get_or_load().await
    }
}

/// Narrow adapter for [`ChatDocumentStores`]: holds only the 3 document/chunk ports.
#[derive(Clone)]
pub(crate) struct DesktopChatDocumentStores {
    document_scope: Arc<dyn DocumentScopePort>,
    document_repository: Arc<dyn DocumentRepository>,
    chunk_repository: Arc<dyn ChunkRepositoryPort>,
}

impl ChatDocumentStores for DesktopChatDocumentStores {
    fn document_scope(&self) -> Arc<dyn DocumentScopePort> {
        Arc::clone(&self.document_scope)
    }

    fn document_repository(&self) -> Arc<dyn DocumentRepository> {
        Arc::clone(&self.document_repository)
    }

    fn chunk_repository(&self) -> Arc<dyn ChunkRepositoryPort> {
        Arc::clone(&self.chunk_repository)
    }
}

/// Narrow adapter for [`ChatConversationStores`]: holds only the conversation
/// database and persistence/memory ports.
#[derive(Clone)]
pub(crate) struct DesktopChatConversationStores {
    database: Database,
    conversation_service: Arc<dyn ConversationServiceTrait>,
    conversation_history: Arc<dyn ConversationHistoryPort>,
    conversation_context: Arc<dyn ConversationContextPort>,
    conversation_memory: Arc<dyn ConversationMemoryPort>,
}

impl ChatConversationStores for DesktopChatConversationStores {
    fn conversation_service(&self) -> Arc<dyn ConversationServiceTrait> {
        Arc::clone(&self.conversation_service)
    }

    fn conversation_history(&self) -> Arc<dyn ConversationHistoryPort> {
        Arc::clone(&self.conversation_history)
    }

    fn conversation_context(&self) -> Arc<dyn ConversationContextPort> {
        Arc::clone(&self.conversation_context)
    }

    fn chat_records(&self) -> Arc<dyn ChatRecords> {
        Arc::new(ConversationRepository::new(self.database.clone()))
    }

    fn conversation_memory(&self) -> Arc<dyn ConversationMemoryPort> {
        Arc::clone(&self.conversation_memory)
    }

    /// Every fork, tangent and continuation goes through here, so a copy of a
    /// course tangent keeps its registration with Learning.
    fn conversation_branches(&self) -> Arc<dyn ConversationBranches> {
        Arc::new(BranchRepository::new(
            self.database.clone(),
            LearningRepository::tangent_copies(),
        ))
    }

    fn chat_starter_cache(&self) -> Arc<dyn ChatStarterCache> {
        Arc::new(
            sourcework_chat::conversation::starters_repository::ChatStarterCacheRepository::new(
                self.database.clone(),
            ),
        )
    }
}

/// Narrow adapter for [`ChatTurnMediaAndState`]: holds only turn-level media,
/// snapshot, hub trigger, and in-flight coordination handles.
#[derive(Clone)]
pub(crate) struct DesktopChatTurnMediaAndState {
    web_page_snapshots: Arc<WebPageSnapshotService>,
    hub_spoke_trigger: Arc<dyn HubSpokeTriggerPort>,
    chat_images: Arc<dyn ChatImagesPort>,
    compaction_slots: Arc<CompactionSlots>,
    handoffs_in_flight: Arc<HandoffsInFlight>,
    kept_names: Arc<KeptNames>,
}

#[async_trait]
impl ChatTurnMediaAndState for DesktopChatTurnMediaAndState {
    async fn ensure_page_snapshot(&self, conversation_id: &str, url: &str) {
        if let Err(error) = self
            .web_page_snapshots
            .ensure_queued(conversation_id, url, false)
            .await
        {
            warn!(%error, url, "Could not queue a frozen copy of a cited page");
        }
    }

    fn hub_spoke_trigger(&self) -> Arc<dyn HubSpokeTriggerPort> {
        Arc::clone(&self.hub_spoke_trigger)
    }

    fn chat_images(&self) -> Arc<dyn ChatImagesPort> {
        Arc::clone(&self.chat_images)
    }

    fn compaction_slots(&self) -> Arc<CompactionSlots> {
        Arc::clone(&self.compaction_slots)
    }

    fn handoffs_in_flight(&self) -> Arc<HandoffsInFlight> {
        Arc::clone(&self.handoffs_in_flight)
    }

    fn kept_names(&self) -> Arc<KeptNames> {
        Arc::clone(&self.kept_names)
    }
}

/// Request context passed to each ordered [`TurnSourceResolver`].
pub(crate) struct TurnSourceRequest<'a> {
    pub(crate) conversation_id: &'a str,
    pub(crate) focus: &'a TurnFocus,
    pub(crate) names: Arc<TurnNames>,
}

/// Outcome of a single [`TurnSourceResolver`] step.
pub(crate) enum TurnSourceResolution {
    /// This resolver did not claim the conversation; keep walking with the
    /// current source.
    Pass(Option<TurnSource>),
    /// This resolver produced or decorated a source; later resolvers may still
    /// decorate it.
    Continue(TurnSource),
    /// This resolver definitively resolved the turn; stop walking later
    /// resolvers.
    Stop(TurnSource),
}

/// Extensible resolver for turn-local chat surfaces (Explorer folder, Git
/// Review, Learning course, etc.). Resolvers run in registration order so new
/// surfaces plug in without modifying the chat runtime dispatcher (OCP).
#[async_trait]
pub(crate) trait TurnSourceResolver: Send + Sync {
    async fn resolve(
        &self,
        request: &TurnSourceRequest<'_>,
        current: Option<TurnSource>,
    ) -> Result<TurnSourceResolution>;
}

/// Resolves an Explorer folder turn (or a code-tangent anchored folder turn).
struct FolderTurnResolver {
    database: Database,
    folder_index: Option<Arc<FolderIndexManager>>,
}

#[async_trait]
impl TurnSourceResolver for FolderTurnResolver {
    async fn resolve(
        &self,
        request: &TurnSourceRequest<'_>,
        current: Option<TurnSource>,
    ) -> Result<TurnSourceResolution> {
        // A tangent on code is about the lines it was asked on, whatever file
        // Explorer has open now, so its own focus replaces the screen's.
        let anchored = ConversationRepository::new(self.database.clone())
            .code_tangent_focus(request.conversation_id)
            .await?;
        let folder = FolderTurn::resolve(
            &self.database,
            self.folder_index.as_deref(),
            request.conversation_id,
            anchored.as_ref().or(request.focus.explorer.as_ref()),
            Arc::clone(&request.names),
        )
        .await?;
        match folder {
            Some(folder) => Ok(TurnSourceResolution::Continue(
                Arc::new(folder) as TurnSource
            )),
            None => Ok(TurnSourceResolution::Pass(current)),
        }
    }
}

/// Resolves a Git Review turn, decorating any resolved folder turn when both
/// apply.
struct ReviewTurnResolver {
    git_review: Arc<GitReviewService>,
}

#[async_trait]
impl TurnSourceResolver for ReviewTurnResolver {
    async fn resolve(
        &self,
        request: &TurnSourceRequest<'_>,
        current: Option<TurnSource>,
    ) -> Result<TurnSourceResolution> {
        // A conversation bound to a review reads the review beside its folder:
        // the review's turn decorates the folder's. A review whose folder has
        // gone, or that was deleted, gives no review turn, and the conversation
        // runs as the folder's thread or a plain chat.
        let review = ReviewTurn::resolve(
            &self.git_review,
            request.conversation_id,
            request.focus.git_review.as_ref(),
            Arc::clone(&request.names),
            current.clone(),
        )
        .await?;
        if let Some(review) = review {
            return Ok(TurnSourceResolution::Stop(Arc::new(review)));
        }
        if let Some(folder) = current {
            return Ok(TurnSourceResolution::Stop(folder));
        }
        Ok(TurnSourceResolution::Pass(None))
    }
}

/// Resolves a Learning course tutor turn when no earlier surface claimed the
/// conversation. Holds only the database, optional course indexes, and vault
/// writer — never a `Container`.
struct CourseTurnResolver {
    database: Database,
    course_indexes: Option<Arc<CourseIndexes>>,
    vault_writer: VaultWriterHandle,
}

#[async_trait]
impl TurnSourceResolver for CourseTurnResolver {
    async fn resolve(
        &self,
        request: &TurnSourceRequest<'_>,
        current: Option<TurnSource>,
    ) -> Result<TurnSourceResolution> {
        let vault_writer = self.vault_writer.clone();
        let course = CourseTurn::resolve(
            &self.database,
            self.course_indexes.clone(),
            request.conversation_id,
            Arc::new(move || spawn_sync_workspace_note(&vault_writer)),
            Arc::clone(&request.names),
        )
        .await?;
        match course {
            Some(turn) => Ok(TurnSourceResolution::Stop(Arc::new(turn) as TurnSource)),
            None => Ok(TurnSourceResolution::Pass(current)),
        }
    }
}

/// Narrow adapter for [`ChatTurnSourcePort`]: holds only the ordered list of
/// registered [`TurnSourceResolver`]s.
#[derive(Clone)]
pub(crate) struct DesktopChatTurnSource {
    resolvers: Vec<Arc<dyn TurnSourceResolver>>,
}

#[async_trait]
impl ChatTurnSourcePort for DesktopChatTurnSource {
    async fn turn_source(
        &self,
        conversation_id: &str,
        focus: &TurnFocus,
        names: Arc<TurnNames>,
    ) -> Result<Option<TurnSource>> {
        let request = TurnSourceRequest {
            conversation_id,
            focus,
            names,
        };
        let mut current: Option<TurnSource> = None;
        for resolver in &self.resolvers {
            match resolver.resolve(&request, current).await? {
                TurnSourceResolution::Pass(next) => current = next,
                TurnSourceResolution::Continue(source) => current = Some(source),
                TurnSourceResolution::Stop(source) => return Ok(Some(source)),
            }
        }
        Ok(current)
    }
}

/// The function registry and executor as one tool surface.
struct RegisteredTools {
    registry: Arc<dyn FunctionRegistryTrait>,
    executor: Arc<dyn FunctionExecutorTrait>,
}

#[async_trait]
impl ChatTools for RegisteredTools {
    fn list_tools(&self) -> Vec<ToolDefinition> {
        let mut tools = self.registry.list_tools();
        match sourcework_chat::function_calling::registry::turn_local_tool_definitions() {
            Ok(turn_local) => tools.extend(turn_local),
            Err(error) => {
                tracing::error!(%error, "Chat runs without its attachment and picture tools");
            }
        }
        tools
    }

    async fn execute(&self, call: FunctionCall) -> Result<FunctionResult> {
        self.executor.execute(call).await
    }

    fn record_call(&self, name: &str) {
        self.registry.record_call(name);
    }
}

/// The web service as the reader of pages a chat asks for.
struct WebPages(Arc<WebService>);

#[async_trait]
impl PageReader for WebPages {
    async fn read_page(&self, url: &str) -> Result<FetchUrlContentOutput> {
        self.0.read_page(url).await.map(|read| read.output)
    }
}

/// Narrow summary-search loader holding only the handles required by
/// [`build_summary_search`].
#[derive(Clone)]
struct SummarySearchDeps {
    database: Database,
    settings_repo: Arc<dyn SettingsRepositoryPort>,
    summary_tier: Arc<SummaryTier>,
    data_dir: PathBuf,
    active_embedding: ActiveEmbedding,
}

/// Narrow adapter for [`ChatRetrieval`]: holds only tool, search, web-reader,
/// summary-search, and planner-health handles.
#[derive(Clone)]
pub(crate) struct DesktopChatRetrieval {
    function_registry: Arc<dyn FunctionRegistryTrait>,
    function_executor: Arc<dyn FunctionExecutorTrait>,
    hybrid_search: Arc<dyn HybridSearchTrait>,
    web_service: Arc<WebService>,
    planner_health: Arc<PlannerHealth>,
    summaries: SummarySearchDeps,
}

#[async_trait]
impl ChatRetrieval for DesktopChatRetrieval {
    fn tools(&self) -> Arc<dyn ChatTools> {
        Arc::new(RegisteredTools {
            registry: Arc::clone(&self.function_registry),
            executor: Arc::clone(&self.function_executor),
        })
    }

    fn library_search(&self) -> Arc<dyn HybridSearchTrait> {
        Arc::clone(&self.hybrid_search)
    }

    fn page_reader(&self) -> Arc<dyn PageReader> {
        Arc::new(WebPages(Arc::clone(&self.web_service)))
    }

    async fn summary_search(&self) -> Option<Arc<dyn SummarySearchPort>> {
        let repository = Arc::new(SqliteSummaryRepository::new(
            self.summaries.database.clone(),
        ));
        let active_embedding = self.summaries.active_embedding.clone();
        build_summary_search(
            self.summaries.settings_repo.as_ref(),
            repository,
            self.summaries.summary_tier.as_ref(),
            &self.summaries.data_dir,
            || async move { active_embedding.get_or_load().await },
        )
        .await
        .map(|search| search as Arc<dyn SummarySearchPort>)
    }

    fn planner_health(&self) -> Arc<PlannerHealth> {
        Arc::clone(&self.planner_health)
    }

    fn query_interpreter(
        &self,
        llm: Arc<dyn LLMPort>,
        cancel: tokio_util::sync::CancellationToken,
    ) -> Arc<dyn QueryInterpreter> {
        Arc::new(crate::features::search::hyde::HyDEService::new(llm).with_cancellation(cancel))
    }
}

/// Narrow policy handles for [`ChatPolicy`] (settings, validation, creation,
/// and conversation deletion).
#[derive(Clone)]
pub(crate) struct DesktopChatPolicy {
    get_settings: Arc<GetSettingsUseCase>,
    security_context: Arc<SecurityContext>,
    create_conversation: Arc<CreateConversationUseCase>,
    thread_deleter: ChatThreadDeleter,
}

impl DesktopChatPolicy {
    async fn settings(&self) -> Result<SettingsDto> {
        self.get_settings.execute().await
    }

    fn validate_message(&self, message: &str) -> Result<String> {
        self.security_context
            .input_validator()
            .validate_chat_message(message)
    }

    async fn create_conversation(
        &self,
        request: crate::features::conversation::dto::CreateConversationRequestDto,
    ) -> Result<crate::features::conversation::dto::CreateConversationResponseDto> {
        self.create_conversation.execute(request).await
    }

    async fn delete_conversation(&self, conversation_id: &str) -> Result<()> {
        self.thread_deleter
            .delete_conversation(conversation_id)
            .await
    }
}

/// Narrow adapter for [`ChatJobs`]: holds only jobs, research waiters, and
/// background task scope.
#[derive(Clone)]
pub(crate) struct DesktopChatJobs {
    jobs: Arc<JobRuntime>,
    research_waiters: Arc<ResearchWaiters>,
    background: Arc<BackgroundTasks>,
}

impl ChatJobs for DesktopChatJobs {
    fn jobs(&self) -> Arc<JobRuntime> {
        Arc::clone(&self.jobs)
    }

    fn research_waiters(&self) -> Arc<ResearchWaiters> {
        Arc::clone(&self.research_waiters)
    }

    fn background(&self) -> Arc<BackgroundTasks> {
        Arc::clone(&self.background)
    }
}

/// Narrow adapter for [`ChatCancellation`]: holds only the turn-cancellation
/// registry.
#[derive(Clone)]
pub(crate) struct DesktopChatCancellation {
    turn_cancellation: Arc<TurnCancellationRegistry>,
}

impl ChatCancellation for DesktopChatCancellation {
    fn turn_cancellation(&self) -> Arc<TurnCancellationRegistry> {
        Arc::clone(&self.turn_cancellation)
    }
}

/// Composite chat runtime built from the narrow desktop adapters above.
///
/// Retains **no** reference to [`Container`]; every trait implementation
/// delegates directly to its dedicated narrow adapter.
#[derive(Clone)]
pub struct DesktopChatRuntime {
    models: DesktopChatModels,
    documents: DesktopChatDocumentStores,
    conversations: DesktopChatConversationStores,
    media_and_state: DesktopChatTurnMediaAndState,
    turn_source: DesktopChatTurnSource,
    retrieval: DesktopChatRetrieval,
    policy: DesktopChatPolicy,
    jobs: DesktopChatJobs,
    cancellation: DesktopChatCancellation,
    synthesis_entries: SqliteSynthesisEntries,
}

#[async_trait]
impl ChatModels for DesktopChatRuntime {
    async fn chat_llm_for(
        &self,
        conversation_id: &str,
        request_override: Option<&ModelRef>,
        requirements: ModelRequirements,
    ) -> Result<PinnedModel> {
        self.models
            .chat_llm_for(conversation_id, request_override, requirements)
            .await
    }

    async fn learning_llm(&self, requirements: ModelRequirements) -> Result<PinnedModel> {
        self.models.learning_llm(requirements).await
    }

    async fn default_chat_llm(&self) -> Result<Arc<dyn LLMPort>> {
        self.models.default_chat_llm().await
    }

    async fn get_or_load_router_llm(&self) -> Result<Arc<dyn LLMPort>> {
        self.models.get_or_load_router_llm().await
    }

    async fn get_or_load_utility_llm(&self) -> Result<Option<Arc<dyn LLMPort>>> {
        self.models.get_or_load_utility_llm().await
    }

    async fn unprompted_llm(&self) -> Result<Option<Arc<dyn LLMPort>>> {
        self.models.unprompted_llm().await
    }

    fn utility_llm_loader(&self) -> OptionalLlmLoader {
        self.models.utility_llm_loader()
    }

    async fn get_or_load_embedding(&self) -> Result<Arc<dyn EmbeddingPort>> {
        self.models.get_or_load_embedding().await
    }
}

impl ChatDocumentStores for DesktopChatRuntime {
    fn document_scope(&self) -> Arc<dyn DocumentScopePort> {
        self.documents.document_scope()
    }

    fn document_repository(&self) -> Arc<dyn DocumentRepository> {
        self.documents.document_repository()
    }

    fn chunk_repository(&self) -> Arc<dyn ChunkRepositoryPort> {
        self.documents.chunk_repository()
    }
}

impl ChatConversationStores for DesktopChatRuntime {
    fn conversation_service(&self) -> Arc<dyn ConversationServiceTrait> {
        self.conversations.conversation_service()
    }

    fn conversation_history(&self) -> Arc<dyn ConversationHistoryPort> {
        self.conversations.conversation_history()
    }

    fn conversation_context(&self) -> Arc<dyn ConversationContextPort> {
        self.conversations.conversation_context()
    }

    fn chat_records(&self) -> Arc<dyn ChatRecords> {
        self.conversations.chat_records()
    }

    fn conversation_memory(&self) -> Arc<dyn ConversationMemoryPort> {
        self.conversations.conversation_memory()
    }

    fn conversation_branches(&self) -> Arc<dyn ConversationBranches> {
        self.conversations.conversation_branches()
    }

    fn chat_starter_cache(&self) -> Arc<dyn ChatStarterCache> {
        self.conversations.chat_starter_cache()
    }
}

#[async_trait]
impl ChatTurnMediaAndState for DesktopChatRuntime {
    async fn ensure_page_snapshot(&self, conversation_id: &str, url: &str) {
        self.media_and_state
            .ensure_page_snapshot(conversation_id, url)
            .await;
    }

    fn hub_spoke_trigger(&self) -> Arc<dyn HubSpokeTriggerPort> {
        self.media_and_state.hub_spoke_trigger()
    }

    fn chat_images(&self) -> Arc<dyn ChatImagesPort> {
        self.media_and_state.chat_images()
    }

    fn compaction_slots(&self) -> Arc<CompactionSlots> {
        self.media_and_state.compaction_slots()
    }

    fn handoffs_in_flight(&self) -> Arc<HandoffsInFlight> {
        self.media_and_state.handoffs_in_flight()
    }

    fn kept_names(&self) -> Arc<KeptNames> {
        self.media_and_state.kept_names()
    }
}

#[async_trait]
impl ChatTurnSourcePort for DesktopChatRuntime {
    async fn turn_source(
        &self,
        conversation_id: &str,
        focus: &TurnFocus,
        names: Arc<TurnNames>,
    ) -> Result<Option<TurnSource>> {
        self.turn_source
            .turn_source(conversation_id, focus, names)
            .await
    }
}

#[async_trait]
impl ChatRetrieval for DesktopChatRuntime {
    fn tools(&self) -> Arc<dyn ChatTools> {
        self.retrieval.tools()
    }

    fn library_search(&self) -> Arc<dyn HybridSearchTrait> {
        self.retrieval.library_search()
    }

    fn page_reader(&self) -> Arc<dyn PageReader> {
        self.retrieval.page_reader()
    }

    async fn summary_search(&self) -> Option<Arc<dyn SummarySearchPort>> {
        self.retrieval.summary_search().await
    }

    fn planner_health(&self) -> Arc<PlannerHealth> {
        self.retrieval.planner_health()
    }

    fn query_interpreter(
        &self,
        llm: Arc<dyn LLMPort>,
        cancel: tokio_util::sync::CancellationToken,
    ) -> Arc<dyn QueryInterpreter> {
        self.retrieval.query_interpreter(llm, cancel)
    }
}

#[async_trait]
impl ChatPolicy for DesktopChatRuntime {
    async fn settings(&self) -> Result<SettingsDto> {
        self.policy.settings().await
    }

    async fn validate_message(&self, message: &str) -> Result<String> {
        self.policy.validate_message(message)
    }

    async fn create_conversation(
        &self,
        request: crate::features::conversation::dto::CreateConversationRequestDto,
    ) -> Result<crate::features::conversation::dto::CreateConversationResponseDto> {
        self.policy.create_conversation(request).await
    }

    async fn compact_for_turn(
        &self,
        id: &str,
        llm: Arc<dyn LLMPort>,
        cancel: tokio_util::sync::CancellationToken,
    ) -> Result<()> {
        crate::features::conversation::compaction::compact_for_turn(self, id, llm, cancel).await
    }

    fn consolidate_after_turn(
        &self,
        id: String,
        summary_refold: Option<sourcework_core::domain::conversation::memory::SummaryRefold>,
    ) {
        crate::features::conversation::compaction::consolidate_after_turn(
            self.share(),
            id,
            summary_refold,
        );
    }

    async fn delete_conversation(&self, conversation_id: &str) -> Result<()> {
        self.policy.delete_conversation(conversation_id).await
    }
}

impl ChatJobs for DesktopChatRuntime {
    fn jobs(&self) -> Arc<JobRuntime> {
        self.jobs.jobs()
    }

    fn research_waiters(&self) -> Arc<ResearchWaiters> {
        self.jobs.research_waiters()
    }

    fn background(&self) -> Arc<BackgroundTasks> {
        self.jobs.background()
    }
}

impl ChatCancellation for DesktopChatRuntime {
    fn turn_cancellation(&self) -> Arc<TurnCancellationRegistry> {
        self.cancellation.turn_cancellation()
    }
}

#[async_trait]
impl SynthesisEntries for DesktopChatRuntime {
    async fn references_created_since(
        &self,
        cutoff: &str,
    ) -> Result<Vec<sourcework_core::application::contracts::references::PassageReferenceRecord>>
    {
        self.synthesis_entries
            .references_created_since(cutoff)
            .await
    }

    async fn notes_in_range(
        &self,
        start_date: &str,
        end_date: &str,
    ) -> Result<Vec<StoredJournalPage>> {
        self.synthesis_entries
            .notes_in_range(start_date, end_date)
            .await
    }

    async fn hydrate_note(
        &self,
        page: StoredJournalPage,
    ) -> Result<sourcework_core::application::contracts::notes::WorkspaceNoteDto> {
        self.synthesis_entries.hydrate_note(page).await
    }
}

impl ChatRuntime for DesktopChatRuntime {
    fn share(&self) -> Arc<dyn ChatRuntime> {
        Arc::new(self.clone())
    }
}

impl Container {
    /// Narrow [`ChatModels`] adapter holding only database, role models, and
    /// active embedding handle.
    pub(crate) fn chat_models(&self) -> DesktopChatModels {
        DesktopChatModels {
            database: self.database().clone(),
            role_models: self.role_models(),
            active_embedding: self.active_embedding(),
        }
    }

    /// Assemble the narrow [`DesktopChatRuntime`] from the container's
    /// individual domain/service handles (retaining no [`Container`] clone).
    pub fn chat_runtime(&self) -> Arc<DesktopChatRuntime> {
        let active_embedding = self.active_embedding();
        let resolvers: Vec<Arc<dyn TurnSourceResolver>> = vec![
            Arc::new(FolderTurnResolver {
                database: self.database().clone(),
                folder_index: self.folder_index().cloned(),
            }),
            Arc::new(ReviewTurnResolver {
                git_review: Arc::clone(self.git_review()),
            }),
            Arc::new(CourseTurnResolver {
                database: self.database().clone(),
                course_indexes: self.course_indexes().cloned(),
                vault_writer: self.vault_writer().clone(),
            }),
        ];

        Arc::new(DesktopChatRuntime {
            models: DesktopChatModels {
                database: self.database().clone(),
                role_models: self.role_models(),
                active_embedding: active_embedding.clone(),
            },
            documents: DesktopChatDocumentStores {
                document_scope: self.document_scope(),
                document_repository: self.document_repository(),
                chunk_repository: self.chunk_repository(),
            },
            conversations: DesktopChatConversationStores {
                database: self.database().clone(),
                conversation_service: self.conversation_service(),
                conversation_history: self.conversation_history(),
                conversation_context: self.conversation_context(),
                conversation_memory: self.conversation_memory(),
            },
            media_and_state: DesktopChatTurnMediaAndState {
                web_page_snapshots: self.web_page_snapshots(),
                hub_spoke_trigger: self.hub_spoke_trigger(),
                chat_images: self.chat_images(),
                compaction_slots: self.compaction_slots(),
                handoffs_in_flight: self.handoffs_in_flight(),
                kept_names: self.kept_names(),
            },
            turn_source: DesktopChatTurnSource { resolvers },
            retrieval: DesktopChatRetrieval {
                function_registry: Arc::clone(self.function_registry()),
                function_executor: Arc::clone(self.function_executor()),
                hybrid_search: self.hybrid_search_use_case(),
                web_service: self.web_service(),
                planner_health: Arc::clone(self.ai.planner_health()),
                summaries: SummarySearchDeps {
                    database: self.database().clone(),
                    settings_repo: Arc::clone(self.settings_repository()),
                    summary_tier: Arc::clone(self.summary_tier()),
                    data_dir: self.core.data_dir().to_path_buf(),
                    active_embedding,
                },
            },
            policy: DesktopChatPolicy {
                get_settings: self.get_settings_use_case(),
                security_context: Arc::clone(self.security_context()),
                create_conversation: self.create_conversation_use_case(),
                thread_deleter: self.thread_deleter(),
            },
            jobs: DesktopChatJobs {
                jobs: Arc::clone(self.jobs()),
                research_waiters: Arc::clone(&self.runtime().research_waiters),
                background: Arc::clone(self.core.background()),
            },
            cancellation: DesktopChatCancellation {
                turn_cancellation: Arc::clone(&self.runtime().turn_cancellation),
            },
            synthesis_entries: self.synthesis_entries(),
        })
    }
}

#[cfg(test)]
mod branch_tests;
