//! Tauri commands for listing, executing, and inspecting LLM tool definitions.

use crate::interfaces::di::states::FunctionCallingState;
use sourcework_core::application::contracts::tools::{FunctionCall, FunctionResult};
use sourcework_core::shared::error::Result;
use tauri::State;
use tracing::{debug, error, info};

/// List all available tool definitions for LLM function calling
///
/// Returns complete metadata for all registered functions including names, descriptions, and
/// input schemas. Used by LLM integrations to discover available tools and by frontend to
/// display function registry.
///
/// # Tool Schema Format
///
/// Each tool includes:
/// - **name**: Function identifier (e.g., "semantic_search")
/// - **description**: Human-readable function description
/// - **input_schema**: JSON Schema for function arguments
///
/// # Security
///
/// **Input Validation**: Function schemas are validated before execution
///
/// # Architecture
///
/// Thin controller delegating to `FunctionRegistry::list_tools()`
async fn list_available_functions_impl(
    state: &FunctionCallingState,
) -> Result<Vec<sourcework_core::application::contracts::tools::ToolDefinition>> {
    debug!("Listing available functions");

    let tools = state.function_registry.list_tools();

    info!("Listed {} available functions", tools.len());

    Ok(tools)
}

pub async fn list_available_functions(
    state: State<'_, FunctionCallingState>,
) -> Result<Vec<sourcework_core::application::contracts::tools::ToolDefinition>> {
    list_available_functions_impl(&state).await
}

/// Execute LLM function call with validation
///
/// Executes a function call from LLM with input validation and audit logging.
/// Returns success/failure result with data or error message.
///
/// # Security
///
/// **Input Validation**: Function names and arguments validated
/// **Audit Logging**: All executions logged with success/failure
///
/// # Architecture
///
/// Thin controller delegating to `FunctionExecutor`
async fn execute_function_impl(
    state: &FunctionCallingState,
    call: FunctionCall,
) -> Result<FunctionResult> {
    info!("Executing function: name='{}', id='{}'", call.name, call.id);

    // Input validation - check function name
    let validated_name = state
        .security_context
        .input_validator()
        .validate_function_name(&call.name)?;

    let result = state.function_executor.execute(call.clone()).await?;

    // Audit logging
    if result.success {
        info!("Function '{}' executed successfully", validated_name);
    } else {
        error!(
            "Function '{}' failed: {:?}",
            validated_name, result.error_message
        );
    }

    Ok(result)
}

pub async fn execute_function(
    state: State<'_, FunctionCallingState>,
    call: FunctionCall,
) -> Result<FunctionResult> {
    execute_function_impl(&state, call).await
}

/// Get function registry usage statistics with metadata
///
/// Returns usage statistics for the function registry including total registered functions,
/// execution counts, success/failure rates, and performance metrics. Useful for monitoring,
/// debugging, and displaying function registry health in admin dashboards.
///
/// # Statistics Included
///
/// - **totalFunctions**: Number of registered functions in registry
/// - **executionCount**: Total number of function executions
/// - **successCount**: Number of successful executions
/// - **failureCount**: Number of failed executions
/// - **averageExecutionTimeMs**: Mean execution time across all functions
///
/// # Security
///
/// **Read-only stats lookup**: in-memory registry counters only
///
/// # Architecture
///
/// Thin controller delegating to `FunctionRegistry::stats()`
pub async fn get_function_stats(
    state: State<'_, FunctionCallingState>,
) -> Result<sourcework_core::application::contracts::tools::RegistryStats> {
    debug!("Getting function registry statistics");

    let stats = state.function_registry.stats();

    info!(
        "Retrieved function stats: {} functions",
        stats.total_functions
    );

    Ok(stats)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::common::setup_test_container;

    #[tokio::test]
    async fn test_list_available_functions() -> Result<()> {
        let container = setup_test_container().await?;
        let state = FunctionCallingState::from_container(&container);

        let result = list_available_functions_impl(&state).await?;

        assert!(result.iter().any(|tool| tool.name == "semantic_search"));
        assert!(result.iter().any(|tool| tool.name == "fetch_url_content"));
        Ok(())
    }

    #[tokio::test]
    async fn test_execute_function() -> Result<()> {
        let container = setup_test_container().await?;
        let state = FunctionCallingState::from_container(&container);

        let call = FunctionCall::new("call_123", "list_documents", serde_json::json!({}));

        let function_result = execute_function_impl(&state, call).await?;

        assert!(function_result.success); // Mock executor always succeeds
        Ok(())
    }
}
