//! Document references linked to a conversation.

use super::*;
use crate::conversation::repository::ConversationRepository;
use sourcework_core::domain::conversation::DocumentReference;
use sourcework_core::shared::persistence::Database;

#[tokio::test]
async fn test_add_document_reference() {
    let pool = create_test_pool().await;
    setup_schema(&pool).await;
    seed_documents(&pool, &["doc-123"]).await;
    let db = Database::new(pool.clone());
    let repo = ConversationRepository::new(db.clone());

    let conversation = repo.create_conversation("Test", None).await.unwrap();

    repo.add_document_references(
        &conversation.id.to_string(),
        &DocumentReference::in_order([("doc-123".into(), Some("chunk-456".into()), Some(0.95))]),
    )
    .await
    .unwrap();

    let refs = repo
        .get_document_references(&conversation.id.to_string())
        .await
        .unwrap();

    assert_eq!(refs.len(), 1);
    assert_eq!(refs[0].document_id, "doc-123");
    assert_eq!(refs[0].chunk_id, Some("chunk-456".to_string()));
    assert_eq!(refs[0].relevance_score, Some(0.95));
}

/// A passage a later turn finds again belongs to that later turn: the
/// follow-up picker reads the newest turn's references, and a chunk stuck at
/// its first-seen time would drop out of it.
#[tokio::test]
async fn referencing_a_chunk_again_moves_it_to_the_latest_turn() {
    let pool = create_test_pool().await;
    setup_schema(&pool).await;
    seed_documents(&pool, &["doc-a", "doc-b"]).await;
    let db = Database::new(pool.clone());
    let repo = ConversationRepository::new(db.clone());
    let id = repo
        .create_conversation("Test", None)
        .await
        .unwrap()
        .id
        .to_string();

    repo.add_document_references(
        &id,
        &DocumentReference::in_order([("doc-a".into(), Some("a1".into()), Some(0.9))]),
    )
    .await
    .unwrap();
    repo.add_document_references(
        &id,
        &DocumentReference::in_order([("doc-b".into(), Some("b1".into()), Some(0.5))]),
    )
    .await
    .unwrap();
    repo.add_document_references(
        &id,
        &DocumentReference::in_order([("doc-a".into(), Some("a1".into()), None)]),
    )
    .await
    .unwrap();

    let refs = repo.get_document_references(&id).await.unwrap();
    assert_eq!(refs.len(), 2);
    assert_eq!(refs[1].chunk_id.as_deref(), Some("a1"));
    assert_eq!(refs[1].relevance_score, Some(0.9));
}

/// What a turn found is linked at once. The follow-up picker reads it back best
/// first, a document deleted meanwhile must not take the others with it, and
/// every document linked is one of the space's.
#[tokio::test]
async fn a_turns_references_keep_their_order_and_leave_out_a_deleted_document() {
    let pool = create_test_pool().await;
    setup_schema(&pool).await;
    seed_documents(&pool, &["doc-a", "doc-b"]).await;
    let repo = ConversationRepository::new(Database::new(pool.clone()));
    let id = repo
        .create_conversation("Test", None)
        .await
        .unwrap()
        .id
        .to_string();
    let found = |passages: &[(&str, &str, f32)]| {
        DocumentReference::in_order(passages.iter().map(|(document, chunk, score)| {
            (document.to_string(), Some(chunk.to_string()), Some(*score))
        }))
    };

    let first = found(&[("doc-b", "b1", 0.9), ("doc-a", "a1", 0.8)]);
    assert_eq!(repo.add_document_references(&id, &first).await.unwrap(), 2);
    let second = found(&[
        ("doc-a", "a2", 0.7),
        ("deleted", "d1", 0.6),
        ("doc-b", "b1", 0.5),
        ("doc-a", "a3", 0.0),
    ]);
    assert_eq!(repo.add_document_references(&id, &second).await.unwrap(), 3);
    assert_eq!(repo.add_document_references(&id, &[]).await.unwrap(), 0);

    let linked: Vec<_> = repo
        .get_document_references(&id)
        .await
        .unwrap()
        .into_iter()
        .map(|reference| (reference.chunk_id.unwrap(), reference.relevance_score))
        .collect();
    assert_eq!(
        linked,
        [
            ("a1".to_string(), Some(0.8)),
            ("a2".to_string(), Some(0.7)),
            ("b1".to_string(), Some(0.5)),
            ("a3".to_string(), Some(0.0)),
        ]
    );
    let members: Vec<String> = sqlx::query_scalar(
        "SELECT document_id FROM document_space_memberships \
         WHERE space_id = 'space_general' ORDER BY document_id",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(members, ["doc-a", "doc-b"]);
}
