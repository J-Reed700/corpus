//! Tauri commands for corpus-shape clustering.
//!
//! - `cluster_vault_run` — runs + persists. Returns a summary DTO.
//! - `list_clusters`     — returns the most recent run's cluster list.
//!   This is a cheap, read-only operation.
//!
//! Both are explicit / user-triggered. Nothing here runs on ingest or
//! a timer.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use tauri::State;

use sourcework_core::application::ports::llm_port::OptionalLlmLoader;
use sourcework_core::application::ports::{
    ChunkRepositoryPort, DocumentRepository, DocumentRepositoryPort, EmbeddingRepositoryPort,
    LLMPort,
};
use sourcework_core::shared::error::Result;
use sourcework_core::shared::ipc::ApiError;
use sourcework_index::corpus_shape::entity::{Cluster, ClusterRun};
use sourcework_index::corpus_shape::labeling::RepresentativeDoc;
use sourcework_index::corpus_shape::repository::SqliteClusterRepository;
use sourcework_index::corpus_shape::use_cases::{
    run_clustering::DocumentContentPreviewPort, ProgressSink, RunClusteringUseCase,
};
use sourcework_runtime::persistence::Database;

/// Narrow Tauri state for corpus-shape commands.
#[derive(Clone)]
pub struct CorpusShapeState {
    pub database: Database,
    pub document_repository: Arc<dyn DocumentRepository>,
    pub chunk_repository: Arc<dyn ChunkRepositoryPort>,
    pub embedding_repository: Arc<dyn EmbeddingRepositoryPort>,
    pub utility_llm_loader: OptionalLlmLoader,
}

impl CorpusShapeState {
    pub fn new(
        database: Database,
        document_repository: Arc<dyn DocumentRepository>,
        chunk_repository: Arc<dyn ChunkRepositoryPort>,
        embedding_repository: Arc<dyn EmbeddingRepositoryPort>,
        utility_llm_loader: OptionalLlmLoader,
    ) -> Self {
        Self {
            database,
            document_repository,
            chunk_repository,
            embedding_repository,
            utility_llm_loader,
        }
    }
}

/// Summary of a cluster run for UI consumption.
#[derive(Debug, Clone, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ClusterRunDto {
    pub run_id: String,
    pub ran_at: String,
    pub doc_count: i64,
    pub cluster_count: i64,
    pub noise_count: i64,
    pub duration_ms: i64,
    pub llm_calls: i64,
}

/// Summary of a cluster for list views. Centroid + full member list are
/// intentionally omitted — those are internal.
#[derive(Debug, Clone, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ClusterDto {
    pub id: String,
    pub label: String,
    pub description: Option<String>,
    pub member_count: i64,
    pub sample_titles: Vec<String>,
    pub label_source: String,
    pub inherited_from_cluster_id: Option<String>,
    /// Member ids, so the Library can scope its list to a theme without a
    /// second round trip.
    pub member_document_ids: Vec<String>,
}

#[tauri::command]
#[specta::specta]
pub async fn cluster_vault_run<R: tauri::Runtime>(
    state: State<'_, CorpusShapeState>,
    window: tauri::Window<R>,
) -> std::result::Result<ClusterRunDto, ApiError> {
    use tauri::Emitter;

    let sink: ProgressSink = Arc::new(move |progress| {
        // Progress is decoration; a dropped event never fails a run.
        let _ = window.emit("corpus-shape://progress", &progress);
    });
    let use_case = build_use_case(&state).await?.with_progress(sink);
    let outcome = use_case.execute().await?;
    Ok(run_to_dto(&outcome.run))
}

#[tauri::command]
#[specta::specta]
pub async fn list_clusters(
    state: State<'_, CorpusShapeState>,
) -> std::result::Result<Vec<ClusterDto>, ApiError> {
    let repo = SqliteClusterRepository::new(state.database.clone());
    let run = repo.get_latest_run().await?;
    let Some(run) = run else {
        return Ok(Vec::new());
    };
    let clusters = repo.get_clusters_for_run(&run.id).await?;

    let all_member_ids: HashSet<_> = clusters
        .iter()
        .flat_map(|cluster| cluster.member_doc_ids.iter().cloned())
        .collect();
    let all_member_ids: Vec<_> = all_member_ids.into_iter().collect();
    let titles: Option<HashMap<_, _>> = match state
        .document_repository
        .find_metadata_by_ids(&all_member_ids)
        .await
    {
        Ok(documents) => Some(
            documents
                .into_iter()
                .map(|document| {
                    (
                        document.id().as_str().to_owned(),
                        document.file_name().to_owned(),
                    )
                })
                .collect(),
        ),
        Err(error) => {
            tracing::warn!(%error, "Could not load cluster member metadata");
            None
        }
    };

    let mut dtos = Vec::with_capacity(clusters.len());
    for cluster in clusters {
        match &titles {
            Some(titles) => {
                let live_member_ids: Vec<String> = cluster
                    .member_doc_ids
                    .iter()
                    .filter(|id| titles.contains_key(*id))
                    .cloned()
                    .collect();
                if live_member_ids.is_empty() && !cluster.member_doc_ids.is_empty() {
                    continue;
                }
                let sample_titles = gather_sample_titles(titles, &live_member_ids);
                dtos.push(cluster_to_dto(&cluster, live_member_ids, sample_titles));
            }
            None => {
                dtos.push(cluster_to_dto(
                    &cluster,
                    cluster.member_doc_ids.clone(),
                    Vec::new(),
                ));
            }
        }
    }
    Ok(dtos)
}

async fn build_use_case(state: &CorpusShapeState) -> Result<RunClusteringUseCase> {
    let cluster_repo = Arc::new(SqliteClusterRepository::new(state.database.clone()));

    let content_preview: Arc<dyn DocumentContentPreviewPort> =
        Arc::new(ChunkBackedContentPreview::new(
            Arc::clone(&state.chunk_repository),
            Arc::clone(&state.document_repository),
        ));

    // LLM is best-effort — if loading fails (e.g. no utility model set),
    // the pipeline still runs with fallback labels.
    let llm: Option<Arc<dyn LLMPort>> = match (state.utility_llm_loader)().await {
        // `utility_llm_loader` already returns `Option` — no utility model
        // configured is a normal state, not an error.
        Ok(llm) => llm,
        Err(err) => {
            tracing::warn!(
                error = %err,
                "corpus_shape: no utility LLM available; labels will use deterministic fallback"
            );
            None
        }
    };

    let embedding_repo = Arc::clone(&state.embedding_repository);

    // State holds the trait-object form as `Arc<dyn DocumentRepository>`
    // (= RepositoryPort<Document> + DocumentRepositoryPort). Trait upcasting
    // narrows it to the supertrait the use case wants —
    // `DocumentRepositoryPort`, for `find_all_paginated`.
    let document_repo_generic: Arc<dyn DocumentRepositoryPort> =
        Arc::<dyn DocumentRepository>::clone(&state.document_repository);

    Ok(RunClusteringUseCase::new(
        document_repo_generic,
        embedding_repo,
        cluster_repo,
        content_preview,
        llm,
    ))
}

fn gather_sample_titles(titles: &HashMap<String, String>, member_ids: &[String]) -> Vec<String> {
    member_ids
        .iter()
        .filter_map(|id| titles.get(id).cloned())
        .take(5)
        .collect()
}

fn run_to_dto(run: &ClusterRun) -> ClusterRunDto {
    ClusterRunDto {
        run_id: run.id.clone(),
        ran_at: run.ran_at.to_rfc3339(),
        doc_count: run.doc_count,
        cluster_count: run.cluster_count,
        noise_count: run.noise_count,
        duration_ms: run.duration_ms,
        llm_calls: run.llm_calls,
    }
}

fn cluster_to_dto(
    cluster: &Cluster,
    live_member_ids: Vec<String>,
    sample_titles: Vec<String>,
) -> ClusterDto {
    ClusterDto {
        id: cluster.id.clone(),
        label: cluster.label.clone(),
        description: cluster.description.clone(),
        member_count: live_member_ids.len() as i64,
        sample_titles,
        label_source: cluster.label_source.as_str().to_string(),
        inherited_from_cluster_id: cluster.inherited_from_cluster_id.clone(),
        member_document_ids: live_member_ids,
    }
}

struct ChunkBackedContentPreview {
    chunk_repo: Arc<dyn ChunkRepositoryPort>,
    document_repo: Arc<dyn sourcework_core::application::ports::DocumentRepository>,
}

impl ChunkBackedContentPreview {
    fn new(
        chunk_repo: Arc<dyn ChunkRepositoryPort>,
        document_repo: Arc<dyn sourcework_core::application::ports::DocumentRepository>,
    ) -> Self {
        Self {
            chunk_repo,
            document_repo,
        }
    }
}

#[async_trait::async_trait]
impl DocumentContentPreviewPort for ChunkBackedContentPreview {
    async fn preview(
        &self,
        document_id: &str,
        max_chars: usize,
    ) -> Result<Option<RepresentativeDoc>> {
        let doc = self.document_repo.find_by_id(document_id).await?;
        let Some(doc) = doc else {
            return Ok(None);
        };

        // The document's opening, chunk by chunk, up to `max_chars`. The
        // label is a sample of the cluster, so a long document is shown in
        // part, and the cut is marked.
        let chunks = self.chunk_repo.find_by_document(document_id).await?;
        let mut preview = String::new();
        let mut more = false;
        for chunk in chunks {
            if preview.chars().count() >= max_chars {
                more = true;
                break;
            }
            if !preview.is_empty() {
                preview.push('\n');
            }
            preview.push_str(chunk.content());
        }
        if preview.chars().count() > max_chars {
            preview = sourcework_core::shared::text::split_into_parts(&preview, max_chars)
                .first()
                .map_or_else(String::new, |part| (*part).to_string());
            more = true;
        }
        if more {
            preview.push_str(" […]");
        }

        Ok(Some(RepresentativeDoc {
            title: doc.file_name().to_string(),
            content_preview: preview,
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gather_sample_titles_skips_missing_document_ids_without_leaking_uuids() {
        let titles = HashMap::from([
            ("doc-2".to_string(), "Notes.md".to_string()),
            ("doc-4".to_string(), "Report.pdf".to_string()),
        ]);
        let members = vec![
            "deleted-uuid-1".to_string(),
            "doc-2".to_string(),
            "deleted-uuid-3".to_string(),
            "doc-4".to_string(),
        ];

        let samples = gather_sample_titles(&titles, &members);
        assert_eq!(samples, vec!["Notes.md", "Report.pdf"]);
    }
}
