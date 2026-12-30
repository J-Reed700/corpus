//! # Web feature (desktop shell facade)
//!
//! Thin Tauri shell over [`sourcework_web`]: commands, plugin registration, DI
//! wiring, the hidden-webview [`services::browser_reader::BrowserReader`], and
//! the private `lattice-snapshot` / `lattice-image` URL-scheme protocol
//! handlers.

pub mod commands;
pub mod di;
pub use sourcework_web::dto;
pub mod images;
pub mod plugin;
pub mod services;
pub mod snapshots;
pub use sourcework_web::sources;
pub use sourcework_web::traits;
pub use sourcework_web::use_cases;

#[cfg(test)]
pub use sourcework_web::mocks;

pub use sourcework_web::{
    WebArchiveServiceTrait, WebCaptureServiceTrait, WebIngestionResult, WebIngestionServiceTrait,
};
