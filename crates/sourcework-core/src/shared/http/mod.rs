//! Shared HTTP clients, request profiles, and URL normalization.

pub mod auth_header;
pub mod bounded;
pub mod client;
pub mod public_only;
pub mod retry_after;
pub mod url_identity;

pub use auth_header::{auth_header_map, may_forward_authorization};
pub use bounded::{
    read_bytes_bounded, read_json_bounded, MAX_ERROR_BODY_BYTES, MAX_METADATA_BODY_BYTES,
    MAX_UNTRUSTED_BODY_BYTES,
};
pub use client::{loopback_client_builder, reqwest_client_builder, should_disable_system_proxy};
pub use retry_after::{parse_retry_after, parse_retry_after_now, parse_retry_after_value};
pub use url_identity::{host_of, normalize_web_source_url};
