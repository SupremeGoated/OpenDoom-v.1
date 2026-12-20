//! OPEN DOOM core: shared by the GUI (`doom-gui`) and CLI (`doom`).
//! Pure Rust for fast startup, low RAM usage, and a tiny binary footprint.
pub mod agent;
pub mod config;
pub mod engine;
pub mod hardware;
pub mod storage;

pub use agent::*;
pub use config::*;
pub use engine::*;
pub use hardware::*;
pub use storage::*;

/// Crash-resistant file persistence helpers shared by config and chat storage.
pub mod persistence;
