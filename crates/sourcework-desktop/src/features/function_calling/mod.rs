//! # Function calling desktop shell facade
//!
//! Thin Tauri shell over [`sourcework_chat::function_calling`]: Tauri command
//! handlers (`commands`, `plugin`) and DI wiring (`di`).

pub use sourcework_chat::function_calling::{
    executor, registry, FunctionExecutorTrait, FunctionRegistryTrait, ToolHandler,
};

pub mod commands;
pub mod di;
pub mod plugin;

#[cfg(test)]
mod desktop_tests;
