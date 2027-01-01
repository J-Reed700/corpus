//! Spaces and journals, and moving a conversation between spaces.

use crate::features::conversation::commands as conversation;
use crate::features::conversation::dto::{
    ListConversationsResponseDto, RenameConversationResponseDto,
};
use crate::features::conversation::repository::ConversationRepository;
use crate::features::conversation::space_dto::{
    AddConversationToJournalRequestDto, ArchiveConversationJournalRequestDto,
    ArchiveConversationSpaceRequestDto, ConversationJournalDto, ConversationSpaceDto,
    ConversationSpaceMemberDto, CreateConversationJournalRequestDto,
    CreateConversationSpaceRequestDto, DeleteConversationJournalRequestDto,
    ListJournalConversationsQueryDto, MoveConversationToSpaceRequestDto,
    RemoveConversationFromJournalRequestDto, RemoveConversationSpaceMemberRequestDto,
    SetJournalEntryPinnedRequestDto, UpdateConversationJournalRequestDto,
    UpdateConversationSpaceRequestDto, UpsertConversationSpaceMemberRequestDto,
};
use crate::features::conversation::workspace_dto::DocumentSpaceMembershipDto;
use crate::interfaces::di::states::ConversationState;
use sourcework_core::shared::ipc::ApiError;

pub async fn create_conversation_space(
    request: CreateConversationSpaceRequestDto,
    state: &ConversationState,
) -> Result<ConversationSpaceDto, ApiError> {
    conversation::create_conversation_space_impl(state, request)
        .await
        .map_err(ApiError::from)
}

pub async fn list_conversation_spaces_impl(
    state: &ConversationState,
) -> Result<Vec<ConversationSpaceDto>, ApiError> {
    ConversationRepository::new(state.database.clone())
        .list_conversation_spaces()
        .await
        .map_err(ApiError::from)
}

pub async fn update_conversation_space_impl(
    request: UpdateConversationSpaceRequestDto,
    state: &ConversationState,
) -> Result<ConversationSpaceDto, ApiError> {
    ConversationRepository::new(state.database.clone())
        .update_conversation_space(request)
        .await
        .map_err(ApiError::from)
}

pub async fn archive_conversation_space_impl(
    request: ArchiveConversationSpaceRequestDto,
    state: &ConversationState,
) -> Result<RenameConversationResponseDto, ApiError> {
    ConversationRepository::new(state.database.clone())
        .archive_conversation_space(request)
        .await
        .map_err(ApiError::from)
}

pub async fn move_conversation_to_space_impl(
    request: MoveConversationToSpaceRequestDto,
    state: &ConversationState,
) -> Result<RenameConversationResponseDto, ApiError> {
    ConversationRepository::new(state.database.clone())
        .move_conversation_to_space(request)
        .await
        .map_err(ApiError::from)
}

pub async fn create_journal_impl(
    request: CreateConversationJournalRequestDto,
    state: &ConversationState,
) -> Result<ConversationJournalDto, ApiError> {
    ConversationRepository::new(state.database.clone())
        .create_journal(request)
        .await
        .map_err(ApiError::from)
}

pub async fn list_journals_impl(
    state: &ConversationState,
) -> Result<Vec<ConversationJournalDto>, ApiError> {
    ConversationRepository::new(state.database.clone())
        .list_journals()
        .await
        .map_err(ApiError::from)
}

pub async fn update_journal_impl(
    request: UpdateConversationJournalRequestDto,
    state: &ConversationState,
) -> Result<ConversationJournalDto, ApiError> {
    ConversationRepository::new(state.database.clone())
        .update_journal(request)
        .await
        .map_err(ApiError::from)
}

pub async fn archive_journal_impl(
    request: ArchiveConversationJournalRequestDto,
    state: &ConversationState,
) -> Result<RenameConversationResponseDto, ApiError> {
    ConversationRepository::new(state.database.clone())
        .archive_journal(request)
        .await
        .map_err(ApiError::from)
}

pub async fn delete_journal_impl(
    request: DeleteConversationJournalRequestDto,
    state: &ConversationState,
) -> Result<RenameConversationResponseDto, ApiError> {
    ConversationRepository::new(state.database.clone())
        .delete_journal(request)
        .await
        .map_err(ApiError::from)
}

pub async fn add_conversation_to_journal_impl(
    request: AddConversationToJournalRequestDto,
    state: &ConversationState,
) -> Result<RenameConversationResponseDto, ApiError> {
    ConversationRepository::new(state.database.clone())
        .add_conversation_to_journal(request)
        .await
        .map_err(ApiError::from)
}

pub async fn remove_conversation_from_journal_impl(
    request: RemoveConversationFromJournalRequestDto,
    state: &ConversationState,
) -> Result<RenameConversationResponseDto, ApiError> {
    ConversationRepository::new(state.database.clone())
        .remove_conversation_from_journal(request)
        .await
        .map_err(ApiError::from)
}

pub async fn set_journal_entry_pinned_impl(
    request: SetJournalEntryPinnedRequestDto,
    state: &ConversationState,
) -> Result<(), ApiError> {
    ConversationRepository::new(state.database.clone())
        .set_journal_entry_pinned(request)
        .await
        .map_err(ApiError::from)
}

pub async fn list_journal_entry_pins_impl(
    journal_space_id: String,
    state: &ConversationState,
) -> Result<Vec<String>, ApiError> {
    ConversationRepository::new(state.database.clone())
        .list_journal_entry_pins(&journal_space_id)
        .await
        .map_err(ApiError::from)
}

pub async fn list_journal_conversations_impl(
    query: ListJournalConversationsQueryDto,
    state: &ConversationState,
) -> Result<ListConversationsResponseDto, ApiError> {
    ConversationRepository::new(state.database.clone())
        .list_journal_conversations(query)
        .await
        .map_err(ApiError::from)
}

pub async fn list_conversation_space_members_impl(
    space_id: String,
    state: &ConversationState,
) -> Result<Vec<ConversationSpaceMemberDto>, ApiError> {
    ConversationRepository::new(state.database.clone())
        .list_conversation_space_members(space_id)
        .await
        .map_err(ApiError::from)
}

pub async fn upsert_conversation_space_member_impl(
    request: UpsertConversationSpaceMemberRequestDto,
    state: &ConversationState,
) -> Result<ConversationSpaceMemberDto, ApiError> {
    ConversationRepository::new(state.database.clone())
        .upsert_conversation_space_member(request)
        .await
        .map_err(ApiError::from)
}

pub async fn remove_conversation_space_member_impl(
    request: RemoveConversationSpaceMemberRequestDto,
    state: &ConversationState,
) -> Result<RenameConversationResponseDto, ApiError> {
    ConversationRepository::new(state.database.clone())
        .remove_conversation_space_member(request)
        .await
        .map_err(ApiError::from)
}

pub async fn list_document_space_memberships_impl(
    document_id: String,
    state: &ConversationState,
) -> Result<Vec<DocumentSpaceMembershipDto>, ApiError> {
    ConversationRepository::new(state.database.clone())
        .list_document_space_memberships(document_id)
        .await
        .map_err(ApiError::from)
}

pub async fn set_document_space_membership_impl(
    document_id: String,
    space_id: String,
    assigned: bool,
    state: &ConversationState,
) -> Result<RenameConversationResponseDto, ApiError> {
    let (response, assigned_to_library) = ConversationRepository::new(state.database.clone())
        .set_document_space_membership_with_assigned(
            document_id.clone(),
            space_id.clone(),
            assigned,
        )
        .await
        .map_err(ApiError::from)?;
    if assigned && assigned_to_library {
        state
            .hub_spoke_trigger
            .on_documents_assigned_to_space(&space_id, &[document_id])
            .await;
    }
    Ok(response)
}

pub async fn set_documents_space_membership_impl(
    document_ids: Vec<String>,
    space_id: String,
    assigned: bool,
    state: &ConversationState,
) -> Result<RenameConversationResponseDto, ApiError> {
    let (response, assigned_library_ids) = ConversationRepository::new(state.database.clone())
        .set_documents_space_membership_with_assigned(document_ids, space_id.clone(), assigned)
        .await
        .map_err(ApiError::from)?;
    if assigned && !assigned_library_ids.is_empty() {
        state
            .hub_spoke_trigger
            .on_documents_assigned_to_space(&space_id, &assigned_library_ids)
            .await;
    }
    Ok(response)
}
