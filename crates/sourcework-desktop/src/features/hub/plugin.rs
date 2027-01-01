//! Memory Hub Tauri plugin (`hub`) exposing proposal review, client/grant
//! management, vault sensitivity, in-app host lifecycle, spoke sync, and
//! metadata-only audit commands.

use crate::features::hub::commands;
use crate::features::hub::commands::host_spoke::HostRestart;
use crate::features::hub::di;
use crate::features::hub::dto::{
    HubAccessMatrixPreviewDto, HubAuditPageDto, HubAuditQueryDto, HubBulkAcceptProposalsDto,
    HubClientDto, HubClientMemoryVisibilityDto, HubClientTokenResultDto,
    HubConnectionTestResultDto, HubCreateClientRequestDto, HubDocumentProvenanceDto, HubGrantDto,
    HubHostStatusDto, HubProposalDecisionDto, HubProposalPageDto, HubSaveHostConfigRequestDto,
    HubSaveSpokeConfigRequestDto, HubSensitivityImpactDto, HubSpokeStatusDto, HubStagingStatusDto,
    HubVaultsOverviewDto,
};
use crate::features::hub::repository::spoke_store::SpokeRole;
use crate::features::hub::runtime_host::HubHostController;
use crate::features::hub::uplink::EnvOrFileTokenProvider;
use crate::interfaces::di::states::HubState;
use sourcework_core::shared::error::AppError;
use sourcework_core::shared::ipc::ApiError;
use tauri::{
    plugin::{Builder, TauriPlugin},
    AppHandle, Runtime, State,
};
use tauri_plugin_dialog::DialogExt;

#[tauri::command]
#[specta::specta]
pub async fn hub_list_proposals(
    state: Option<String>,
    limit: Option<u32>,
    cursor: Option<String>,
    hub: State<'_, HubState>,
) -> Result<HubProposalPageDto, ApiError> {
    commands::hub_list_proposals_impl(&hub.database, state, limit, cursor)
        .await
        .map_err(ApiError::from)
}

#[tauri::command]
#[specta::specta]
pub async fn hub_pending_proposal_count(hub: State<'_, HubState>) -> Result<u32, ApiError> {
    commands::hub_pending_proposal_count_impl(&hub.database)
        .await
        .map_err(ApiError::from)
}

#[tauri::command]
#[specta::specta]
pub async fn hub_accept_proposal(
    proposal_id: String,
    hub: State<'_, HubState>,
) -> Result<HubProposalDecisionDto, ApiError> {
    let decision = commands::hub_accept_proposal_impl(&hub.database, proposal_id)
        .await
        .map_err(ApiError::from)?;
    if !decision.already_decided {
        if let Some(memory_id) = decision.memory_id.as_deref() {
            hub.index_saved_memory(memory_id).await;
        }
    }
    Ok(decision)
}

#[tauri::command]
#[specta::specta]
pub async fn hub_reject_proposal(
    proposal_id: String,
    hub: State<'_, HubState>,
) -> Result<HubProposalDecisionDto, ApiError> {
    commands::hub_reject_proposal_impl(&hub.database, proposal_id)
        .await
        .map_err(ApiError::from)
}

#[tauri::command]
#[specta::specta]
pub async fn hub_accept_owner_proposals(
    hub: State<'_, HubState>,
) -> Result<HubBulkAcceptProposalsDto, ApiError> {
    let (result, accepted_memory_ids) =
        commands::hub_accept_owner_proposals_with_ids(&hub.database)
            .await
            .map_err(ApiError::from)?;
    for memory_id in accepted_memory_ids {
        hub.index_saved_memory(&memory_id).await;
    }
    Ok(result)
}

#[tauri::command]
#[specta::specta]
pub async fn hub_list_clients(hub: State<'_, HubState>) -> Result<Vec<HubClientDto>, ApiError> {
    commands::clients::hub_list_clients_impl(&hub.database)
        .await
        .map_err(ApiError::from)
}

async fn running_bound_addr(controller: &HubHostController) -> Option<String> {
    match controller.status().await {
        crate::features::hub::runtime_host::HubHostRuntimeState::Running { bound_addr, .. } => {
            Some(bound_addr)
        }
        _ => None,
    }
}

#[tauri::command]
#[specta::specta]
pub async fn hub_create_client(
    request: HubCreateClientRequestDto,
    hub: State<'_, HubState>,
    controller: State<'_, HubHostController>,
) -> Result<HubClientTokenResultDto, ApiError> {
    let bound_addr = running_bound_addr(controller.inner()).await;
    commands::clients::hub_create_client_impl(&hub.database, request, bound_addr.as_deref())
        .await
        .map_err(ApiError::from)
}

#[tauri::command]
#[specta::specta]
pub async fn hub_update_client_grant(
    client_id: String,
    grant: HubGrantDto,
    hub: State<'_, HubState>,
) -> Result<(), ApiError> {
    commands::clients::hub_update_client_grant_impl(&hub.database, client_id, grant)
        .await
        .map_err(ApiError::from)
}

#[tauri::command]
#[specta::specta]
pub async fn hub_rotate_client_token(
    client_id: String,
    hub: State<'_, HubState>,
    controller: State<'_, HubHostController>,
) -> Result<HubClientTokenResultDto, ApiError> {
    let bound_addr = running_bound_addr(controller.inner()).await;
    commands::clients::hub_rotate_client_token_impl(&hub.database, client_id, bound_addr.as_deref())
        .await
        .map_err(ApiError::from)
}

#[tauri::command]
#[specta::specta]
pub async fn hub_revoke_client(
    client_id: String,
    hub: State<'_, HubState>,
) -> Result<bool, ApiError> {
    commands::clients::hub_revoke_client_impl(&hub.database, client_id)
        .await
        .map_err(ApiError::from)
}

#[tauri::command]
#[specta::specta]
pub async fn hub_preview_client_access(
    grant: HubGrantDto,
    hub: State<'_, HubState>,
) -> Result<HubAccessMatrixPreviewDto, ApiError> {
    commands::clients::hub_preview_client_access_impl(&hub.database, grant)
        .await
        .map_err(ApiError::from)
}

#[tauri::command]
#[specta::specta]
pub async fn hub_preview_memory_access(
    memory_id: String,
    hub: State<'_, HubState>,
) -> Result<Vec<HubClientMemoryVisibilityDto>, ApiError> {
    commands::clients::hub_preview_memory_access_impl(&hub.database, memory_id)
        .await
        .map_err(ApiError::from)
}

#[tauri::command]
#[specta::specta]
pub async fn hub_list_vaults(hub: State<'_, HubState>) -> Result<HubVaultsOverviewDto, ApiError> {
    commands::vaults::hub_list_vaults_impl(&hub.database)
        .await
        .map_err(ApiError::from)
}

#[tauri::command]
#[specta::specta]
pub async fn hub_preview_sensitivity_change(
    space_id: String,
    next_sensitivity: String,
    hub: State<'_, HubState>,
) -> Result<HubSensitivityImpactDto, ApiError> {
    commands::vaults::hub_preview_sensitivity_change_impl(&hub.database, space_id, next_sensitivity)
        .await
        .map_err(ApiError::from)
}

#[tauri::command]
#[specta::specta]
pub async fn hub_preview_default_sensitivity_change(
    next_sensitivity: String,
    hub: State<'_, HubState>,
) -> Result<HubSensitivityImpactDto, ApiError> {
    commands::vaults::hub_preview_default_sensitivity_change_impl(&hub.database, next_sensitivity)
        .await
        .map_err(ApiError::from)
}

#[tauri::command]
#[specta::specta]
pub async fn hub_set_space_sensitivity(
    space_id: String,
    sensitivity: String,
    confirmed_gaining_client_ids: Vec<String>,
    hub: State<'_, HubState>,
) -> Result<HubSensitivityImpactDto, ApiError> {
    commands::vaults::hub_set_space_sensitivity_impl(
        &hub.database,
        space_id,
        sensitivity,
        confirmed_gaining_client_ids,
    )
    .await
    .map_err(ApiError::from)
}

#[tauri::command]
#[specta::specta]
pub async fn hub_set_default_vault_sensitivity(
    sensitivity: String,
    confirmed_gaining_client_ids: Vec<String>,
    hub: State<'_, HubState>,
    controller: State<'_, HubHostController>,
) -> Result<HubSensitivityImpactDto, ApiError> {
    let impact = commands::vaults::hub_set_default_vault_sensitivity_impl(
        &hub.database,
        sensitivity,
        confirmed_gaining_client_ids,
    )
    .await
    .map_err(ApiError::from)?;
    // A running server read the level when it started.
    if matches!(
        controller.status().await,
        crate::features::hub::runtime_host::HubHostRuntimeState::Running { .. }
    ) {
        di::restart_in_app_host(hub.inner(), controller.inner())
            .await
            .map_err(ApiError::from)?;
    }
    Ok(impact)
}

#[tauri::command]
#[specta::specta]
pub async fn hub_set_uplink_space(
    space_id: String,
    enabled: bool,
    hub: State<'_, HubState>,
) -> Result<(), ApiError> {
    commands::vaults::hub_set_uplink_space_impl(&hub.database, &hub.jobs, space_id, enabled)
        .await
        .map_err(ApiError::from)
}

#[tauri::command]
#[specta::specta]
pub async fn hub_get_host_status(
    hub: State<'_, HubState>,
    controller: State<'_, HubHostController>,
) -> Result<HubHostStatusDto, ApiError> {
    commands::host_spoke::hub_get_host_status_impl(&hub.database, controller.inner())
        .await
        .map_err(ApiError::from)
}

#[tauri::command]
#[specta::specta]
pub async fn hub_save_host_config(
    request: HubSaveHostConfigRequestDto,
    hub: State<'_, HubState>,
    controller: State<'_, HubHostController>,
) -> Result<HubHostStatusDto, ApiError> {
    let saved =
        commands::host_spoke::hub_save_host_config_impl(&hub.database, controller.inner(), request)
            .await
            .map_err(ApiError::from)?;
    match saved.restart {
        HostRestart::NotNeeded => Ok(saved.status),
        HostRestart::ToMove => di::move_in_app_host(hub.inner(), controller.inner()).await,
        HostRestart::ToApplyAccess => {
            di::restart_in_app_host(hub.inner(), controller.inner()).await
        }
    }
    .map_err(ApiError::from)
}

#[tauri::command]
#[specta::specta]
pub async fn hub_start_host(
    hub: State<'_, HubState>,
    controller: State<'_, HubHostController>,
) -> Result<HubHostStatusDto, ApiError> {
    di::start_in_app_host(hub.inner(), controller.inner())
        .await
        .map_err(ApiError::from)
}

#[tauri::command]
#[specta::specta]
pub async fn hub_stop_host(
    hub: State<'_, HubState>,
    controller: State<'_, HubHostController>,
) -> Result<HubHostStatusDto, ApiError> {
    commands::host_spoke::hub_stop_host_impl(&hub.database, controller.inner())
        .await
        .map_err(ApiError::from)
}

#[tauri::command]
#[specta::specta]
pub async fn hub_get_spoke_status(hub: State<'_, HubState>) -> Result<HubSpokeStatusDto, ApiError> {
    commands::host_spoke::hub_get_spoke_status_impl(&hub.database, &EnvOrFileTokenProvider)
        .await
        .map_err(ApiError::from)
}

#[tauri::command]
#[specta::specta]
pub async fn hub_save_spoke_config(
    request: HubSaveSpokeConfigRequestDto,
    hub: State<'_, HubState>,
    controller: State<'_, HubHostController>,
) -> Result<HubSpokeStatusDto, ApiError> {
    let saved = commands::host_spoke::hub_save_spoke_config_impl(
        &hub.database,
        &hub.data_dir,
        &EnvOrFileTokenProvider,
        Some(&hub.jobs),
        request,
    )
    .await
    .map_err(ApiError::from)?;
    // A Spoke has no page to see or stop a server of its own from.
    if saved.role == SpokeRole::Spoke.as_str() {
        commands::host_spoke::hub_stop_host_impl(&hub.database, controller.inner())
            .await
            .map_err(ApiError::from)?;
    }
    Ok(saved)
}

#[tauri::command]
#[specta::specta]
pub async fn hub_test_hub_connection(
    hub_url: Option<String>,
    token: Option<String>,
    hub: State<'_, HubState>,
) -> Result<HubConnectionTestResultDto, ApiError> {
    commands::host_spoke::hub_test_hub_connection_impl(
        &hub.database,
        &EnvOrFileTokenProvider,
        hub_url,
        token,
    )
    .await
    .map_err(ApiError::from)
}

#[tauri::command]
#[specta::specta]
pub async fn hub_uplink_document(
    document_id: String,
    target_vault: Option<String>,
    hub: State<'_, HubState>,
) -> Result<String, ApiError> {
    commands::host_spoke::hub_uplink_document_impl(
        &hub.database,
        std::sync::Arc::clone(&hub.jobs),
        document_id,
        target_vault,
    )
    .await
    .map_err(ApiError::from)
}

#[tauri::command]
#[specta::specta]
pub async fn hub_start_pull_sync(
    disconnect: bool,
    hub: State<'_, HubState>,
) -> Result<String, ApiError> {
    commands::host_spoke::hub_start_pull_sync_impl(
        &hub.database,
        std::sync::Arc::clone(&hub.jobs),
        disconnect,
    )
    .await
    .map_err(ApiError::from)
}

#[tauri::command]
#[specta::specta]
pub async fn hub_list_audit_entries(
    query: Option<HubAuditQueryDto>,
    hub: State<'_, HubState>,
) -> Result<HubAuditPageDto, ApiError> {
    commands::audit::hub_list_audit_entries_impl(&hub.database, query)
        .await
        .map_err(ApiError::from)
}

/// Exports the matching entries to a file the user picks here, so the webview
/// never names a path. Returns how many, or nothing when the user cancels.
#[tauri::command]
#[specta::specta]
pub async fn hub_export_audit_jsonl<R: Runtime>(
    query: Option<HubAuditQueryDto>,
    app: AppHandle<R>,
    hub: State<'_, HubState>,
) -> Result<Option<u64>, ApiError> {
    let picked = tokio::task::spawn_blocking(move || {
        app.dialog()
            .file()
            .set_title("Export audit log")
            .set_file_name("sourcework-hub-audit.jsonl")
            .add_filter("JSON Lines", &["jsonl"])
            .blocking_save_file()
            .and_then(|picked| picked.into_path().ok())
    })
    .await
    .map_err(|error| {
        AppError::InternalError(format!("The file dialog stopped unexpectedly: {error}"))
    })?;
    let Some(target) = picked else {
        return Ok(None);
    };
    commands::audit::hub_export_audit_jsonl_impl(&hub.database, query, &target)
        .await
        .map(Some)
        .map_err(ApiError::from)
}

#[tauri::command]
#[specta::specta]
pub async fn hub_get_document_provenance(
    document_id: String,
    hub: State<'_, HubState>,
) -> Result<Option<HubDocumentProvenanceDto>, ApiError> {
    commands::audit::hub_get_document_provenance_impl(&hub.database, document_id)
        .await
        .map_err(ApiError::from)
}

#[tauri::command]
#[specta::specta]
pub async fn hub_get_staging_status(
    hub: State<'_, HubState>,
) -> Result<HubStagingStatusDto, ApiError> {
    commands::audit::hub_get_staging_status_impl(&hub.database)
        .await
        .map_err(ApiError::from)
}

#[tauri::command]
#[specta::specta]
pub async fn hub_sweep_staged_blobs(hub: State<'_, HubState>) -> Result<u32, ApiError> {
    commands::audit::hub_sweep_staged_blobs_impl(&hub.database, &hub.data_dir)
        .await
        .map_err(ApiError::from)
}

pub fn init<R: Runtime>() -> TauriPlugin<R> {
    Builder::new("hub")
        .invoke_handler(tauri::generate_handler![
            hub_list_proposals,
            hub_pending_proposal_count,
            hub_accept_proposal,
            hub_reject_proposal,
            hub_accept_owner_proposals,
            hub_list_clients,
            hub_create_client,
            hub_update_client_grant,
            hub_rotate_client_token,
            hub_revoke_client,
            hub_preview_client_access,
            hub_preview_memory_access,
            hub_list_vaults,
            hub_preview_sensitivity_change,
            hub_preview_default_sensitivity_change,
            hub_set_space_sensitivity,
            hub_set_default_vault_sensitivity,
            hub_set_uplink_space,
            hub_get_host_status,
            hub_save_host_config,
            hub_start_host,
            hub_stop_host,
            hub_get_spoke_status,
            hub_save_spoke_config,
            hub_test_hub_connection,
            hub_uplink_document,
            hub_start_pull_sync,
            hub_list_audit_entries,
            hub_export_audit_jsonl,
            hub_get_document_provenance,
            hub_get_staging_status,
            hub_sweep_staged_blobs,
        ])
        .build()
}
