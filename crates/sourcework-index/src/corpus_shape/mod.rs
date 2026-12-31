//! # Corpus-shape engine
//!
//! Clusters a library's documents over their mean-pooled chunk embeddings
//! using HDBSCAN, assigns each cluster an LLM-generated 3-5 word label,
//! and caches labels across re-runs via a stability fingerprint so small
//! membership churn doesn't reshuffle the whole label set.
//!
//! ## Public surface
//!
//! - `entity` — `Cluster`, `ClusterRun`, `ClusterMember`, `LabelSource`
//! - `clustering` — pure HDBSCAN stage + mean-pool helper
//! - `fingerprint` — stability fingerprint + member-overlap matching
//! - `labeling` — LLM labeling prompt + response parsing
//! - `repository` — `SqliteClusterRepository` and `prune_superseded_runs_batch`
//! - `use_cases::RunClusteringUseCase` — orchestrates the whole pipeline

pub mod clustering;
pub mod entity;
pub mod fingerprint;
pub mod labeling;
pub mod repository;
pub mod use_cases;
