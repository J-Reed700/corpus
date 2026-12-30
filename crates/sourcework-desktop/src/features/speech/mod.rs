//! Speech slice (desktop shell) — re-exports the Candle Kokoro-82M engine
//! and DTOs from [`sourcework_audio::speech`], keeping only thin Tauri commands,
//! plugin registration, and DI wiring here.

pub use sourcework_audio::speech::{dto, engine};

pub mod commands;
pub mod di;
pub mod plugin;
