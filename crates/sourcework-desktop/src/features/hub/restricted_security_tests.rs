//! Security regression tests for Memory Hub `restricted` sensitivity isolation
//! across Hub write/import/proposal paths and Spoke uplink settings.

use crate::features::hub::repository::{
    ingest_repo::{self, AdoptDocumentParams},
    ledger_apply, proposal_store, pull_sync_store, spoke_store, staging_store,
};
use chrono::Utc;
use sha2::{Digest, Sha256};
use sourcework_core::domain::knowledge_command::KnowledgeCommand;
use sourcework_core::shared::error::AppError;
use sourcework_core::shared::persistence::Database;
use sourcework_core::shared::testing::sqlite::migrated_in_memory;
use sourcework_hub::domain::{
    AcceptedChange, Capability, CapabilitySet, ClientId, Denied, FactKind, FactScope, Grant,
    HubError, InstanceId, OperationId, Principal, Proposal, ProposalId, ProposalPayload,
    ProposalState, Provenance, Trust, Validity, VaultId, VaultSelector,
};
use sourcework_hub::policy::{Policy, Stage, WriteScope};
use sqlx::SqlitePool;

async fn db() -> (Database, SqlitePool) {
    let pool = migrated_in_memory().await.unwrap();
    (Database::new(pool.clone()), pool)
}

async fn insert_space(pool: &SqlitePool, id: &str, name: &str, sensitivity: &str) {
    sqlx::query(
        "INSERT INTO conversation_spaces (id, name, sensitivity, created_at, updated_at) \
         VALUES (?, ?, ?, '2026-12-01T00:00:00Z', '2026-12-01T00:00:00Z')",
    )
    .bind(id)
    .bind(name)
    .bind(sensitivity)
    .execute(pool)
    .await
    .unwrap();
}

async fn insert_doc(pool: &SqlitePool, id: &str, path: &str, name: &str, sha: &str, size: i64) {
    sqlx::query(
        "INSERT INTO documents \
            (id, file_path, file_name, size_bytes, modified_at, checksum, status, owner_conversation_id) \
         VALUES (?, ?, ?, ?, '2026-12-01T00:00:00Z', ?, 'indexed', NULL)",
    )
    .bind(id)
    .bind(path)
    .bind(name)
    .bind(size)
    .bind(sha)
    .execute(pool)
    .await
    .unwrap();
}

async fn link_doc_space(pool: &SqlitePool, doc_id: &str, space_id: &str) {
    sqlx::query("INSERT INTO document_space_memberships (document_id, space_id) VALUES (?, ?)")
        .bind(doc_id)
        .bind(space_id)
        .execute(pool)
        .await
        .unwrap();
}

fn write_scope_for(vaults: VaultSelector) -> WriteScope {
    let client_id = ClientId::new("spoke-sec").unwrap();
    let grant = Grant::builder()
        .write_vaults(vaults)
        .capabilities(CapabilitySet::single(Capability::Import))
        .build()
        .unwrap();
    let principal = Principal::from_authenticated(client_id, grant);
    Policy::new()
        .permit::<Stage>(&principal, &())
        .unwrap()
        .scope()
        .clone()
}

fn sha_hex(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

#[tokio::test]
async fn hub_blob_presence_and_import_exclude_restricted_and_multispace_restricted_docs() {
    let (database, pool) = db().await;
    insert_space(&pool, "sp_work", "Work", "personal").await;
    insert_space(&pool, "sp_restricted", "Secrets", "restricted").await;

    let sha_single = sha_hex(b"single-restricted-secret");
    let sha_multi = sha_hex(b"multi-space-restricted-secret");
    let sha_unfiled = sha_hex(b"unfiled-secret");

    insert_doc(
        &pool,
        "doc_r1",
        "/cas/r1/sec.pdf",
        "sec.pdf",
        &sha_single,
        42,
    )
    .await;
    link_doc_space(&pool, "doc_r1", "sp_restricted").await;

    insert_doc(
        &pool,
        "doc_r2",
        "/cas/r2/mix.pdf",
        "mix.pdf",
        &sha_multi,
        84,
    )
    .await;
    link_doc_space(&pool, "doc_r2", "sp_work").await;
    link_doc_space(&pool, "doc_r2", "sp_restricted").await;

    insert_doc(
        &pool,
        "doc_unfiled",
        "/cas/r3/unfiled.pdf",
        "unfiled.pdf",
        &sha_unfiled,
        16,
    )
    .await;

    let scope_all = write_scope_for(VaultSelector::all());
    let scope_work = write_scope_for(VaultSelector::only([VaultId::new("sp_work").unwrap()]));

    // 1. `find_doc_blob_in_write_vaults` must hide both single-space and multi-space restricted docs.
    assert_eq!(
        staging_store::find_doc_blob_in_write_vaults(&database, &sha_single, &scope_all)
            .await
            .unwrap(),
        None
    );
    assert_eq!(
        staging_store::find_doc_blob_in_write_vaults(&database, &sha_multi, &scope_all)
            .await
            .unwrap(),
        None
    );
    assert_eq!(
        staging_store::find_doc_blob_in_write_vaults(&database, &sha_multi, &scope_work)
            .await
            .unwrap(),
        None
    );

    // 2. `find_existing_document_for_import` must hide both single-space and multi-space restricted docs.
    assert_eq!(
        ingest_repo::find_existing_document_for_import(&database, &sha_single, None, &scope_all)
            .await
            .unwrap(),
        None
    );
    assert_eq!(
        ingest_repo::find_existing_document_for_import(
            &database,
            &sha_single,
            Some("sp_restricted"),
            &scope_all,
        )
        .await
        .unwrap(),
        None
    );
    assert_eq!(
        ingest_repo::find_existing_document_for_import(
            &database,
            &sha_multi,
            Some("sp_work"),
            &scope_work,
        )
        .await
        .unwrap(),
        None
    );

    // 3. Unfiled docs become invisible when default_sensitivity is `restricted`.
    sqlx::query("UPDATE hub_scope_state SET default_sensitivity = 'restricted' WHERE id = 1")
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(
        staging_store::find_doc_blob_in_write_vaults(&database, &sha_unfiled, &scope_all)
            .await
            .unwrap(),
        None
    );
    assert_eq!(
        ingest_repo::find_existing_document_for_import(&database, &sha_unfiled, None, &scope_all)
            .await
            .unwrap(),
        None
    );
    sqlx::query("UPDATE hub_scope_state SET default_sensitivity = 'personal' WHERE id = 1")
        .execute(&pool)
        .await
        .unwrap();

    // 4. `adopt_document_tx` rejects targeting a `restricted` vault directly.
    let target_restricted_params = AdoptDocumentParams {
        document_id: "new_doc_1".into(),
        sha256: sha_hex(b"fresh-doc"),
        library_path: "/cas/fresh/a.txt".into(),
        filename: "a.txt".into(),
        mime_type: Some("text/plain".into()),
        size_bytes: 9,
        source_url: None,
        target_vault: Some("sp_restricted".into()),
        origin_instance: InstanceId::new("hub-sec").unwrap(),
        client_id: ClientId::new("spoke-sec").unwrap(),
        trust: Trust::Client,
    };
    let err = ingest_repo::adopt_document_tx(&database, &target_restricted_params, &scope_all)
        .await
        .unwrap_err();
    assert!(matches!(err, HubError::Denied(Denied::ForbiddenVault(_))));

    // 5. `adopt_document_tx` with `VaultSelector::All` fails closed on checksum collision with
    //    either a single-space restricted doc or a multi-space restricted doc.
    for (collision_sha, target) in [
        (&sha_single, Some("sp_work")),
        (&sha_multi, Some("sp_work")),
    ] {
        let params = AdoptDocumentParams {
            document_id: "probe_doc".into(),
            sha256: collision_sha.clone(),
            library_path: "/cas/probe/p.pdf".into(),
            filename: "p.pdf".into(),
            mime_type: None,
            size_bytes: 42,
            source_url: None,
            target_vault: target.map(str::to_owned),
            origin_instance: InstanceId::new("hub-sec").unwrap(),
            client_id: ClientId::new("spoke-sec").unwrap(),
            trust: Trust::Client,
        };
        let err = ingest_repo::adopt_document_tx(&database, &params, &scope_all)
            .await
            .unwrap_err();
        assert!(matches!(err, HubError::Denied(Denied::NoWriteAccess)));
    }

    let leaked: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM document_space_memberships \
         WHERE document_id = 'doc_r1' AND space_id = 'sp_work'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(leaked, 0);
}

#[tokio::test]
async fn hub_proposals_and_ledger_apply_reject_restricted_targets() {
    let (database, pool) = db().await;
    insert_space(&pool, "sp_restricted", "Secrets", "restricted").await;

    let client_id = ClientId::new("spoke-mem").unwrap();
    let proposal = Proposal {
        id: ProposalId::new("prop_restr_1").unwrap(),
        client_id: client_id.clone(),
        operation_id: OperationId::new("op_restr_1").unwrap(),
        payload: ProposalPayload::Remember {
            statement: "Do not allow into restricted space".into(),
            kind: FactKind::Decision,
            scope: FactScope::Space(VaultId::new("sp_restricted").unwrap()),
            validity: Validity::default(),
            evidence: Vec::new(),
        },
        provenance: Provenance {
            instance: InstanceId::new("spoke-1").unwrap(),
            client: Some(client_id.clone()),
            trust: Trust::Client,
            observed_at: Utc::now(),
        },
        evidence_trust: Trust::Untrusted,
        state: ProposalState::Pending,
        created_at: Utc::now(),
        decided_at: None,
    };

    let err = proposal_store::enqueue_proposal(&database, &proposal)
        .await
        .unwrap_err();
    assert!(matches!(err, HubError::Denied(Denied::ForbiddenVault(_))));

    let change = AcceptedChange {
        client_id: client_id.clone(),
        operation_id: OperationId::new("op_restr_auto").unwrap(),
        statement: "Auto-apply into restricted space must fail".into(),
        kind: FactKind::Decision,
        scope: FactScope::Space(VaultId::new("sp_restricted").unwrap()),
        validity: Validity::default(),
        evidence: Vec::new(),
        provenance: Provenance {
            instance: InstanceId::new("spoke-1").unwrap(),
            client: Some(client_id),
            trust: Trust::Client,
            observed_at: Utc::now(),
        },
    };
    let err = proposal_store::apply_accepted_change(
        &database,
        &change,
        &InstanceId::new("hub-1").unwrap(),
    )
    .await
    .unwrap_err();
    assert!(matches!(err, HubError::Denied(Denied::ForbiddenVault(_))));

    // Direct ledger_apply mutation against a memory inside a restricted conversation must fail.
    sqlx::query(
        "INSERT INTO conversations (id, title, space_id, created_at, updated_at, message_count, total_tokens) \
         VALUES ('conv_restr', 'Private', 'sp_restricted', '2026-12-01T00:00:00Z', '2026-12-01T00:00:00Z', 0, 0)",
    )
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO conversation_memory_items \
            (id, conversation_id, kind, label, state, created_at_sequence, changed_at_sequence, created_at, updated_at) \
         VALUES ('mem_restr_1', 'conv_restr', 'decision', 'Secret decision', 'active', 1, 1, \
                 '2026-12-01T00:00:00Z', '2026-12-01T00:00:00Z')",
    )
    .execute(&pool)
    .await
    .unwrap();

    let mut tx = database.begin_write().await.unwrap();
    let err = ledger_apply::apply_knowledge_command_tx(
        &mut tx,
        &KnowledgeCommand::Forget {
            memory_id: "mem_restr_1".into(),
        },
        "2026-12-01T01:00:00Z",
        None,
    )
    .await
    .unwrap_err();
    assert!(matches!(err, HubError::Denied(Denied::NoWriteAccess)));
}

#[tokio::test]
async fn a_restricted_space_is_neither_enabled_nor_mapped_for_uplink() {
    let (database, pool) = db().await;
    insert_space(&pool, "sp_restricted", "Secrets", "restricted").await;

    let err = spoke_store::set_uplink_space_mapping(&database, "sp_restricted", true, None)
        .await
        .unwrap_err();
    assert!(matches!(err, AppError::InvalidInput(_)));
    let err =
        spoke_store::set_uplink_space_mapping(&database, "sp_restricted", false, Some("remote"))
            .await
            .unwrap_err();
    assert!(matches!(err, AppError::InvalidInput(_)));
    // Disabling a restricted space with no remote mapping remains allowed.
    spoke_store::set_uplink_space_mapping(&database, "sp_restricted", false, None)
        .await
        .unwrap();
}

/// Restricted keeps a space's contents from leaving this device. Memories the
/// user's own Hub sends for it still arrive, and the rest of their page with them.
#[tokio::test]
async fn a_pull_adds_memories_to_a_space_restricted_on_this_device() {
    let (database, pool) = db().await;
    insert_space(&pool, "sp_restricted", "Secrets", "restricted").await;
    let entry = |id: &str, scope_kind: &str, vault_id: Option<&str>| {
        pull_sync_store::RemoteMemorySyncEntry {
            id: id.into(),
            statement: format!("Statement of {id}"),
            kind: "user_fact".into(),
            scope_kind: scope_kind.into(),
            vault_id: vault_id.map(str::to_owned),
            status: "active".into(),
            valid_from: None,
            valid_until: None,
            verified_at: None,
            origin_operation_id: None,
            created_at: "2026-12-01T00:00:00.000Z".into(),
            updated_at: "2026-12-10T00:00:00.000Z".into(),
        }
    };

    let counts = pull_sync_store::reconcile_memory_page(
        &database,
        "hub-1",
        &[
            entry("hub_m_1", "space", Some("sp_restricted")),
            entry("hub_m_2", "personal", None),
        ],
        None,
        true,
    )
    .await
    .unwrap();
    assert_eq!(counts.synced, 2);

    let (label, sensitivity): (String, String) = sqlx::query_as(
        "SELECT i.label, s.sensitivity \
         FROM conversation_memory_items i \
         JOIN conversation_memory_attributes a ON a.item_id = i.id \
         JOIN conversation_spaces s ON s.id = a.scope_key \
         WHERE s.id = 'sp_restricted'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(label, "Statement of hub_m_1");
    assert_eq!(sensitivity, "restricted");
}
