//! Creating, updating and deleting tags.

use tauri::State;

use crate::features::tags::dto::*;
use crate::interfaces::di::states::TagsState;
use sourcework_core::shared::error::{AppError, Result};

/// Creates a new tag with name, color, and description
///
/// Creates a new tag that can be applied to documents for organization and categorization.
/// Tags support optional visual customization (color) and descriptive metadata. Tag names
/// must be unique and are validated for format.
///
/// # Errors
///
/// * `AppError::InvalidInput` - Tag name invalid (empty)
/// * `AppError::Conflict` - Tag name already exists (duplicate tag names not allowed)
/// * `AppError::Other` - Use case execution failed (database error)
///
/// # Security
///
/// - **Input Validation**: Tag name must not be empty
/// - **Uniqueness Enforcement**: Duplicate tag names rejected
///
/// # Tag Naming Rules
///
/// - **Required**: Name cannot be empty
/// - **Unique**: Tag names must be unique across the system
/// - **Case-Sensitive**: "Research" and "research" are different tags
///
/// # Color Format
///
/// Colors should be hex color codes (e.g., "#FF5733", "#00FF00").
/// - **Format**: `#RRGGBB` (6-digit hex)
/// - **Optional**: Color is not required
/// - **UI Display**: Used for tag badges and labels
pub async fn create_tag_ddd(
    state: State<'_, TagsState>,
    request: CreateTagRequestDto,
) -> Result<CreateTagResponseDto> {
    // Input validation
    if request.name.is_empty() {
        return Err(AppError::InvalidInput("A tag needs a name".into()));
    }

    state.create_tag_use_case.execute(request).await
}

/// Updates an existing tag's name, color, or description
///
/// Modifies an existing tag's metadata. All fields are optional - only provided fields
/// will be updated. Tag name uniqueness is enforced if name is changed.
///
/// # Errors
///
/// * `AppError::NotFound` - Tag ID does not exist
/// * `AppError::Conflict` - New name conflicts with existing tag
/// * `AppError::Other` - Use case execution failed
///
/// # Security
///
/// - **Uniqueness Enforcement**: New names checked for conflicts
pub async fn update_tag_ddd(
    state: State<'_, TagsState>,
    request: UpdateTagRequestDto,
) -> Result<TagDto> {
    state.update_tag_use_case.execute(request.clone()).await
}

/// Permanently deletes a tag and removes it from every document.
///
/// # Errors
///
/// * `AppError::NotFound` - Tag ID does not exist
/// * `AppError::Other` - Use case execution failed (database error)
pub async fn delete_tag_ddd(
    state: State<'_, TagsState>,
    request: DeleteTagRequestDto,
) -> Result<()> {
    state.delete_tag_use_case.execute(request.clone()).await?;

    Ok(())
}
