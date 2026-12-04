//! Renderer: render graph, bindless resources, materials, Clustered Forward+,
//! shadows and post-processing.
//!
//! - [`graph`]: the render graph that every renderer feature is built on.
//! - [`scene`]: physically based rendering of cooked scenes with tone
//!   mapping.
//! - [`shadow`]: cascaded shadow maps for the sun.
//! - [`lights`]: point and spot lights with clustered culling (Clustered
//!   Forward+).
//! - [`encode`]: texture compression on the GPU, for cooking.
//! - [`model`]: entities that show model files, for worlds built in the
//!   editor.
//! - [`camera`]: a first-person camera controller.
//! - [`ui`]: drawing the in-game UI of `tessaly_ui`.
//! - `egui` (feature `egui`): drawing egui user interfaces.
//!
//! Shaders shared by the renderer and its examples live in the crate's
//! `shaders` directory; `shaders/bindless.slang` declares the bindless
//! resource arrays that every shader uses.

pub mod camera;
#[cfg(feature = "egui")]
pub mod egui;
pub mod encode;
pub mod graph;
pub mod lights;
pub mod model;
pub mod scene;
pub mod shadow;
pub mod ui;

pub use camera::{CameraInput, FpsCamera};
#[cfg(feature = "egui")]
pub use egui::EguiRenderer;
pub use graph::{BufferId, PassBuilder, PassContext, RenderGraph, TextureId, TransientTextures};
pub use lights::{Light, Spot};
pub use model::{Model, Models};
pub use scene::{
    Camera, GpuScene, Instance, Lighting, RenderStats, SceneRenderer, SceneShaders, SkinnedInstance,
};
pub use shadow::ShadowSettings;
pub use ui::UiRenderer;
