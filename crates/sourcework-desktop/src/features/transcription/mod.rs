//! Transcription slice (desktop shell) — re-exports the Candle Whisper engine,
//! audio decoder, DTOs, and use cases from [`sourcework_audio::transcription`],
//! keeping only thin Tauri commands, plugin registration, DI wiring, and
//! desktop-coupled integration tests here.

pub use sourcework_audio::transcription::{dto, engine, use_cases};

pub mod commands;
pub mod di;
pub mod plugin;

#[cfg(test)]
mod integration_tests;
