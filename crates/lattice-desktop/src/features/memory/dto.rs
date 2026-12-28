//! Specta-exported DTOs for the global Memory Workspace (`plugin:memory`).

use crate::infrastructure::persistence::repositories::memory_page::{
    MemoryCatalogItemRecord, MemoryCatalogPage, MemoryCourseCountRecord, MemoryDetailRecord,
    MemoryEvidenceRecord, MemoryFolderCountRecord, MemoryRevisionRecord, MemorySourceRecord,
    MemorySpaceCountRecord, MemorySummaryCountsRecord, MemoryTargetsRecord,
};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct MemoryCatalogRequestDto {
    pub text: Option<String>,
    /// `active` | `needs_verification` | `expiring_soon` | `scheduled` | `expired` | `forgotten` | `superseded` | `archived` | `all`
    pub lifecycle: Option<String>,
    /// `all` | `personal` | `space` | `conversation` | `folder` | `course`
    pub scope: Option<String>,
    pub space_id: Option<String>,
    /// Only the memories shared with the project this folder is part of.
    pub folder_root: Option<String>,
    /// Only the memories shared with this course.
    pub program_id: Option<String>,
    pub kinds: Option<Vec<String>>,
    /// `manual` | `chat_extracted` | `hub_proposed` | `hub_pulled`
    pub origins: Option<Vec<String>>,
    pub cursor: Option<String>,
    pub page_size: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct MemoryCatalogEvidenceDto {
    pub message_id: String,
    pub sequence: i64,
    pub role: String,
    pub purpose: String,
    pub start_byte: u32,
    pub end_byte: u32,
    pub text: Option<String>,
}

impl From<MemoryEvidenceRecord> for MemoryCatalogEvidenceDto {
    fn from(r: MemoryEvidenceRecord) -> Self {
        Self {
            message_id: r.message_id,
            sequence: r.sequence,
            role: r.role,
            purpose: r.purpose,
            start_byte: r.start_byte,
            end_byte: r.end_byte,
            text: r.text,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct MemoryCatalogItemDto {
    pub id: String,
    pub conversation_id: String,
    pub conversation_title: String,
    pub is_system_ledger: bool,
    pub label: String,
    pub kind: String,
    pub state: String,
    pub scope: String,
    pub space_id: Option<String>,
    pub space_name: Option<String>,
    /// The project it is shared with, when `scope` is `folder`.
    pub folder_root: Option<String>,
    pub folder_name: Option<String>,
    /// The course it is shared with, when `scope` is `course`.
    pub program_id: Option<String>,
    pub program_title: Option<String>,
    pub space_sensitivity: String,
    pub origin: String,
    pub learned_at: String,
    pub valid_from: Option<String>,
    pub valid_until: Option<String>,
    pub verified_at: Option<String>,
    pub forgotten: bool,
    pub superseded_by: Option<String>,
    pub evidence: Vec<MemoryCatalogEvidenceDto>,
}

impl From<MemoryCatalogItemRecord> for MemoryCatalogItemDto {
    fn from(r: MemoryCatalogItemRecord) -> Self {
        Self {
            id: r.id,
            conversation_id: r.conversation_id,
            conversation_title: r.conversation_title,
            is_system_ledger: r.is_system_ledger,
            label: r.label,
            kind: r.kind,
            state: r.state,
            scope: r.scope,
            space_id: r.space_id,
            space_name: r.space_name,
            folder_root: r.folder_root,
            folder_name: r.folder_name,
            program_id: r.program_id,
            program_title: r.program_title,
            space_sensitivity: r.space_sensitivity,
            origin: r.origin.as_str().to_owned(),
            learned_at: r.learned_at,
            valid_from: r.valid_from,
            valid_until: r.valid_until,
            verified_at: r.verified_at,
            forgotten: r.forgotten,
            superseded_by: r.superseded_by,
            evidence: r.evidence.into_iter().map(Into::into).collect(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct MemoryCatalogPageDto {
    pub items: Vec<MemoryCatalogItemDto>,
    pub next_cursor: Option<String>,
}

impl From<MemoryCatalogPage> for MemoryCatalogPageDto {
    fn from(page: MemoryCatalogPage) -> Self {
        Self {
            items: page.items.into_iter().map(Into::into).collect(),
            next_cursor: page.next_cursor,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct MemoryRevisionDto {
    pub id: String,
    pub label: String,
    pub state: String,
    pub learned_at: String,
    pub superseded_by: Option<String>,
}

impl From<MemoryRevisionRecord> for MemoryRevisionDto {
    fn from(r: MemoryRevisionRecord) -> Self {
        Self {
            id: r.id,
            label: r.label,
            state: r.state,
            learned_at: r.learned_at,
            superseded_by: r.superseded_by,
        }
    }
}

/// The chat a memory was learned in, and what that chat is about.
#[derive(Debug, Clone, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct MemorySourceDto {
    pub conversation_id: String,
    pub title: String,
    pub folder_root: Option<String>,
    pub folder_name: Option<String>,
    pub review_id: Option<String>,
    pub program_id: Option<String>,
    pub program_title: Option<String>,
}

impl From<MemorySourceRecord> for MemorySourceDto {
    fn from(r: MemorySourceRecord) -> Self {
        Self {
            conversation_id: r.conversation_id,
            title: r.title,
            folder_root: r.folder_root,
            folder_name: r.folder_name,
            review_id: r.review_id,
            program_id: r.program_id,
            program_title: r.program_title,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct MemoryDetailDto {
    pub item: MemoryCatalogItemDto,
    /// `None` when it was typed on the Memory page or came from a connected app.
    pub source: Option<MemorySourceDto>,
    pub revisions: Vec<MemoryRevisionDto>,
}

impl From<MemoryDetailRecord> for MemoryDetailDto {
    fn from(d: MemoryDetailRecord) -> Self {
        Self {
            item: d.item.into(),
            source: d.source.map(Into::into),
            revisions: d.revisions.into_iter().map(Into::into).collect(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct MemorySpaceCountDto {
    pub space_id: String,
    pub space_name: String,
    pub sensitivity: String,
    pub active_count: u32,
}

impl From<MemorySpaceCountRecord> for MemorySpaceCountDto {
    fn from(r: MemorySpaceCountRecord) -> Self {
        Self {
            space_id: r.space_id,
            space_name: r.space_name,
            sensitivity: r.sensitivity,
            active_count: r.active_count,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct MemoryFolderCountDto {
    pub root: String,
    pub name: String,
    pub active_count: u32,
}

impl From<MemoryFolderCountRecord> for MemoryFolderCountDto {
    fn from(r: MemoryFolderCountRecord) -> Self {
        Self {
            root: r.root,
            name: r.name,
            active_count: r.active_count,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct MemoryCourseCountDto {
    pub program_id: String,
    pub title: String,
    pub active_count: u32,
}

impl From<MemoryCourseCountRecord> for MemoryCourseCountDto {
    fn from(r: MemoryCourseCountRecord) -> Self {
        Self {
            program_id: r.program_id,
            title: r.title,
            active_count: r.active_count,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct MemorySummaryCountsDto {
    pub active: u32,
    pub personal: u32,
    pub needs_verification: u32,
    pub expiring_soon: u32,
    pub archived: u32,
    pub by_space: Vec<MemorySpaceCountDto>,
    pub by_folder: Vec<MemoryFolderCountDto>,
    pub by_course: Vec<MemoryCourseCountDto>,
}

impl From<MemorySummaryCountsRecord> for MemorySummaryCountsDto {
    fn from(r: MemorySummaryCountsRecord) -> Self {
        Self {
            active: r.active,
            personal: r.personal,
            needs_verification: r.needs_verification,
            expiring_soon: r.expiring_soon,
            archived: r.archived,
            by_space: r.by_space.into_iter().map(Into::into).collect(),
            by_folder: r.by_folder.into_iter().map(Into::into).collect(),
            by_course: r.by_course.into_iter().map(Into::into).collect(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct MemorySpaceTargetDto {
    pub space_id: String,
    pub space_name: String,
    pub sensitivity: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct MemoryFolderTargetDto {
    pub root: String,
    pub name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct MemoryCourseTargetDto {
    pub program_id: String,
    pub title: String,
}

/// What a memory can be shared with besides Personal and its own chat. Read
/// without counting memories, so it does not wait for the summary counts.
#[derive(Debug, Clone, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct MemoryTargetsDto {
    pub spaces: Vec<MemorySpaceTargetDto>,
    /// The projects in the Explorer.
    pub folders: Vec<MemoryFolderTargetDto>,
    pub courses: Vec<MemoryCourseTargetDto>,
}

impl From<MemoryTargetsRecord> for MemoryTargetsDto {
    fn from(r: MemoryTargetsRecord) -> Self {
        Self {
            spaces: r
                .spaces
                .into_iter()
                .map(|space| MemorySpaceTargetDto {
                    space_id: space.space_id,
                    space_name: space.space_name,
                    sensitivity: space.sensitivity,
                })
                .collect(),
            folders: r
                .folders
                .into_iter()
                .map(|folder| MemoryFolderTargetDto {
                    root: folder.root,
                    name: folder.name,
                })
                .collect(),
            courses: r
                .courses
                .into_iter()
                .map(|course| MemoryCourseTargetDto {
                    program_id: course.program_id,
                    title: course.title,
                })
                .collect(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct MemoryCreateRequestDto {
    pub text: String,
    pub kind: String,
    /// `personal`, `space`, `folder` or `course`
    pub scope: String,
    /// Required when `scope == "space"`.
    pub space_id: Option<String>,
    /// Required when `scope == "folder"`.
    pub folder_root: Option<String>,
    /// Required when `scope == "course"`.
    pub program_id: Option<String>,
    pub valid_from: Option<String>,
    pub valid_until: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct MemoryCommandRequestDto {
    /// `correct` | `scope` | `dates` | `verify` | `forget` | `restore`
    pub action: String,
    pub memory_id: String,
    pub text: Option<String>,
    /// `conversation` | `personal` | `space` | `folder` | `course`
    pub scope: Option<String>,
    pub space_id: Option<String>,
    pub folder_root: Option<String>,
    pub program_id: Option<String>,
    pub valid_from: Option<String>,
    pub valid_until: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct MemoryMutationResultDto {
    /// The replacement's id after a correction, otherwise the memory's own.
    pub item_id: String,
    /// A restore brought the memory back for no chat to use, until the user says
    /// where it applies.
    pub restored_unused: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct MemoryBulkCommandRequestDto {
    /// `verify` | `forget` | `restore` | `scope`
    pub action: String,
    pub memory_ids: Vec<String>,
    pub scope: Option<String>,
    pub space_id: Option<String>,
    pub folder_root: Option<String>,
    pub program_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct MemoryBulkCommandResultDto {
    pub updated_count: u32,
    /// How many of those a restore brought back for no chat to use, until the
    /// user says where they apply.
    pub restored_unused_count: u32,
    /// Memories the action no longer applied to.
    pub skipped_ids: Vec<String>,
    /// Why the action stopped before it reached the rest. What is counted above
    /// was saved.
    pub failure: Option<String>,
}
