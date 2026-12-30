//! Chat pictures desktop facade: re-exports [`sourcework_web::images`] alongside
//! the Tauri `lattice-image://` custom URL-scheme protocol handler.

pub use sourcework_web::images::*;
pub mod protocol;

#[cfg(test)]
mod tests;
