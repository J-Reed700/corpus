//! A memory saved on the Memory page is found by its meaning, not only by its
//! words.
use super::Container;
use crate::features::conversation::repository::ConversationRepository;
use crate::features::memory::commands::memory_create_impl;
use crate::features::memory::dto::MemoryCreateRequestDto;
use crate::infrastructure::persistence::database::{initialize_database, DatabaseConnection};
use lattice_core::application::ports::{EmbeddingPort, NoopHubSpokeTrigger};
use lattice_core::shared::error::Result;
use std::sync::Arc;
use std::time::Duration;

/// Finds every text about the same thing.
struct OneMeaning;

#[async_trait::async_trait]
impl EmbeddingPort for OneMeaning {
    async fn embed_single(&self, _: &str) -> Result<Vec<f32>> {
        Ok(vec![1.0, 0.0])
    }
    async fn embed_batch(&self, texts: &[String]) -> Result<Vec<Vec<f32>>> {
        Ok(texts.iter().map(|_| vec![1.0, 0.0]).collect())
    }
    fn dimension(&self) -> usize {
        2
    }
    fn model_identity(&self) -> String {
        "one-meaning".into()
    }
    async fn is_ready(&self) -> Result<bool> {
        Ok(true)
    }
}

#[tokio::test]
async fn a_memory_saved_on_the_memory_page_is_found_by_meaning() -> anyhow::Result<()> {
    let data = tempfile::tempdir()?;
    let database = DatabaseConnection::new(data.path().join("app.db")).await?;
    initialize_database(database.database()).await?;
    let db = database.database().clone();
    let container =
        Container::new(db.clone(), None, data.path().to_path_buf(), Arc::default()).await?;
    let embedder: Arc<dyn EmbeddingPort> = Arc::new(OneMeaning);
    let loaded = Arc::clone(&embedder);
    container
        .embedding_runtime()
        .get_or_load(|| async { Ok(loaded) })
        .await?;
    let mut tx = db.begin_write().await?;
    sqlx::query("INSERT INTO conversations (id, title) VALUES ('chat', 'chat')")
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;

    let saved = memory_create_impl(
        &db,
        &NoopHubSpokeTrigger,
        MemoryCreateRequestDto {
            text: "Allergic to peanuts".into(),
            kind: "user_fact".into(),
            scope: "personal".into(),
            space_id: None,
            folder_root: None,
            program_id: None,
            valid_from: None,
            valid_until: None,
        },
    )
    .await?;
    container.index_saved_memory(&saved.item_id).await;

    let chats = ConversationRepository::new(db).with_memory_embedding(Some(embedder));
    tokio::time::timeout(Duration::from_secs(30), async {
        while !chats
            .knowledge_semantic_scores("chat", "what can I cook tonight?")
            .await
            .contains_key(&saved.item_id)
        {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await?;
    Ok(())
}

#[tokio::test]
async fn accepted_hub_proposals_are_indexed_for_semantic_recall() -> anyhow::Result<()> {
    use crate::features::hub::commands::{
        hub_accept_owner_proposals_with_ids, hub_accept_proposal_impl,
    };
    use crate::features::hub::repository::{grant_store, proposal_store};
    use lattice_hub::domain::{
        ClientId, FactKind, FactScope, Grant, InstanceId, OperationId, Proposal, ProposalId,
        ProposalPayload, ProposalState, Provenance, Trust, Validity,
    };

    let data = tempfile::tempdir()?;
    let database = DatabaseConnection::new(data.path().join("app.db")).await?;
    initialize_database(database.database()).await?;
    let db = database.database().clone();
    let container =
        Container::new(db.clone(), None, data.path().to_path_buf(), Arc::default()).await?;
    let embedder: Arc<dyn EmbeddingPort> = Arc::new(OneMeaning);
    let loaded = Arc::clone(&embedder);
    container
        .embedding_runtime()
        .get_or_load(|| async { Ok(loaded) })
        .await?;
    let mut tx = db.begin_write().await?;
    sqlx::query("INSERT INTO conversations (id, title) VALUES ('chat', 'chat')")
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;

    let client = grant_store::create_client(&db, "Spoke", &Grant::owner_default()).await?;
    let cid = ClientId::new(client.id.as_str())?;
    let inst = InstanceId::new("spoke_inst")?;

    let make_proposal = |op: &str, trust: Trust, statement: &str| Proposal {
        id: ProposalId::new(format!("prop_{op}")).unwrap(),
        client_id: cid.clone(),
        operation_id: OperationId::new(op).unwrap(),
        payload: ProposalPayload::Remember {
            statement: statement.into(),
            kind: FactKind::UserFact,
            scope: FactScope::Personal,
            validity: Validity::default(),
            evidence: vec![],
        },
        provenance: Provenance {
            instance: inst.clone(),
            client: Some(cid.clone()),
            trust,
            observed_at: chrono::Utc::now(),
        },
        evidence_trust: trust,
        state: ProposalState::Pending,
        created_at: chrono::Utc::now(),
        decided_at: None,
    };

    proposal_store::enqueue_proposal(
        &db,
        &make_proposal("single", Trust::Client, "Single accepted client fact"),
    )
    .await?;
    proposal_store::enqueue_proposal(
        &db,
        &make_proposal("bulk", Trust::Owner, "Bulk accepted owner fact"),
    )
    .await?;

    // Single accept + index.
    let single = hub_accept_proposal_impl(&db, "prop_single".into()).await?;
    let single_id = single.memory_id.expect("single accept creates a memory");
    container.index_saved_memory(&single_id).await;

    // Bulk owner accept + index.
    let (bulk, bulk_ids) = hub_accept_owner_proposals_with_ids(&db).await?;
    assert_eq!(bulk.accepted_count, 1);
    assert_eq!(bulk_ids.len(), 1);
    let bulk_id = bulk_ids[0].clone();
    container.index_saved_memory(&bulk_id).await;

    let chats = ConversationRepository::new(db).with_memory_embedding(Some(embedder));
    tokio::time::timeout(Duration::from_secs(30), async {
        loop {
            let scores = chats
                .knowledge_semantic_scores("chat", "tell me my facts")
                .await;
            if scores.contains_key(&single_id) && scores.contains_key(&bulk_id) {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await?;
    Ok(())
}
