//! What the container gives a turn: a tutor chat its course, a folder's thread
//! its folder, a review's chat the review beside its folder, any other chat
//! nothing.
use super::Container;
use crate::features::conversation::chat::ports::ChatTurnSourcePort;
use crate::features::conversation::repository::ConversationRepository;
use crate::tests::common::migrated_database;
use serde_json::json;
use sourcework_chat::conversation::code_tangent::{CodeAnchor, CodeAnchorParts, CodeSurface};
use sourcework_core::application::contracts::explorer::ExplorerFocusDto;
use sourcework_core::application::contracts::tools::FunctionCall;
use sourcework_core::application::contracts::turn_focus::TurnFocus;
use sourcework_core::domain::git_review::{ComparisonSpec, ReviewId};
use sourcework_runtime::persistence::Database;
use std::sync::Arc;

/// A container over a migrated database, holding an accepted course, a plain
/// chat, a tutor chat of the course and a folder's thread.
async fn container_with_chats(data: &std::path::Path) -> anyhow::Result<(Container, Database)> {
    let database = migrated_database(data.join("app.db")).await?;
    let db = database.database().clone();
    let container = Container::new(db.clone(), None, data.to_path_buf(), Arc::default()).await?;
    let program = uuid::Uuid::new_v4().to_string();
    let mut tx = db.begin_write().await?;
    sqlx::query("INSERT INTO learning_programs(id,title,goal,status,revision,prior_knowledge,minutes_per_session,model_name,created_at) VALUES(?,'Bound course','Learn it','active',1,'',30,'test',1)")
        .bind(&program)
        .execute(&mut *tx)
        .await.map_err(sourcework_runtime::persistence::PersistenceError::from)?;
    tx.commit().await?;
    let folder = data.to_string_lossy().into_owned();
    let mut tx = db.begin_write().await?;
    for (id, root, course) in [
        ("plain", None, None),
        ("tutor", None, Some(&program)),
        ("folder", Some(&folder), None),
    ] {
        sqlx::query(
            "INSERT INTO conversations (id,title,explorer_root,program_id) VALUES (?,?,?,?)",
        )
        .bind(id)
        .bind(id)
        .bind(root)
        .bind(course)
        .execute(&mut *tx)
        .await
        .map_err(sourcework_runtime::persistence::PersistenceError::from)?;
    }
    tx.commit().await?;
    Ok((container, db))
}

#[tokio::test]
async fn a_turn_gets_the_course_or_folder_its_chat_is_bound_to() -> anyhow::Result<()> {
    let data = tempfile::tempdir()?;
    let (container, _) = container_with_chats(data.path()).await?;

    let runtime = container.chat_runtime();
    assert!(runtime
        .turn_source("plain", &TurnFocus::default(), names())
        .await?
        .is_none());

    let folder = runtime
        .turn_source("folder", &TurnFocus::default(), names())
        .await?
        .ok_or_else(|| anyhow::anyhow!("a folder's thread reads its folder"))?;
    assert!(!folder.owns_tool("search_course"));

    let course = runtime
        .turn_source("tutor", &TurnFocus::default(), names())
        .await?
        .ok_or_else(|| anyhow::anyhow!("a tutor chat reads its course"))?;
    for tool in [
        "search_course",
        "read_course_source",
        "course_outline",
        "due_reviews",
        "ask_card",
        "record_recall",
        "save_card",
        "save_note",
    ] {
        assert!(course.owns_tool(tool), "{tool}");
    }
    let outline = course
        .execute_tool(FunctionCall::new("1", "course_outline", json!({})), 2_000)
        .await?;
    assert!(outline.success, "{:?}", outline.error_message);
    assert!(
        outline
            .data
            .and_then(|data| data.as_str().map(str::to_owned))
            .is_some_and(|text| text.contains("Bound course")),
        "it reads the course from the container's database"
    );
    Ok(())
}

/// The file the request says is open reaches the folder's turn, which shows it
/// to the model; a request that names none gives a turn that shows no file.
#[tokio::test]
async fn a_folders_turn_shows_the_open_file_its_focus_names() -> anyhow::Result<()> {
    let data = tempfile::tempdir()?;
    let (container, _) = container_with_chats(data.path()).await?;
    std::fs::write(data.path().join("notes.txt"), "first line\nsecond line\n")?;
    let focus = TurnFocus {
        explorer: Some(ExplorerFocusDto {
            open_path: Some("notes.txt".to_string()),
            selection: None,
        }),
        ..TurnFocus::default()
    };

    let runtime = container.chat_runtime();
    let focused = runtime
        .turn_source("folder", &focus, names())
        .await?
        .ok_or_else(|| anyhow::anyhow!("a folder's thread reads its folder"))?;
    let shown = focused.context_block(4_000, false, None).await?.text();
    assert!(
        shown.contains("notes.txt (2 lines)") && shown.contains("second line"),
        "the open file is shown: {shown}"
    );

    let unfocused = runtime
        .turn_source("folder", &TurnFocus::default(), names())
        .await?
        .ok_or_else(|| anyhow::anyhow!("a folder's thread reads its folder"))?;
    let shown = unfocused.context_block(4_000, false, None).await?.text();
    assert!(!shown.contains("Open file"), "no file is open: {shown}");
    Ok(())
}

/// A tangent on code is about its own lines. The file Explorer has open is not
/// what it asks about, so the turn shows the tangent's lines and not that file;
/// a tangent on a commit shows no file at all, since the folder may hold other
/// code there, and the quoted lines open its transcript.
#[tokio::test]
async fn a_code_tangents_turn_shows_its_own_lines_not_the_file_open_beside_it() -> anyhow::Result<()>
{
    let data = tempfile::tempdir()?;
    let (container, db) = container_with_chats(data.path()).await?;
    std::fs::write(data.path().join("notes.txt"), "first line\nsecond line\n")?;
    std::fs::write(data.path().join("a.txt"), "alpha\nbeta\ngamma\ndelta\n")?;
    let root = data.path().to_string_lossy().into_owned();
    let tangents = ConversationRepository::new(db);
    let open_elsewhere = TurnFocus {
        explorer: Some(ExplorerFocusDto {
            open_path: Some("notes.txt".to_string()),
            selection: None,
        }),
        ..TurnFocus::default()
    };
    let anchor = |revision: Option<&str>| {
        CodeAnchor::new(CodeAnchorParts {
            root: root.clone(),
            path: "a.txt".into(),
            start_line: 2,
            line_count: 2,
            revision: revision.map(str::to_owned),
            excerpt: "beta\ngamma\n".into(),
            surface: CodeSurface::Explorer,
            review_id: None,
        })
    };

    let runtime = container.chat_runtime();
    let working_tree = tangents
        .create_code_tangent("folder", &anchor(None)?)
        .await?;
    let shown = runtime
        .turn_source(&working_tree.conversation_id, &open_elsewhere, names())
        .await?
        .ok_or_else(|| anyhow::anyhow!("a tangent on code reads its folder"))?
        .context_block(4_000, false, None)
        .await?
        .text();
    assert!(
        shown.contains("lines 2–3") && shown.contains("beta") && shown.contains("gamma"),
        "the tangent's lines are shown: {shown}"
    );
    assert!(
        !shown.contains("second line") && !shown.contains("alpha"),
        "neither the open file nor the lines around: {shown}"
    );

    let at_a_commit = tangents
        .create_code_tangent(
            "folder",
            &anchor(Some("3fa9c1d0e7b2a8c4d5e6f7a8b9c0d1e2f3a4b5c6"))?,
        )
        .await?;
    let shown = runtime
        .turn_source(&at_a_commit.conversation_id, &open_elsewhere, names())
        .await?
        .ok_or_else(|| anyhow::anyhow!("a tangent on code reads its folder"))?
        .context_block(4_000, false, None)
        .await?
        .text();
    assert!(!shown.contains("Open file"), "no file is shown: {shown}");
    Ok(())
}

/// A binding that cannot be read is an error the turn fails with, never a
/// plain chat's turn.
#[tokio::test]
async fn a_course_binding_that_cannot_be_read_is_an_error_not_a_plain_chat() -> anyhow::Result<()> {
    let data = tempfile::tempdir()?;
    let (container, db) = container_with_chats(data.path()).await?;
    let mut tx = db.begin_write().await?;
    sqlx::query("DROP TABLE learning_tangents")
        .execute(&mut *tx)
        .await
        .map_err(sourcework_runtime::persistence::PersistenceError::from)?;
    tx.commit().await?;

    let turn = container
        .chat_runtime()
        .turn_source("tutor", &TurnFocus::default(), names())
        .await;

    assert!(turn.is_err(), "an unreadable course binding gave {turn:?}");
    Ok(())
}

#[tokio::test]
async fn a_folder_binding_that_cannot_be_read_is_an_error_not_a_plain_chat() -> anyhow::Result<()> {
    let data = tempfile::tempdir()?;
    let (container, db) = container_with_chats(data.path()).await?;
    let mut tx = db.begin_write().await?;
    sqlx::query("ALTER TABLE conversations RENAME COLUMN explorer_root TO moved_root")
        .execute(&mut *tx)
        .await
        .map_err(sourcework_runtime::persistence::PersistenceError::from)?;
    tx.commit().await?;

    let turn = container
        .chat_runtime()
        .turn_source("folder", &TurnFocus::default(), names())
        .await;

    assert!(turn.is_err(), "an unreadable folder binding gave {turn:?}");
    Ok(())
}

/// A repository on disk with one file in it that no commit holds.
fn repository_with_a_file(folder: &std::path::Path) -> anyhow::Result<()> {
    let status = std::process::Command::new("git")
        .args(["init", "-q"])
        .current_dir(folder)
        .status()?;
    anyhow::ensure!(status.success(), "git init failed");
    std::fs::write(folder.join("a.txt"), "first line\nsecond line\n")?;
    Ok(())
}

/// A review of the repository's uncommitted files, and a thread of its folder
/// bound to it. Returns the review's id.
async fn review_thread(
    container: &Container,
    db: &Database,
    repository: &std::path::Path,
) -> anyhow::Result<String> {
    repository_with_a_file(repository)?;
    let root = std::fs::canonicalize(repository)?
        .to_string_lossy()
        .into_owned();
    let review = container
        .git_review()
        .create(&root, ComparisonSpec::Uncommitted { untracked: true }, None)
        .await?;
    let mut tx = db.begin_write().await?;
    sqlx::query(
        "INSERT INTO conversations (id,title,explorer_root,review_id) VALUES ('review-thread','review',?,?)",
    )
    .bind(&root)
    .bind(&review.id)
    .execute(&mut *tx)
    .await.map_err(sourcework_runtime::persistence::PersistenceError::from)?;
    tx.commit().await?;
    Ok(review.id)
}

/// A thread bound to a review reads the review beside its folder: the
/// review's tools and the folder's, the review's policy, and a block that has
/// both.
#[tokio::test]
async fn a_review_s_thread_gets_the_review_turn_over_its_folder() -> anyhow::Result<()> {
    let data = tempfile::tempdir()?;
    let repository = tempfile::tempdir()?;
    let (container, db) = container_with_chats(data.path()).await?;
    review_thread(&container, &db, repository.path()).await?;

    let review = container
        .chat_runtime()
        .turn_source("review-thread", &TurnFocus::default(), names())
        .await?
        .ok_or_else(|| anyhow::anyhow!("a review's thread reads its review"))?;

    for tool in [
        "review_files",
        "review_diff",
        "propose_comment",
        "read_file",
    ] {
        assert!(review.owns_tool(tool), "{tool}");
    }
    assert!(!review.owns_tool("search_course"));
    assert!(review.reads_only("review_diff") && review.reads_only("read_file"));
    assert!(!review.reads_only("propose_comment"));
    assert_eq!(review.policy().tool_rounds, 16);
    let block = review.context_block(8_000, true, None).await?.text();
    assert!(
        block.contains("Reviewing") && block.contains("a.txt") && block.contains("Top level:"),
        "the review's block comes with the folder's: {block}"
    );
    Ok(())
}

/// A review whose folder has gone cannot be read; the thread runs as it would
/// have before the review, and a thread of a folder that is gone is a plain
/// chat.
#[tokio::test]
async fn a_review_whose_repository_has_gone_runs_without_the_review() -> anyhow::Result<()> {
    let data = tempfile::tempdir()?;
    let parent = tempfile::tempdir()?;
    let repository = parent.path().join("project");
    std::fs::create_dir(&repository)?;
    let (container, db) = container_with_chats(data.path()).await?;
    review_thread(&container, &db, &repository).await?;
    std::fs::remove_dir_all(&repository)?;

    let turn = container
        .chat_runtime()
        .turn_source("review-thread", &TurnFocus::default(), names())
        .await?;

    assert!(
        turn.is_none(),
        "a folder that is gone gives neither a review nor a folder turn"
    );
    Ok(())
}

/// Deleting a review leaves its threads as the folder's own: they read the
/// folder, and no longer the review.
#[tokio::test]
async fn a_deleted_review_leaves_its_thread_a_folder_thread() -> anyhow::Result<()> {
    let data = tempfile::tempdir()?;
    let repository = tempfile::tempdir()?;
    let (container, db) = container_with_chats(data.path()).await?;
    let review = review_thread(&container, &db, repository.path()).await?;
    let deleter = container.thread_deleter();
    container
        .git_review()
        .delete(&deleter, &ReviewId::parse(&review)?, false)
        .await?;

    let folder = container
        .chat_runtime()
        .turn_source("review-thread", &TurnFocus::default(), names())
        .await?
        .ok_or_else(|| anyhow::anyhow!("the thread still reads its folder"))?;

    assert!(folder.owns_tool("read_file"));
    assert!(!folder.owns_tool("review_diff"));
    assert_eq!(folder.policy().tool_rounds, 10);
    Ok(())
}

#[tokio::test]
async fn deleting_a_conversation_cancels_research_jobs_and_cleans_tangent_subtree(
) -> anyhow::Result<()> {
    let data = tempfile::tempdir()?;
    let (container, db) = container_with_chats(data.path()).await?;

    let mut tx = db.begin_write().await?;
    sqlx::query(
        "INSERT INTO conversations (id, title, space_id, tangent_parent_id) \
         VALUES ('tangent-child', 'Child Tangent', 'space_general', 'plain')",
    )
    .execute(&mut *tx)
    .await
    .map_err(sourcework_runtime::persistence::PersistenceError::from)?;
    sqlx::query(
        "INSERT INTO conversations (id, title, space_id, tangent_parent_id) \
         VALUES ('tangent-grandchild', 'Grandchild Tangent', 'space_general', 'tangent-child')",
    )
    .execute(&mut *tx)
    .await
    .map_err(sourcework_runtime::persistence::PersistenceError::from)?;
    sqlx::query(
        "INSERT INTO documents (id, file_path, file_name, mime_type, size_bytes, modified_at, checksum, status, owner_conversation_id) \
         VALUES ('att-child', '/tmp/child.txt', 'child.txt', 'text/plain', 10, '2026-10-01T00:00:00Z', 'aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa', 'indexed', 'tangent-child')",
    )
    .execute(&mut *tx)
    .await
    .map_err(sourcework_runtime::persistence::PersistenceError::from)?;
    tx.commit().await?;

    // Queue pending deep-research jobs for both parent and grandchild tangent.
    for (subject, req) in [("plain", "req-parent"), ("tangent-grandchild", "req-grand")] {
        container
            .jobs()
            .submit(&sourcework_runtime::jobs::NewJob {
                kind: crate::features::conversation::chat::DEEP_RESEARCH.into(),
                subject_id: Some(subject.into()),
                operation_id: format!(
                    "{}:{req}",
                    crate::features::conversation::chat::DEEP_RESEARCH
                ),
                payload_hash: format!("hash-{req}"),
                requested: json!({ "conversationId": subject, "message": "test" }),
                progress_total: 4,
                message: "Waiting to research".into(),
            })
            .await?;
    }

    // Register in-flight turns on parent and child tangent.
    assert!(container
        .runtime()
        .turn_cancellation
        .begin_turn_within("turn-parent", "plain", None));
    assert!(container.runtime().turn_cancellation.begin_turn_within(
        "turn-child",
        "tangent-child",
        None
    ));

    container
        .thread_deleter()
        .delete_conversation("plain")
        .await?;

    assert!(container
        .runtime()
        .turn_cancellation
        .is_cancel_requested("turn-parent"));
    assert!(container
        .runtime()
        .turn_cancellation
        .is_cancel_requested("turn-child"));

    let live_jobs = container
        .jobs()
        .store()
        .live(crate::features::conversation::chat::DEEP_RESEARCH)
        .await?;
    assert!(
        live_jobs.is_empty(),
        "expected all subtree research jobs to be cancelled, found: {live_jobs:?}"
    );

    let mut read = db.begin_read().await?;
    let remaining_attachments: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM documents WHERE id = 'att-child'")
            .fetch_one(&mut *read)
            .await
            .map_err(sourcework_runtime::persistence::PersistenceError::from)?;
    read.commit().await?;
    assert_eq!(remaining_attachments, 0);

    Ok(())
}

fn names() -> std::sync::Arc<sourcework_core::application::services::model_contract::kept::TurnNames>
{
    std::sync::Arc::new(
        sourcework_core::application::services::model_contract::kept::TurnNames::unstored(),
    )
}
