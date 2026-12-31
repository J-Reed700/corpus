//! Tauri-free Memory Hub server engine, SQLite/CAS adapters, spoke sync,
//! control plane, and slim headless composition root.

#![cfg_attr(test, allow(clippy::unwrap_used))]
#![cfg_attr(test, allow(clippy::expect_used))]
#![cfg_attr(test, allow(clippy::unwrap_in_result))]
#![cfg_attr(test, allow(clippy::indexing_slicing))]
#![cfg_attr(test, allow(clippy::string_slice))]
#![cfg_attr(test, allow(clippy::panic))]
#![deny(unsafe_code)]

pub mod audit_log;
pub mod blob_reader;
pub mod blob_staging;
pub mod commands;
pub mod dto;
pub mod headless;
pub mod ingestor;
pub mod manifest_adapter;
pub mod memory_forwarding;
pub mod memory_recall;
pub mod memory_sync_feed;
pub mod memory_writer;
pub mod mount;
pub mod provenance_lookup;
pub mod pull_sync;
pub mod reindex_queue;
pub mod repository;
pub mod review_queue;
pub mod runtime_host;
pub mod scope;
pub mod search_adapter;
pub mod source_reader;
pub mod spoke_client;
mod spoke_client_wire;
pub mod spoke_token;
pub mod spoke_trigger;
pub mod uplink;
mod upload_progress;

#[cfg(test)]
mod control_plane_tests;
#[cfg(test)]
mod correction_chain_tests;
#[cfg(test)]
mod data_integrity_tests;
#[cfg(test)]
mod outbound_tests;
#[cfg(test)]
mod proposal_tests;
#[cfg(test)]
mod pull_sync_tests;
#[cfg(test)]
mod restricted_security_tests;
#[cfg(test)]
mod round2_tests;
#[cfg(test)]
mod round3_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod uplink_tests;

pub use headless::{
    is_default_data_dir, mount_headless_hub, register_hub_spoke_jobs, HeadlessHybridSearchFactory,
    HubSpokeJobDeps,
};
pub use mount::{load_or_create_instance_id, mount_hub, HubConfig, HubHandle, HubMountDeps};
