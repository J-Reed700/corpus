//! Validates tool-call arguments against their JSON Schema and dispatches
//! them to registered [`ToolHandler`] plugins (OCP).

mod custom_tools;
mod dispatch;
mod document_tools;
mod search_tools;
mod web_tools;

use crate::function_calling::{FunctionExecutorTrait, FunctionRegistryTrait, ToolHandler};
use async_trait::async_trait;
use jsonschema::JSONSchema;
use reqwest::Client;
use sourcework_core::application::contracts::settings::CustomToolSettingsDto;
use sourcework_core::application::contracts::tools::builtin;
use sourcework_core::application::contracts::tools::{
    DocumentEvidence, DocumentResult, FunctionCall, FunctionResult, ToolDefinition,
};
use sourcework_core::application::ports::hybrid_search::HybridSearchTrait;
use sourcework_core::application::ports::{
    BM25SearchTrait, ChunkRepositoryPort, DocumentRepository, EmbeddingPort,
    FavoritesRepositoryPort, FileStoragePort, RecentDocumentsRepositoryPort, SearchServiceTrait,
    TagServiceTrait, WebServiceTrait,
};
use sourcework_core::shared::error::{AppError, Result};
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::RwLock;
use tracing::{error, info};

const WIKIPEDIA_USER_AGENT: &str = concat!(env!("CARGO_PKG_NAME"), "/", env!("CARGO_PKG_VERSION"));

/// Shared backend services consumed by built-in [`ToolHandler`] plugins and
/// custom query tools.
pub(super) struct ExecutorBackend {
    /// Embedding service for semantic search
    pub(super) embedding_service: Arc<dyn EmbeddingPort>,

    /// Search service for semantic/vector search
    pub(super) search_service: Arc<dyn SearchServiceTrait>,

    /// BM25 search service for keyword search
    pub(super) bm25_service: Arc<dyn BM25SearchTrait>,

    /// The library search orchestrator chat runs, for hybrid searches
    pub(super) hybrid_search: Arc<dyn HybridSearchTrait>,

    /// Document repository for document operations (DDD ports)
    pub(super) document_repository: Arc<dyn DocumentRepository>,

    /// Chunk repository for chunk counts
    pub(super) chunk_repository: Arc<dyn ChunkRepositoryPort>,

    /// Tag service for document tags
    pub(super) tag_service: Arc<dyn TagServiceTrait>,

    /// Favorites repository for favorite status
    pub(super) favorites_repository: Arc<dyn FavoritesRepositoryPort>,

    /// Recent documents repository for recent filters
    pub(super) recent_documents_repository: Arc<dyn RecentDocumentsRepositoryPort>,

    /// File storage for document content and metadata
    pub(super) file_storage: Arc<dyn FileStoragePort>,

    /// Web service for search and URL fetching.
    pub(super) web_service: Arc<dyn WebServiceTrait>,

    /// The public-web client the Wikipedia tools read with.
    pub(super) http_client: Client,

    /// The client a custom tool's endpoint is called with.
    pub(super) custom_tool_client: Client,
}

macro_rules! define_builtin_tool_handler {
    ($struct_name:ident, $tool_const:expr, $method:ident) => {
        struct $struct_name {
            definition: ToolDefinition,
            backend: Arc<ExecutorBackend>,
        }

        #[async_trait]
        impl ToolHandler for $struct_name {
            fn definition(&self) -> ToolDefinition {
                self.definition.clone()
            }

            fn normalize_arguments(&self, arguments: &serde_json::Value) -> serde_json::Value {
                FunctionExecutor::normalize_tool_arguments($tool_const, arguments)
            }

            async fn execute(&self, arguments: &serde_json::Value) -> Result<FunctionResult> {
                self.backend.$method(arguments).await
            }
        }
    };
}

define_builtin_tool_handler!(
    SemanticSearchTool,
    builtin::SEMANTIC_SEARCH,
    handle_semantic_search
);
define_builtin_tool_handler!(GetDocumentTool, builtin::GET_DOCUMENT, handle_get_document);
define_builtin_tool_handler!(
    ListDocumentsTool,
    builtin::LIST_DOCUMENTS,
    handle_list_documents
);
define_builtin_tool_handler!(WebSearchTool, builtin::WEB_SEARCH, handle_web_search);
define_builtin_tool_handler!(FetchUrlTool, builtin::FETCH_URL_CONTENT, handle_fetch_url);
define_builtin_tool_handler!(FindSourcesTool, builtin::FIND_SOURCES, handle_find_sources);
define_builtin_tool_handler!(FollowLinksTool, builtin::FOLLOW_LINKS, handle_follow_links);
define_builtin_tool_handler!(WikiSearchTool, builtin::WIKI_SEARCH, handle_wiki_search);
define_builtin_tool_handler!(WikiSummaryTool, builtin::WIKI_SUMMARY, handle_wiki_summary);

fn builtin_handlers(backend: &Arc<ExecutorBackend>) -> HashMap<String, Arc<dyn ToolHandler>> {
    let mut handlers: HashMap<String, Arc<dyn ToolHandler>> = HashMap::new();
    let definitions: HashMap<String, ToolDefinition> =
        match crate::function_calling::registry::executor_tool_definitions() {
            Ok(defs) => defs.into_iter().map(|d| (d.name.clone(), d)).collect(),
            Err(error) => {
                error!(%error, "Failed to build built-in executor tool definitions");
                return handlers;
            }
        };

    let mut insert = |name: &str, handler: Arc<dyn ToolHandler>| {
        handlers.insert(name.to_string(), handler);
    };

    if let Some(definition) = definitions.get(builtin::SEMANTIC_SEARCH).cloned() {
        insert(
            builtin::SEMANTIC_SEARCH,
            Arc::new(SemanticSearchTool {
                definition,
                backend: Arc::clone(backend),
            }),
        );
    }
    if let Some(definition) = definitions.get(builtin::GET_DOCUMENT).cloned() {
        insert(
            builtin::GET_DOCUMENT,
            Arc::new(GetDocumentTool {
                definition,
                backend: Arc::clone(backend),
            }),
        );
    }
    if let Some(definition) = definitions.get(builtin::LIST_DOCUMENTS).cloned() {
        insert(
            builtin::LIST_DOCUMENTS,
            Arc::new(ListDocumentsTool {
                definition,
                backend: Arc::clone(backend),
            }),
        );
    }
    if let Some(definition) = definitions.get(builtin::WEB_SEARCH).cloned() {
        insert(
            builtin::WEB_SEARCH,
            Arc::new(WebSearchTool {
                definition,
                backend: Arc::clone(backend),
            }),
        );
    }
    if let Some(definition) = definitions.get(builtin::FETCH_URL_CONTENT).cloned() {
        insert(
            builtin::FETCH_URL_CONTENT,
            Arc::new(FetchUrlTool {
                definition,
                backend: Arc::clone(backend),
            }),
        );
    }
    if let Some(definition) = definitions.get(builtin::FIND_SOURCES).cloned() {
        insert(
            builtin::FIND_SOURCES,
            Arc::new(FindSourcesTool {
                definition,
                backend: Arc::clone(backend),
            }),
        );
    }
    if let Some(definition) = definitions.get(builtin::FOLLOW_LINKS).cloned() {
        insert(
            builtin::FOLLOW_LINKS,
            Arc::new(FollowLinksTool {
                definition,
                backend: Arc::clone(backend),
            }),
        );
    }
    if let Some(definition) = definitions.get(builtin::WIKI_SEARCH).cloned() {
        insert(
            builtin::WIKI_SEARCH,
            Arc::new(WikiSearchTool {
                definition,
                backend: Arc::clone(backend),
            }),
        );
    }
    if let Some(definition) = definitions.get(builtin::WIKI_SUMMARY).cloned() {
        insert(
            builtin::WIKI_SUMMARY,
            Arc::new(WikiSummaryTool {
                definition,
                backend: Arc::clone(backend),
            }),
        );
    }

    handlers
}

/// Function executor implementation.
///
/// Routes function calls to registered [`ToolHandler`] plugins and user-defined
/// custom query tools with JSON Schema validation and security controls.
pub struct FunctionExecutor {
    /// Function registry for schema lookup and call-count telemetry
    registry: Arc<dyn FunctionRegistryTrait>,

    /// Shared backend services for built-in and custom tool execution
    backend: Arc<ExecutorBackend>,

    /// Registered executor-level tool handlers keyed by tool name
    handlers: HashMap<String, Arc<dyn ToolHandler>>,

    /// Custom tools loaded from user settings
    custom_tools: RwLock<HashMap<String, CustomToolSettingsDto>>,
}

/// The registry, services and repositories the built-in tools run against.
pub struct FunctionExecutorServices {
    pub registry: Arc<dyn FunctionRegistryTrait>,
    pub embedding_service: Arc<dyn EmbeddingPort>,
    pub search_service: Arc<dyn SearchServiceTrait>,
    pub bm25_service: Arc<dyn BM25SearchTrait>,
    pub hybrid_search: Arc<dyn HybridSearchTrait>,
    pub document_repository: Arc<dyn DocumentRepository>,
    pub chunk_repository: Arc<dyn ChunkRepositoryPort>,
    pub tag_service: Arc<dyn TagServiceTrait>,
    pub favorites_repository: Arc<dyn FavoritesRepositoryPort>,
    pub recent_documents_repository: Arc<dyn RecentDocumentsRepositoryPort>,
    pub file_storage: Arc<dyn FileStoragePort>,
    pub web_service: Arc<dyn WebServiceTrait>,
    /// The public-web client: its redirects and the names it resolves are held
    /// to the address guard. For the Wikipedia tools.
    pub http_client: Client,
    /// The client for an endpoint the user named: it follows no redirect. For
    /// custom tools.
    pub custom_tool_client: Client,
}

/// The custom tools the executor may run: the enabled ones whose name no
/// built-in tool has. Settings refuse a built-in's name; this also covers
/// settings saved before a built-in tool took it.
fn runnable(
    custom_tools: HashMap<String, CustomToolSettingsDto>,
) -> HashMap<String, CustomToolSettingsDto> {
    custom_tools
        .into_iter()
        .filter(|(name, tool)| {
            tool.enabled
                && !builtin::is_builtin(name.trim())
                && !builtin::is_builtin(tool.name.trim())
        })
        .collect()
}

impl FunctionExecutor {
    /// The client the Wikipedia tools read with, for tests of its address guard.
    #[cfg(any(test, feature = "test-support"))]
    pub fn http_client(&self) -> &Client {
        &self.backend.http_client
    }

    /// The custom tools a call would reach, for tests of what may be one.
    #[cfg(any(test, feature = "test-support"))]
    pub fn custom_tool_names(&self) -> Vec<String> {
        self.custom_tools
            .read()
            .map(|tools| tools.keys().cloned().collect())
            .unwrap_or_default()
    }

    /// Validate custom query tool arguments.
    pub fn validate_custom_query_arguments(arguments: &serde_json::Value) -> Result<()> {
        ExecutorBackend::validate_custom_query_arguments(arguments)
    }

    /// Group raw document search hits into per-document evidence summaries.
    pub fn build_document_evidence(results: &[DocumentResult]) -> Vec<DocumentEvidence> {
        ExecutorBackend::build_document_evidence(results)
    }

    /// Execute the built-in web search handler directly.
    pub fn handle_web_search<'a>(
        &'a self,
        args: &'a serde_json::Value,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<FunctionResult>> + Send + 'a>>
    {
        self.backend.handle_web_search(args)
    }

    /// Register an additional [`ToolHandler`] plugin, syncing its definition
    /// into the registry if not already present.
    pub fn register_handler(&mut self, handler: Arc<dyn ToolHandler>) -> Result<()> {
        let definition = handler.definition();
        let name = definition.name.clone();
        if self.registry.get_tool(&name).is_none() {
            self.registry.register(definition)?;
        }
        self.handlers.insert(name, handler);
        Ok(())
    }

    /// Create a new function executor with no custom tools.
    pub fn new(services: FunctionExecutorServices) -> Self {
        Self::new_with_custom_tools(services, HashMap::new())
    }

    /// Create a function executor that also runs the user's custom tools, by name.
    pub fn new_with_custom_tools(
        services: FunctionExecutorServices,
        custom_tools: HashMap<String, CustomToolSettingsDto>,
    ) -> Self {
        let FunctionExecutorServices {
            registry,
            embedding_service,
            search_service,
            bm25_service,
            hybrid_search,
            document_repository,
            chunk_repository,
            tag_service,
            favorites_repository,
            recent_documents_repository,
            file_storage,
            web_service,
            http_client,
            custom_tool_client,
        } = services;
        let backend = Arc::new(ExecutorBackend {
            embedding_service,
            search_service,
            bm25_service,
            hybrid_search,
            document_repository,
            chunk_repository,
            tag_service,
            favorites_repository,
            recent_documents_repository,
            file_storage,
            web_service,
            http_client,
            custom_tool_client,
        });
        let handlers = builtin_handlers(&backend);
        Self {
            registry,
            backend,
            handlers,
            custom_tools: RwLock::new(runnable(custom_tools)),
        }
    }
}

#[async_trait]
impl FunctionExecutorTrait for FunctionExecutor {
    async fn execute(&self, call: FunctionCall) -> Result<FunctionResult> {
        info!(
            "Executing function call: name='{}', id='{}'",
            call.name, call.id
        );

        let is_registered = self.registry.get_tool(&call.name).is_some();
        let has_custom_handler = self
            .custom_tools
            .read()
            .ok()
            .is_some_and(|tools| tools.contains_key(call.name.as_str()));

        if !is_registered && !has_custom_handler {
            error!("Function '{}' not found in registry", call.name);
            return Ok(FunctionResult::error(
                "FUNCTION_NOT_FOUND",
                format!("Function '{}' is not registered", call.name),
            ));
        }

        let handler = self.handlers.get(call.name.as_str()).cloned();
        let normalized_arguments = match handler.as_ref() {
            Some(handler) => handler.normalize_arguments(&call.arguments),
            None => Self::normalize_tool_arguments(&call.name, &call.arguments),
        };
        let normalized_arguments = match self.registry.get_tool(&call.name) {
            Some(tool) => Self::clamp_to_declared_ranges(&tool.input_schema, normalized_arguments),
            None => normalized_arguments,
        };

        if let Err(e) = self.validate_arguments(&call.name, &normalized_arguments) {
            error!("Invalid arguments for '{}': {}", call.name, e);
            return Ok(FunctionResult::error("INVALID_ARGUMENTS", e.to_string()));
        }

        self.registry.record_call(&call.name);

        let result = if let Some(handler) = handler {
            handler.execute(&normalized_arguments).await
        } else if let Some(custom_tool) = self
            .custom_tools
            .read()
            .ok()
            .and_then(|tools| tools.get(call.name.as_str()).cloned())
        {
            self.backend
                .handle_custom_query_tool(&custom_tool, &normalized_arguments)
                .await
        } else {
            error!("No handler for function '{}'", call.name);
            return Ok(FunctionResult::error(
                "NO_HANDLER",
                format!("No handler implemented for function '{}'", call.name),
            ));
        };

        match result {
            Ok(function_result) => {
                info!("Function '{}' executed successfully", call.name);
                Ok(function_result)
            }
            Err(e) => {
                error!("Function '{}' failed: {}", call.name, e);
                Ok(FunctionResult::error("EXECUTION_ERROR", e.to_string()))
            }
        }
    }

    fn set_custom_tools(&self, custom_tools: HashMap<String, CustomToolSettingsDto>) {
        let custom_tools = runnable(custom_tools);
        if let Ok(mut guard) = self.custom_tools.write() {
            for old_name in guard.keys() {
                self.registry.unregister(old_name);
            }
            let enabled_tools: Vec<CustomToolSettingsDto> =
                custom_tools.values().cloned().collect();
            for tool in &enabled_tools {
                self.registry.unregister(&tool.name);
            }
            if let Err(e) = crate::function_calling::registry::register_custom_query_tools(
                self.registry.as_ref(),
                &enabled_tools,
            ) {
                error!("Failed to sync custom tools into function registry: {}", e);
            }
            *guard = custom_tools;
        }
    }

    fn validate_arguments(&self, function_name: &str, arguments: &serde_json::Value) -> Result<()> {
        if let Some(tool) = self.registry.get_tool(function_name) {
            // Basic validation: check that arguments is an object
            if !arguments.is_object() {
                return Err(AppError::InvalidInput(
                    "Arguments must be a JSON object".to_string(),
                ));
            }
            let retired_removed;
            let arguments = if function_name == builtin::WEB_SEARCH {
                retired_removed = Self::without_retired_providers(arguments);
                &retired_removed
            } else {
                arguments
            };

            let schema = JSONSchema::compile(&Self::without_declared_ranges(&tool.input_schema))
                .map_err(|e| {
                    AppError::InvalidInput(format!("Invalid schema for '{}': {}", function_name, e))
                })?;

            if let Err(errors) = schema.validate(arguments) {
                let message = errors
                    .into_iter()
                    .next()
                    .map(|error| error.to_string())
                    .unwrap_or_else(|| "Schema validation failed".to_string());
                return Err(AppError::InvalidInput(message));
            }

            return Ok(());
        }

        if self
            .custom_tools
            .read()
            .ok()
            .is_some_and(|tools| tools.contains_key(function_name))
        {
            return ExecutorBackend::validate_custom_query_arguments(arguments);
        }

        Err(AppError::InvalidData(format!(
            "Function '{}' not found",
            function_name
        )))
    }
}
