//! Create Conversation Use Case

use crate::conversation::dto::{CreateConversationRequestDto, CreateConversationResponseDto};
use crate::conversation::mapper::ConversationDtoMapper;
use crate::conversation::ConversationCreator;
use sourcework_core::shared::error::Result;
use std::sync::Arc;

/// Use case for creating a new conversation
pub struct CreateConversationUseCase {
    conversation_service: Arc<dyn ConversationCreator>,
}

impl CreateConversationUseCase {
    /// Create a new use case instance
    pub fn new(conversation_service: Arc<dyn ConversationCreator>) -> Self {
        Self {
            conversation_service,
        }
    }

    /// Creates the conversation.
    ///
    /// # Errors
    ///
    /// - `AppError::InvalidInput` if the title is empty
    /// - `AppError::Database` if database insert fails
    pub async fn execute(
        &self,
        request: CreateConversationRequestDto,
    ) -> Result<CreateConversationResponseDto> {
        let conversation = self
            .conversation_service
            .create_conversation(request.title, request.system_prompt)
            .await?;

        let conversation_dto = ConversationDtoMapper::to_dto(&conversation);

        Ok(CreateConversationResponseDto {
            conversation: conversation_dto,
            status: "success".to_string(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::conversation::ConversationCreator;
    use async_trait::async_trait;
    use chrono::Utc;
    use sourcework_core::domain::conversation::ChatModelChoice;
    use sourcework_core::domain::Conversation;
    use sourcework_core::shared::error::AppError;
    use sourcework_core::shared::types::ConversationId;

    struct MockConversationService {
        should_fail: bool,
    }

    impl MockConversationService {
        fn new() -> Self {
            Self { should_fail: false }
        }

        fn with_failure() -> Self {
            Self { should_fail: true }
        }
    }

    #[async_trait]
    impl ConversationCreator for MockConversationService {
        async fn create_conversation(
            &self,
            title: String,
            system_prompt: Option<String>,
        ) -> Result<Conversation> {
            if self.should_fail {
                return Err(AppError::Database("Database error".to_string()));
            }

            Ok(Conversation {
                id: ConversationId::new(),
                title,
                model_choice: ChatModelChoice::Default,
                system_prompt,
                created_at: Utc::now(),
                updated_at: Utc::now(),
                message_count: 0,
                total_tokens: 0,
            })
        }
    }

    #[tokio::test]
    async fn test_create_conversation_success() {
        let mock_service = Arc::new(MockConversationService::new());
        let use_case = CreateConversationUseCase::new(mock_service);

        let request = CreateConversationRequestDto {
            title: "My Conversation".to_string(),
            system_prompt: Some("You are helpful".to_string()),
        };

        let response = use_case.execute(request).await.unwrap();

        assert_eq!(response.status, "success");
        assert_eq!(response.conversation.title, "My Conversation");
        assert_eq!(response.conversation.model_choice, ChatModelChoice::Default);
        assert_eq!(response.conversation.message_count, 0);
        assert_eq!(response.conversation.total_tokens, 0);
    }

    #[tokio::test]
    async fn test_create_conversation_failure() {
        let mock_service = Arc::new(MockConversationService::with_failure());
        let use_case = CreateConversationUseCase::new(mock_service);

        let request = CreateConversationRequestDto {
            title: "My Conversation".to_string(),
            system_prompt: None,
        };

        let result = use_case.execute(request).await;
        assert!(result.is_err());
    }

    #[tokio::test]
    async fn test_create_conversation_without_system_prompt() {
        let mock_service = Arc::new(MockConversationService::new());
        let use_case = CreateConversationUseCase::new(mock_service);

        let request = CreateConversationRequestDto {
            title: "Simple Chat".to_string(),
            system_prompt: None,
        };

        let response = use_case.execute(request).await.unwrap();

        assert_eq!(response.status, "success");
        assert_eq!(response.conversation.title, "Simple Chat");
        assert!(response.conversation.system_prompt.is_none());
    }
}
