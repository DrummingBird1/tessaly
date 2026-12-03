//! Renderer: render graph, bindless resources, materials, Clustered Forward+,
//! shadows and post-processing.
//!
//! Status: milestone M1. The [`graph`] module provides the render graph that
//! every renderer feature is built on. Shading, lighting and shadows arrive in
//! M2 (see `docs/ROADMAP.md`).
//!
//! Shaders shared by the renderer and its examples live in the crate's
//! `shaders` directory; `shaders/bindless.slang` declares the bindless
//! resource arrays that every shader uses.

pub mod graph;

pub use graph::{BufferId, PassBuilder, PassContext, RenderGraph, TextureId, TransientTextures};
