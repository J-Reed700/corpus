//! Pure URL normalization and identity helpers.
//!
//! Concrete HTTP clients (`reqwest`, `rustls`), SSRF DNS resolvers, auth
//! headers, bounded response readers, and `Retry-After` parsing live in
//! `sourcework-http`.

pub mod url_identity;

pub use url_identity::{host_of, normalize_web_source_url};
