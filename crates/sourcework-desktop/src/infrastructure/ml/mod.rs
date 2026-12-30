//! Shared machine-learning infrastructure.
//!
//! The embedding engine, the loaded-model pool and cache, and artifact
//! identity hashing are in the `sourcework-llm` crate.

pub use sourcework_audio::compute_device;
pub use sourcework_llm::ml::artifact_identity;
pub mod tokenizer;
