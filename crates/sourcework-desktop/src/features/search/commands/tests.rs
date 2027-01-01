//! Tests for recency boosting, filtered search widening, and searches the app can't make.

use super::recency::boost_recent;
use super::searches::{
    collect_filtered_search_results, matches_metadata_filter, ParsedSearchFilter,
};
use super::*;
use crate::tests::common::setup_test_container;
use sourcework_core::application::contracts::search::SearchModeDto;
use sourcework_core::shared::ipc::ErrorCode;
use std::collections::{HashMap, HashSet};

fn fused(id: &str, score: f32, updated_at: Option<&str>) -> SearchResultDto {
    SearchResultDto {
        id: id.into(),
        title: id.into(),
        content: String::new(),
        score,
        path: None,
        document_id: Some(id.into()),
        position: None,
        vector_score: None,
        bm25_score: None,
        vector_rank: None,
        bm25_rank: None,
        metadata: updated_at
            .map(|at| {
                std::collections::HashMap::from([("updated_at".to_owned(), serde_json::json!(at))])
            })
            .unwrap_or_default(),
    }
}

#[test]
fn a_recently_updated_document_is_lifted_above_an_older_one() {
    let today = chrono::Utc::now().format("%Y-%m-%d %H:%M:%S").to_string();
    let mut results = vec![
        fused("old", 0.050, Some("2001-01-01 00:00:00")),
        fused("new", 0.049, Some(&today)),
    ];

    boost_recent(&mut results, 0.5, 730);

    assert_eq!(results[0].id, "new");
}

#[test]
fn a_zero_recency_weight_keeps_the_fused_order_and_scores() {
    let today = chrono::Utc::now().to_rfc3339();
    let mut results = vec![fused("old", 0.050, None), fused("new", 0.049, Some(&today))];

    boost_recent(&mut results, 0.0, 730);

    assert_eq!(results[0].id, "old");
    assert_eq!(results[1].score, 0.049);
}

fn hit_with_type(idx: usize, file_type: &str) -> SearchResultDto {
    SearchResultDto {
        id: format!("chunk-{idx}"),
        title: format!("doc-{idx}.{file_type}"),
        content: format!("passage {idx}"),
        score: 1.0 / (idx as f32 + 1.0),
        path: Some(format!("/vault/doc-{idx}.{file_type}")),
        document_id: Some(format!("doc-{idx}")),
        position: Some(idx),
        vector_score: None,
        bm25_score: None,
        vector_rank: None,
        bm25_rank: None,
        metadata: HashMap::from([(
            "file_type".to_owned(),
            serde_json::Value::String(file_type.to_owned()),
        )]),
    }
}

#[tokio::test]
async fn filtered_search_iteratively_widens_fetch_limit_beyond_four_x_to_fill_limit() {
    // 100 ranked candidates: positions 0..90 are "md", positions 90..95 are "pdf"
    // (well outside `limit * 4 = 20`).
    let corpus: Vec<SearchResultDto> = (0..100)
        .map(|idx| {
            if (90..95).contains(&idx) {
                hit_with_type(idx, "pdf")
            } else {
                hit_with_type(idx, "md")
            }
        })
        .collect();

    let raw_filter = HashMap::from([("file_type".to_owned(), "pdf".to_owned())]);
    let parsed = ParsedSearchFilter::from_options(Some(&raw_filter));
    assert!(parsed.is_active());

    let mut requested_limits = Vec::new();
    let results = collect_filtered_search_results(5, true, &parsed.metadata, None, |fetch_limit| {
        requested_limits.push(fetch_limit);
        let slice: Vec<SearchResultDto> = corpus.iter().take(fetch_limit).cloned().collect();
        let raw_count = slice.len();
        async move { Ok((raw_count, slice)) }
    })
    .await
    .unwrap();

    // Widened 20 -> 80 -> 320 to locate all 5 matching PDF hits ranked at 90..95.
    assert_eq!(requested_limits, vec![20, 80, 320]);
    assert_eq!(results.len(), 5);
    assert!(results
        .iter()
        .all(|r| r.metadata.get("file_type").and_then(|v| v.as_str()) == Some("pdf")));
}

#[tokio::test]
async fn filtered_search_terminates_cleanly_when_corpus_is_exhausted_with_partial_matches() {
    let corpus: Vec<SearchResultDto> = (0..30)
        .map(|idx| {
            if idx == 28 {
                hit_with_type(idx, "pdf")
            } else {
                hit_with_type(idx, "md")
            }
        })
        .collect();

    let metadata = HashMap::from([("file_type".to_owned(), "pdf".to_owned())]);
    let mut requested_limits = Vec::new();
    let results = collect_filtered_search_results(5, true, &metadata, None, |fetch_limit| {
        requested_limits.push(fetch_limit);
        let slice: Vec<SearchResultDto> = corpus.iter().take(fetch_limit).cloned().collect();
        let raw_count = slice.len();
        async move { Ok((raw_count, slice)) }
    })
    .await
    .unwrap();

    // 20 saturated (20 == 20), 80 exhausted corpus (30 < 80) -> stops immediately.
    assert_eq!(requested_limits, vec![20, 80]);
    assert_eq!(results.len(), 1);
    assert_eq!(results[0].document_id.as_deref(), Some("doc-28"));
}

#[test]
fn metadata_filter_matches_document_allowlist_and_path_or_extension() {
    let hit = hit_with_type(7, "pdf");
    let allowed = HashSet::from(["doc-7".to_owned()]);
    let disallowed = HashSet::from(["doc-9".to_owned()]);

    assert!(matches_metadata_filter(
        &hit,
        &HashMap::from([("extension".to_owned(), ".PDF".to_owned())]),
        Some(&allowed),
    ));
    assert!(!matches_metadata_filter(
        &hit,
        &HashMap::new(),
        Some(&disallowed),
    ));
}

fn by_meaning(query: &str) -> SearchRequestDto {
    SearchRequestDto {
        query: query.to_owned(),
        limit: None,
        threshold: None,
        mode: SearchModeDto::Vector,
    }
}

#[tokio::test]
async fn without_an_embedding_model_only_a_search_by_meaning_alone_fails() {
    let container = setup_test_container().await.unwrap();
    let state = SearchState::from_container(&container);
    let search = |mode: &str| hybrid_search_impl(&state, "ice".into(), 10, mode.into());

    for mode in ["keyword", "hybrid"] {
        let found = search(mode).await.into_result().unwrap();
        assert!(
            found.is_empty(),
            "{mode} found something in an empty library"
        );
    }
    let refused = search("semantic").await.into_result().unwrap_err();
    assert_eq!(refused.code, ErrorCode::ModelNotLoaded);
    let refused = semantic_search_impl(&state, by_meaning("ice")).await;
    assert_eq!(
        refused.into_result().unwrap_err().code,
        ErrorCode::ModelNotLoaded
    );

    let hybrid_docs = search_documents_impl(
        &state,
        SearchOptions {
            query: "ice".into(),
            limit: Some(10),
            filter: None,
            search_mode: Some("hybrid".into()),
        },
    )
    .await
    .expect("hybrid search_documents should fall back to BM25 without an embedding model");
    assert!(hybrid_docs.results.is_empty());

    let recency_hits = search_with_recency_impl(
        &state,
        RecencySearchOptions {
            query: "ice".into(),
            limit: Some(10),
            recency_weight: Some(0.2),
            max_age_days: Some(365),
        },
    )
    .await
    .expect("search_with_recency should fall back to BM25 without an embedding model");
    assert!(recency_hits.is_empty());
}

#[tokio::test]
async fn a_search_for_nothing_is_refused_whatever_the_mode() {
    let container = setup_test_container().await.unwrap();
    let state = SearchState::from_container(&container);

    for mode in ["keyword", "hybrid", "semantic"] {
        let refused = hybrid_search_impl(&state, " ".into(), 10, mode.into()).await;
        assert_eq!(
            refused.into_result().unwrap_err().code,
            ErrorCode::InvalidInput,
            "{mode}"
        );
    }
    let refused = semantic_search_impl(&state, by_meaning("")).await;
    assert_eq!(
        refused.into_result().unwrap_err().code,
        ErrorCode::InvalidInput
    );
}
