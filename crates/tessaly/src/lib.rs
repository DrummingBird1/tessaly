//! Tessaly: an open-source game and application engine written in Rust.
//!
//! This crate re-exports the engine's public crates. Most users depend on it
//! instead of the individual `tessaly_*` crates, and start with
//! `use tessaly::prelude::*;`. Every crate's error converts into
//! [`Error`], so `?` works across them.
//!
//! A game opens a GPU device on whichever backend the platform has, through
//! [`gpu::AnyDevice`], and builds its world with [`ecs`]:
//!
//! ```no_run
//! use tessaly::ecs::World;
//! use tessaly::gpu::{AnyDevice, Backend, DeviceOptions};
//! use tessaly::math::{Transform, Vec3};
//! use tessaly::rhi::Device;
//!
//! // Without a window: for tools, tests and servers. Games pass their window
//! // to `AnyDevice::new` instead.
//! let device = AnyDevice::new_headless(Backend::from_env(), &DeviceOptions::new("my game"))?;
//! println!("rendering on {}", device.info().name);
//!
//! let mut world = World::new();
//! world.spawn((Transform::from_translation(Vec3::new(0.0, 1.0, 0.0)),));
//! # Ok::<(), tessaly::Error>(())
//! ```
//!
//! # Stability
//!
//! From 1.0, minor releases do not break this crate's API, the formats of
//! saved scenes or the script interface (RFC 0015). These parts are
//! outside that promise and may change in any release:
//!
//! - the backend crates, `vulkan`, `d3d12` and `metal`, which exist only
//!   with the `unstable` feature, and the backend-specific variants of
//!   [`gpu::AnyDevice`] and [`gpu::AnyCommandList`];
//! - the render graph's pass API: [`render::RenderGraph::add_pass`],
//!   [`render::PassBuilder`] and [`render::PassContext`];
//! - items marked `#[doc(hidden)]`, and anything documented as unspecified.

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
/// The Direct3D 12 backend of [`rhi`], on Windows. Unstable: with the
/// `unstable` feature.
#[cfg(feature = "unstable")]
pub use tessaly_rhi_d3d12 as d3d12;
/// The Metal backend of [`rhi`], on macOS and iOS. Unstable: with the
/// `unstable` feature.
#[cfg(feature = "unstable")]
pub use tessaly_rhi_metal as metal;
/// The Vulkan 1.3 backend of [`rhi`]. Unstable: with the `unstable`
/// feature.
#[cfg(feature = "unstable")]
pub use tessaly_rhi_vulkan as vulkan;
/// WebAssembly scripting, with the `script` feature.
#[cfg(feature = "script")]
pub use tessaly_script as script;
pub use tessaly_ui as ui;

/// A scene registry that knows the components of every engine crate:
/// physics, models, audio and animation, and scripts with the `script`
/// feature. Games add their own components to it before loading scenes
/// that use them.
///
/// ```
/// let registry = tessaly::scene_registry();
/// let mut world = tessaly::ecs::World::new();
/// world.load_scene(&registry, "(entities: [])")?;
/// # Ok::<(), tessaly::Error>(())
/// ```
pub fn scene_registry() -> ecs::SceneRegistry {
    let mut registry = ecs::SceneRegistry::new();
    physics::register_scene_components(&mut registry);
    render::model::register_scene_components(&mut registry);
    audio::register_scene_components(&mut registry);
    anim::register_scene_components(&mut registry);
    #[cfg(feature = "script")]
    script::register_scene_components(&mut registry);
    registry
}
