//! Renderer: render graph, bindless resources, materials, Clustered Forward+,
//! shadows and post-processing.
//!
//! - [`graph`]: the render graph that every renderer feature is built on.
//! - [`scene`]: physically based rendering of cooked scenes with tone
//!   mapping. Clustered Forward+ lighting and shadows follow in M2 (see
//!   `docs/ROADMAP.md`).
//!
//! Shaders shared by the renderer and its examples live in the crate's
//! `shaders` directory; `shaders/bindless.slang` declares the bindless
//! resource arrays that every shader uses.

pub mod graph;
pub mod scene;

pub use graph::{BufferId, PassBuilder, PassContext, RenderGraph, TextureId, TransientTextures};
pub use scene::{Camera, GpuScene, Instance, Lighting, RenderStats, SceneRenderer};
