//! Which chats share memory: one pool per space, project folder or course,
//! worked out here and nowhere else (design: `docs/design/2026-10-28-tutor.md`
//! §3.4).
use super::ConversationRepository;
use sourcework_core::shared::error::{AppError, Result};
use sourcework_store::memory_folders::MemoryFolders;
use sourcework_store::memory_ledger::{
    MEMORY_POOL_SHARED_KINDS_SQL, MEMORY_POOL_SPACE_CHAT_FILTER_SQL,
};
use sqlx::SqliteConnection;

/// What the user says about themselves. These reach the pool unless the user
/// keeps them to one chat; anything else is shared only by hand.
pub(super) const SHARED_KINDS: &str = MEMORY_POOL_SHARED_KINDS_SQL;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum PoolKind {
    Space,
    Folder,
    Course,
}

impl PoolKind {
    pub(super) fn name(self) -> &'static str {
        match self {
            Self::Space => "space",
            Self::Folder => "folder",
            Self::Course => "course",
        }
    }

    /// The chats in the pool, as a filter on `c` taking the pool's keys. A chat
    /// is in one pool, the one [`ConversationRepository::chat_pool`] gives it.
    fn members(self) -> String {
        match self {
            Self::Space => format!(
                "c.space_id IN (SELECT value FROM json_each(?)) AND {MEMORY_POOL_SPACE_CHAT_FILTER_SQL}"
            ),
            Self::Folder => "c.explorer_root IN (SELECT value FROM json_each(?))".to_owned(),
            Self::Course => {
                "c.program_id IN (SELECT value FROM json_each(?)) AND c.explorer_root IS NULL"
                    .to_owned()
            }
        }
    }
}

/// One chat's pool. `keys` is every name it goes by: a folder's pool reaches
/// the folders inside it, and sharing saved before a parent was listed stays
/// shared.
#[derive(Debug, Clone)]
pub(super) struct ChatPool {
    pub(super) kind: PoolKind,
    /// What sharing with the pool saves.
    pub(super) key: String,
    /// What the user calls the folder or course; a space has none here.
    pub(super) name: Option<String>,
    keys: Vec<String>,
    /// What the user says about themselves in this chat reaches the pool
    /// unless they keep it to the chat. A review's thread with no folder is no
    /// member of any pool, so there it stays in the chat until the user shares
    /// it by hand.
    shares: bool,
}

impl ChatPool {
    /// The scope an item of this chat's has before the user chooses one.
    pub(super) fn default_scope(&self) -> &'static str {
        if self.shares {
            self.kind.name()
        } else {
            "conversation"
        }
    }

    /// What `conversation` may read, as a filter on `i`, `a` and `c`. Bind
    /// [`Self::bind_values`] to its four parameters, in order.
    pub(super) fn readable_by_sql(&self) -> String {
        format!(
            "(i.conversation_id=? OR a.scope_kind='personal' \
             OR (a.scope_kind=? AND a.scope_key IN (SELECT value FROM json_each(?))) \
             OR (a.scope_kind IS NULL AND i.state='active' AND COALESCE(a.forgotten,0)=0 \
                 AND i.kind IN ({SHARED_KINDS}) AND {members}))",
            members = self.kind.members(),
        )
    }

    pub(super) fn bind_values(&self, conversation: &str) -> Result<[String; 4]> {
        let keys = serde_json::to_string(&self.keys)?;
        Ok([
            conversation.to_owned(),
            self.kind.name().to_owned(),
            keys.clone(),
            keys,
        ])
    }
}

impl ConversationRepository {
    pub(super) async fn chat_pool(
        connection: &mut SqliteConnection,
        conversation: &str,
    ) -> Result<ChatPool> {
        let (space, root, course, review): (
            String,
            Option<String>,
            Option<String>,
            Option<String>,
        ) = sqlx::query_as(
            "SELECT space_id,explorer_root,program_id,review_id FROM conversations WHERE id=?",
        )
        .bind(conversation)
        .fetch_optional(&mut *connection)
        .await
        .map_err(sourcework_runtime::persistence::PersistenceError::from)?
        .ok_or_else(|| AppError::NotFound("Conversation not found".into()))?;
        // In the order a turn reads them: a folder, then a course.
        let Some(root) = root else {
            return Ok(match (course, review) {
                (Some(course), _) => ChatPool {
                    kind: PoolKind::Course,
                    keys: vec![course.clone()],
                    name: sqlx::query_scalar("SELECT title FROM learning_programs WHERE id = ?")
                        .bind(&course)
                        .fetch_optional(&mut *connection)
                        .await
                        .map_err(sourcework_runtime::persistence::PersistenceError::from)?,
                    key: course,
                    shares: true,
                },
                // The space's own members leave a review's thread out
                // (`PoolKind::members`), so it is not read as one: it reads
                // what is shared by hand and nothing else of the space's.
                (None, Some(_)) => ChatPool {
                    kind: PoolKind::Space,
                    keys: Vec::new(),
                    key: space,
                    name: None,
                    shares: false,
                },
                (None, None) => ChatPool {
                    kind: PoolKind::Space,
                    keys: vec![space.clone()],
                    key: space,
                    name: None,
                    shares: true,
                },
            });
        };
        let folders = MemoryFolders::load(&mut *connection).await?;
        let key = folders.project_of(&root).to_owned();
        Ok(ChatPool {
            kind: PoolKind::Folder,
            keys: folders.read_by(&key),
            name: Some(folders.name_of(&key)),
            key,
            shares: true,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::{ConversationRepository, PoolKind};

    /// A migrated database with a plain chat and the thread of a review that
    /// has no folder, and the space the plain chat is in.
    async fn plain_chat_and_review_thread() -> (sqlx::SqlitePool, String) {
        let pool = sourcework_runtime::testing::sqlite::migrated_in_memory()
            .await
            .unwrap();
        sqlx::query(
            "INSERT INTO git_reviews (id, root, title, comparison_json, created_at, updated_at)
             VALUES ('review', NULL, 'Review', '{}', 1, 1)",
        )
        .execute(&pool)
        .await
        .unwrap();
        for (id, review) in [("plain", None), ("review-thread", Some("review"))] {
            sqlx::query("INSERT INTO conversations (id, title, review_id) VALUES (?, ?, ?)")
                .bind(id)
                .bind(id)
                .bind(review)
                .execute(&pool)
                .await
                .unwrap();
        }
        let space: String =
            sqlx::query_scalar("SELECT space_id FROM conversations WHERE id = 'plain'")
                .fetch_one(&pool)
                .await
                .unwrap();
        (pool, space)
    }

    /// A review's thread has the folder's root, so it is in the folder's pool;
    /// a review without a folder would otherwise fall into its space's. It
    /// belongs to neither, so what it learns is not shared by accident.
    #[tokio::test]
    async fn a_review_thread_is_not_a_member_of_its_space_pool() {
        let (pool, space) = plain_chat_and_review_thread().await;

        // The clause is the pool's own constant text, not input.
        let sql = format!(
            "SELECT c.id FROM conversations c WHERE {} ORDER BY c.id",
            PoolKind::Space.members()
        );
        let members: Vec<String> = sqlx::query_scalar(sqlx::AssertSqlSafe(sql))
            .bind(serde_json::to_string(&[space]).unwrap())
            .fetch_all(&pool)
            .await
            .unwrap();

        assert_eq!(members, ["plain"]);
    }

    /// The pool a chat is given and the members of that pool agree: a review's
    /// thread with no folder is given no space to read from, and what it says
    /// about itself is kept to the chat, not listed as shared with the space.
    #[tokio::test]
    async fn a_review_thread_with_no_folder_is_given_no_pool_to_read_or_share_with() {
        let (pool, _space) = plain_chat_and_review_thread().await;
        let mut connection = pool.acquire().await.unwrap();

        let plain = ConversationRepository::chat_pool(&mut connection, "plain")
            .await
            .unwrap();
        let thread = ConversationRepository::chat_pool(&mut connection, "review-thread")
            .await
            .unwrap();

        assert_eq!((plain.default_scope(), plain.keys.len()), ("space", 1));
        assert_eq!(
            (thread.default_scope(), thread.keys.len()),
            ("conversation", 0)
        );
        assert_eq!(thread.kind, PoolKind::Space);
        assert_eq!(
            thread.key, plain.key,
            "sharing by hand still means the space"
        );
    }
}
