//! Stateless Streamable HTTP MCP transport for the Sourcework memory hub.
//!
//! Exposes a crisp `axum` JSON-RPC 2.0 handler supporting MCP protocol revisions
//! `2025-11-25`, `2025-06-18`, `2025-03-26`, and `2024-11-05`, backed by [`sourcework_hub::Hub`].
//! Contains no business or authorization policy logic.

pub mod security;
pub mod transport;
pub mod wire;

pub use security::auth;
pub use transport::{cancellation, jsonrpc, protocol, version};
pub use wire::{blobs, prompts, render, resources, schema, sync};

pub use auth::{generate_bearer_token, hash_token, require_auth, AuthError, BearerTokens};
pub use cancellation::{CancellationToken, InFlightRequests, REQUEST_CANCELLED};
pub use protocol::{router, MAX_JSONRPC_BODY_BYTES, SERVER_NAME, SERVER_VERSION};
pub use resources::RESOURCE_NOT_FOUND;
pub use security::{OriginHostPolicy, SecurityConfigError};
pub use sync::{
    WireFactScope, WireManifestEntry, WireManifestPage, WireMemorySyncEntry, WireMemorySyncPage,
    WireMemorySyncScopeSummary, WireProvenance, WireValidity, WireVaultSummary,
    WireWithdrawReceipt,
};
pub use version::{ProtocolVersion, MCP_PROTOCOL_VERSION_HEADER};
