//! # Memory Hub feature (desktop shell facade)
//!
//! Thin Tauri shell over [`sourcework_hub_server`]: keeps Tauri command
//! handlers, native dialog pickers, and narrow desktop DI wiring while
//! re-exporting the Tauri-free Memory Hub server engine modules.

pub use sourcework_hub_server::{
    audit_log, blob_reader, blob_staging, commands, dto, ingestor, load_or_create_instance_id,
    manifest_adapter, memory_forwarding, memory_recall, memory_sync_feed, memory_writer, mount,
    provenance_lookup, pull_sync, reindex_queue, repository, review_queue, runtime_host, scope,
    search_adapter, source_reader, spoke_client, spoke_jobs, spoke_token, spoke_trigger, uplink,
    HubConfig, HubHandle,
};

pub mod di;
pub mod plugin;

pub use di::mount_hub;
