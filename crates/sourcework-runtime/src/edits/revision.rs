//! SHA-256 content revision hashes over canonical JSON.

use serde_json::Value;

pub use sourcework_core::shared::canonical_json;
use sourcework_core::shared::hash::sha256_hex;

pub fn revision_of(document: &Value) -> String {
    sha256_hex(canonical_json(document))
}
