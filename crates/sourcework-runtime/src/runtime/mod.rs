//! OS-bound runtime helpers: macOS autorelease pools and App Nap / Windows
//! power-request user activity protection.

pub mod autorelease;
pub mod user_activity;

pub use autorelease::with_autorelease_pool;
