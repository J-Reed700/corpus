//! Seeing which project or course a memory is shared with, and choosing another.
use super::*;
use crate::features::conversation::repository::ConversationRepository;

async fn list_folder(pool: &SqlitePool, root: &str, name: &str) {
    sqlx::query(
        "INSERT INTO explorer_folders (root, name, added_at, last_opened_at) \
         VALUES (?, ?, '2026-12-01T00:00:00Z', '2026-12-01T00:00:00Z')",
    )
    .bind(root)
    .bind(name)
    .execute(pool)
    .await
    .unwrap();
}

/// A chat beside `root` in the Explorer.
async fn folder_chat(pool: &SqlitePool, id: &str, root: &str) {
    insert_chat(pool, id, "space_general").await;
    sqlx::query("UPDATE conversations SET explorer_root = ? WHERE id = ?")
        .bind(root)
        .bind(id)
        .execute(pool)
        .await
        .unwrap();
}

async fn course(pool: &SqlitePool, id: &str, title: &str) {
    sqlx::query(
        "INSERT INTO learning_programs \
            (id, title, goal, status, revision, prior_knowledge, minutes_per_session, model_name, created_at) \
         VALUES (?, ?, 'Learn it', 'active', 1, '', 30, 'test', 1)",
    )
    .bind(id)
    .bind(title)
    .execute(pool)
    .await
    .unwrap();
}

/// Two projects, a folder inside the first, a chat on each and a plain chat.
async fn projects() -> (Database, SqlitePool) {
    let (db, pool) = setup().await;
    list_folder(&pool, "/work/sourcework", "Sourcework").await;
    list_folder(&pool, "/work/sourcework/web", "Web").await;
    list_folder(&pool, "/work/other", "Other").await;
    folder_chat(&pool, "sourcework", "/work/sourcework").await;
    folder_chat(&pool, "web", "/work/sourcework/web").await;
    folder_chat(&pool, "other", "/work/other").await;
    insert_chat(&pool, "plain", "space_general").await;
    (db, pool)
}

async fn share_with_folder(db: &Database, id: &str, root: &str) -> Result<()> {
    let mut request = command("scope", id);
    request.scope = Some("folder".into());
    request.folder_root = Some(root.into());
    commands::memory_apply_command_impl(db, &NoopHubSpokeTrigger, request)
        .await
        .map(|_| ())
}

async fn readable_in(db: &Database, chat: &str) -> HashSet<String> {
    ConversationRepository::new(db.clone())
        .list_knowledge(chat, 0, false)
        .await
        .unwrap()
        .items
        .into_iter()
        .map(|item| item.id)
        .collect()
}

fn project(item: &MemoryCatalogItemDto) -> (&str, Option<&str>, Option<&str>) {
    (
        item.scope.as_str(),
        item.folder_root.as_deref(),
        item.folder_name.as_deref(),
    )
}

#[tokio::test]
async fn a_memory_names_the_project_it_is_shared_with() {
    let (db, pool) = projects().await;
    insert_chat_memory(&pool, "top", "sourcework", "preference").await;
    insert_chat_memory(&pool, "inner", "web", "preference").await;
    insert_chat_memory(&pool, "private", "sourcework", "decision").await;

    let sourcework = ("folder", Some("/work/sourcework"), Some("Sourcework"));
    assert_eq!(project(&item(&db, "top").await), sourcework);
    // A folder inside a project shares with the whole project.
    assert_eq!(project(&item(&db, "inner").await), sourcework);
    assert_eq!(
        project(&item(&db, "private").await),
        ("conversation", None, None)
    );
}

#[tokio::test]
async fn projects_are_counted_and_filtered_like_spaces() {
    let (db, pool) = projects().await;
    folder_chat(&pool, "unlisted", "/tmp/scratch").await;
    insert_chat_memory(&pool, "top", "sourcework", "preference").await;
    insert_chat_memory(&pool, "inner", "web", "preference").await;
    insert_chat_memory(&pool, "scratch", "unlisted", "preference").await;

    let counts = commands::memory_get_summary_counts_impl(&db).await.unwrap();
    let by_folder: Vec<_> = counts
        .by_folder
        .iter()
        .map(|f| (f.name.as_str(), f.root.as_str(), f.active_count))
        .collect();
    assert_eq!(
        by_folder,
        [
            ("Other", "/work/other", 0),
            ("scratch", "/tmp/scratch", 1),
            ("Sourcework", "/work/sourcework", 2),
        ]
    );

    // The pickers offer the Explorer's projects, in the same order, without counting.
    let targets = commands::memory_list_targets_impl(&db).await.unwrap();
    let folders: Vec<_> = targets
        .folders
        .iter()
        .map(|f| (f.name.as_str(), f.root.as_str()))
        .collect();
    assert_eq!(
        folders,
        [("Other", "/work/other"), ("Sourcework", "/work/sourcework")]
    );

    let shared_with = |root: &str| MemoryCatalogRequestDto {
        folder_root: Some(root.into()),
        ..Default::default()
    };
    assert_eq!(
        list_ids(&db, shared_with("/work/sourcework")).await,
        ids(&["top", "inner"])
    );
    assert_eq!(list_ids(&db, shared_with("/work/other")).await, ids(&[]));
    assert_eq!(
        list_ids(&db, shared_with("/tmp/scratch")).await,
        ids(&["scratch"])
    );
}

#[tokio::test]
async fn a_memory_can_be_moved_to_another_project_and_back() {
    let (db, pool) = projects().await;
    folder_chat(&pool, "sourcework_two", "/work/sourcework").await;
    insert_chat_memory(&pool, "fact", "sourcework", "preference").await;
    assert!(readable_in(&db, "sourcework_two").await.contains("fact"));
    assert!(!readable_in(&db, "other").await.contains("fact"));

    share_with_folder(&db, "fact", "/work/other").await.unwrap();
    assert_eq!(
        project(&item(&db, "fact").await),
        ("folder", Some("/work/other"), Some("Other"))
    );
    assert!(readable_in(&db, "other").await.contains("fact"));
    assert!(!readable_in(&db, "sourcework_two").await.contains("fact"));
    assert!(!readable_in(&db, "plain").await.contains("fact"));

    // Naming a folder inside a project shares with the project, as chats read it.
    share_with_folder(&db, "fact", "/work/sourcework/web")
        .await
        .unwrap();
    assert_eq!(
        project(&item(&db, "fact").await),
        ("folder", Some("/work/sourcework"), Some("Sourcework"))
    );
    assert!(readable_in(&db, "sourcework_two").await.contains("fact"));
    assert!(!readable_in(&db, "other").await.contains("fact"));
}

#[tokio::test]
async fn a_memory_typed_on_the_page_can_belong_to_a_project_or_a_course() {
    let (db, pool) = projects().await;
    course(&pool, "rust", "Rust").await;
    insert_chat(&pool, "tutor", "space_general").await;
    sqlx::query("UPDATE conversations SET program_id = 'rust' WHERE id = 'tutor'")
        .execute(&pool)
        .await
        .unwrap();
    let remember = |scope: &str, folder: Option<&str>, course: Option<&str>| {
        commands::memory_create_impl(
            &db,
            &NoopHubSpokeTrigger,
            MemoryCreateRequestDto {
                text: format!("Typed for a {scope}"),
                kind: "decision".into(),
                scope: scope.into(),
                space_id: None,
                folder_root: folder.map(str::to_owned),
                program_id: course.map(str::to_owned),
                valid_from: None,
                valid_until: None,
            },
        )
    };
    let in_folder = remember("folder", Some("/work/other"), None)
        .await
        .unwrap()
        .item_id;
    let in_course = remember("course", None, Some("rust"))
        .await
        .unwrap()
        .item_id;

    assert_eq!(readable_in(&db, "other").await, ids(&[&in_folder]));
    assert_eq!(readable_in(&db, "tutor").await, ids(&[&in_course]));
    assert!(readable_in(&db, "plain").await.is_empty());

    let shown = item(&db, &in_course).await;
    assert_eq!(shown.program_title.as_deref(), Some("Rust"));
    let counts = commands::memory_get_summary_counts_impl(&db).await.unwrap();
    assert_eq!(counts.by_course[0].active_count, 1);
    let of_course = MemoryCatalogRequestDto {
        program_id: Some("rust".into()),
        ..Default::default()
    };
    assert_eq!(list_ids(&db, of_course).await, ids(&[&in_course]));

    folder_chat(&pool, "unlisted_chat", "/tmp/removed").await;
    for refused in [
        remember("folder", Some("/work/nowhere"), None).await,
        remember("folder", Some("/tmp/removed"), None).await,
        remember("folder", None, None).await,
        remember("course", None, Some("gone")).await,
    ] {
        assert!(matches!(refused, Err(AppError::InvalidInput(_))));
    }
    insert_chat_memory(&pool, "movable", "plain", "preference").await;
    assert!(matches!(
        share_with_folder(&db, "movable", "/tmp/removed").await,
        Err(AppError::InvalidInput(_))
    ));
}

#[tokio::test]
async fn sharing_with_a_folder_outlives_its_place_in_the_list() {
    let (db, pool) = projects().await;
    insert_chat_memory(&pool, "fact", "plain", "preference").await;
    list_folder(&pool, "/code/app", "App").await;
    share_with_folder(&db, "fact", "/code/app").await.unwrap();

    // The folder goes, and the one around it is added instead.
    sqlx::query("DELETE FROM explorer_folders WHERE root = '/code/app'")
        .execute(&pool)
        .await
        .unwrap();
    list_folder(&pool, "/code", "Code").await;
    folder_chat(&pool, "code", "/code").await;

    assert_eq!(
        project(&item(&db, "fact").await),
        ("folder", Some("/code"), Some("Code"))
    );
    assert!(readable_in(&db, "code").await.contains("fact"));
}

#[tokio::test]
async fn a_memory_says_which_chat_it_was_learned_in_even_once_corrected() {
    let (db, pool) = projects().await;
    insert_chat_memory(&pool, "fact", "web", "preference").await;
    let mut request = command("correct", "fact");
    request.text = Some("Prefers coffee".into());
    let corrected = commands::memory_apply_command_impl(&db, &NoopHubSpokeTrigger, request)
        .await
        .unwrap()
        .item_id;
    let typed = create(&db, "Works remotely", "personal", None).await;

    for id in ["fact", corrected.as_str()] {
        let source = commands::memory_get_detail_impl(&db, id.to_owned())
            .await
            .unwrap()
            .source
            .unwrap();
        assert_eq!(source.conversation_id, "web", "{id}");
        assert_eq!(source.folder_root.as_deref(), Some("/work/sourcework/web"));
        assert_eq!(source.folder_name.as_deref(), Some("Web"));
    }
    let typed = commands::memory_get_detail_impl(&db, typed).await.unwrap();
    assert!(typed.source.is_none());
}

#[tokio::test]
async fn a_chat_on_a_folder_off_the_list_reads_no_project_inside_it() {
    let (db, pool) = projects().await;
    // Opened once and taken off the list; the projects inside it are still on it.
    folder_chat(&pool, "broad", "/work").await;
    insert_chat_memory(&pool, "inside", "sourcework", "preference").await;
    insert_chat_memory(&pool, "own", "broad", "preference").await;

    let readable = readable_in(&db, "broad").await;
    assert!(readable.contains("own") && !readable.contains("inside"));
    let readable = readable_in(&db, "web").await;
    assert!(readable.contains("inside") && !readable.contains("own"));
    assert_eq!(
        project(&item(&db, "inside").await),
        ("folder", Some("/work/sourcework"), Some("Sourcework"))
    );
}

#[tokio::test]
async fn a_memory_of_a_code_tangent_names_the_review_it_is_shown_in() {
    let (db, pool) = projects().await;
    folder_chat(&pool, "thread", "/work/sourcework").await;
    folder_chat(&pool, "tangent", "/work/sourcework").await;
    for sql in [
        "INSERT INTO git_reviews (id, root, title, comparison_json, created_at, updated_at) \
         VALUES ('review', '/work/sourcework', 'Review', '{}', 1, 1)",
        "UPDATE conversations SET review_id = 'review' WHERE id = 'thread'",
        "UPDATE conversations SET tangent_parent_id = 'thread' WHERE id = 'tangent'",
    ] {
        sqlx::query(sql).execute(&pool).await.unwrap();
    }
    insert_chat_memory(&pool, "fact", "tangent", "preference").await;

    let review = || async {
        commands::memory_get_detail_impl(&db, "fact".into())
            .await
            .unwrap()
            .source
            .unwrap()
            .review_id
    };
    assert_eq!(review().await.as_deref(), Some("review"));
    // Made a conversation of its own, it is an Explorer thread of the folder.
    sqlx::query("UPDATE conversations SET tangent_parent_id = NULL WHERE id = 'tangent'")
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(review().await, None);
}

#[tokio::test]
async fn every_count_is_how_many_memories_its_view_lists() {
    let (db, pool) = projects().await;
    insert_space(&pool, "sp_work", "Work", "personal").await;
    insert_chat(&pool, "work", "sp_work").await;
    course(&pool, "rust", "Rust").await;
    insert_chat_memory(&pool, "inner", "web", "preference").await;
    insert_chat_memory(&pool, "in_space", "work", "preference").await;
    insert_chat_memory(&pool, "private", "work", "decision").await;
    let day = |days: i64| (chrono::Utc::now() + chrono::Duration::days(days)).to_rfc3339();
    // (scope, course, from, until): current, about to expire, expired and not yet begun.
    for (n, (scope, course, from, until)) in [
        ("personal", None, None, None),
        ("personal", None, None, Some(day(3))),
        ("personal", None, None, Some(day(90))),
        ("personal", None, Some(day(-9)), Some(day(-2))),
        ("personal", None, Some(day(5)), None),
        ("course", Some("rust"), None, Some(day(2))),
    ]
    .into_iter()
    .enumerate()
    {
        commands::memory_create_impl(
            &db,
            &NoopHubSpokeTrigger,
            MemoryCreateRequestDto {
                text: format!("Typed memory {n}"),
                kind: "user_fact".into(),
                scope: scope.into(),
                space_id: None,
                folder_root: None,
                program_id: course.map(str::to_owned),
                valid_from: from,
                valid_until: until,
            },
        )
        .await
        .unwrap();
    }

    let counts = commands::memory_get_summary_counts_impl(&db).await.unwrap();
    let all = MemoryCatalogRequestDto::default;
    let lifecycle = |name: &str| MemoryCatalogRequestDto {
        lifecycle: Some(name.into()),
        ..all()
    };
    let work = counts.by_space.iter().find(|s| s.space_id == "sp_work");
    let sourcework = counts
        .by_folder
        .iter()
        .find(|f| f.root == "/work/sourcework");
    for (view, count, request) in [
        ("active", counts.active, lifecycle("active")),
        (
            "unchecked",
            counts.needs_verification,
            lifecycle("needs_verification"),
        ),
        ("expiring", counts.expiring_soon, lifecycle("expiring_soon")),
        ("archived", counts.archived, lifecycle("archived")),
        (
            "personal",
            counts.personal,
            MemoryCatalogRequestDto {
                scope: Some("personal".into()),
                ..lifecycle("active")
            },
        ),
        (
            "space",
            work.unwrap().active_count,
            MemoryCatalogRequestDto {
                space_id: Some("sp_work".into()),
                ..lifecycle("active")
            },
        ),
        (
            "project",
            sourcework.unwrap().active_count,
            MemoryCatalogRequestDto {
                folder_root: Some("/work/sourcework".into()),
                ..lifecycle("active")
            },
        ),
        (
            "course",
            counts.by_course[0].active_count,
            MemoryCatalogRequestDto {
                program_id: Some("rust".into()),
                ..lifecycle("active")
            },
        ),
    ] {
        let listed = list_ids(&db, request).await.len();
        assert!(listed > 0, "{view} should have something to count");
        assert_eq!(count as usize, listed, "{view}");
    }
}
