//! Tessaly: an open-source game and application engine written in Rust.
//!
//! This crate re-exports the engine's public crates. Most users depend on it
//! instead of the individual `tessaly_*` crates, and start with
//! `use tessaly::prelude::*;`. Every crate's error converts into
//! [`Error`], so `?` works across them.

mod error;
pub mod gpu;
pub mod prelude;

pub use error::{Error, Result};

pub use tessaly_anim as anim;
pub use tessaly_assets as assets;
pub use tessaly_audio as audio;
pub use tessaly_core as core;
pub use tessaly_ecs as ecs;
pub use tessaly_jobs as jobs;
pub use tessaly_math as math;
pub use tessaly_physics as physics;
pub use tessaly_render as render;
pub use tessaly_rhi as rhi;
/// The Direct3D 12 backend of [`rhi`], on Windows.
pub use tessaly_rhi_d3d12 as d3d12;
/// The Vulkan 1.3 backend of [`rhi`].
pub use tessaly_rhi_vulkan as vulkan;
/// WebAssembly scripting, with the `script` feature.
#[cfg(feature = "script")]
pub use tessaly_script as script;
pub use tessaly_ui as ui;
