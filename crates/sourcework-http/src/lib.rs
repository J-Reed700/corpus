#![cfg_attr(test, allow(clippy::unwrap_used))]
#![cfg_attr(test, allow(clippy::expect_used))]
#![cfg_attr(test, allow(clippy::unwrap_in_result))]
#![cfg_attr(test, allow(clippy::indexing_slicing))]
#![cfg_attr(test, allow(clippy::string_slice))]
#![cfg_attr(test, allow(clippy::panic))]
#![deny(unsafe_code)]

//! Shared HTTP clients, request profiles, SSRF guards, and response helpers.
//!
//! Separated from `sourcework-core` so pure domain and engine crates never
//! transitively pull `reqwest`, `rustls`, or TLS stacks, and separated from
//! `sourcework-runtime` so HTTPS adapters (`sourcework-forge`) never pull
//! `sqlx` or SQLite.

pub mod auth_header;
pub mod bounded;
pub mod client;
pub mod public_only;
pub mod retry_after;

pub use auth_header::{auth_header_map, may_forward_authorization};
pub use bounded::{
    read_bytes_bounded, read_json_bounded, MAX_ERROR_BODY_BYTES, MAX_METADATA_BODY_BYTES,
    MAX_UNTRUSTED_BODY_BYTES,
};
pub use client::{
    loopback_client_builder, reqwest_client_builder, shared_client, shared_loopback_client,
    shared_tls_config, should_disable_system_proxy,
};
pub use retry_after::{parse_retry_after, parse_retry_after_now, parse_retry_after_value};
pub use sourcework_core::shared::http::{host_of, normalize_web_source_url, url_identity};
