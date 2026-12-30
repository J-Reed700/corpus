//! # LLM feature
//!
//! The desktop side of local and remote LLM inference: the Tauri commands,
//! the dependency wiring (`di`) and model download orchestration. The engine
//! (clients, catalog, system capabilities), the scheduler in front of each
//! backend and the instance pool of every loaded model are in the
//! `sourcework-llm` crate, re-exported here where the desktop uses them.
//! `LLMPort` itself lives in `application/ports/`.

pub mod commands;
pub mod di;
pub use sourcework_llm::llm::dto;
#[cfg(test)]
pub(crate) use sourcework_llm::llm::fitting;
pub(crate) use sourcework_llm::llm::instances;
pub(crate) use sourcework_llm::llm::loading;
mod repository;
pub mod use_cases;
pub use sourcework_llm::llm::warmup;

pub use sourcework_llm::llm::cloud;
pub use sourcework_llm::llm::engine;
pub use sourcework_llm::llm::llama_cpp;
#[cfg(test)]
pub(crate) use sourcework_llm::llm::scheduler;

#[cfg(test)]
mod delete_model_tests;
#[cfg(test)]
mod ollama_probe_tests;
