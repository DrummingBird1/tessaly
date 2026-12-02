//! Tessaly: an open-source game and application engine written in Rust.
//!
//! This crate re-exports the engine's public crates. Most users depend on it
//! instead of the individual `tessaly_*` crates.

pub use tessaly_core as core;
pub use tessaly_math as math;
pub use tessaly_render as render;
pub use tessaly_rhi as rhi;
