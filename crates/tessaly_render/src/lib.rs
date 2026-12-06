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
//! - [`view`]: cameras and lights on entities, saved in scenes.
//! - [`camera`]: a first-person camera controller.
//! - [`ui`]: drawing the in-game UI of `tessaly_ui`.
//! - `egui` (feature `egui`): drawing egui user interfaces.
//!
//! Shaders shared by the renderer and its examples live in the crate's
//! `shaders` directory; `shaders/bindless.slang` declares the bindless
//! resource arrays that every shader uses.
//!
//! A renderer feature adds passes to the frame's [`RenderGraph`], which
//! orders them and inserts the barriers between them:
//!
//! ```
//! use tessaly_render::{RenderGraph, TextureId};
//! use tessaly_rhi::{CommandList, LoadOp, Pipeline, StoreOp};
//!
//! /// Clears `target` and draws a full-screen triangle into it.
//! fn full_screen_pass(graph: &mut RenderGraph<'_>, target: TextureId, pipeline: Pipeline) {
//!     graph
//!         .add_pass("full screen")
//!         .color(target, LoadOp::Clear([0.0, 0.0, 0.0, 1.0]), StoreOp::Store)
//!         .execute(move |cmd, _| {
//!             cmd.bind_pipeline(pipeline);
//!             cmd.draw(0..3, 0..1);
//!         });
//! }
//! ```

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
pub mod view;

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

#[doc(hidden)]
pub mod __private {
    pub use tessaly_rhi::ShaderModule;
}

/// Builds a [`ShaderModule`](tessaly_rhi::ShaderModule) from the files that
/// `tessaly-shaderc build <dir>` wrote for `<dir>/<name>.slang`, embedding
/// the SPIR-V, the DXIL of the listed entry points and the Metal Shading
/// Language source. `dir` is relative to
/// the calling crate's root.
///
/// ```ignore
/// const PBR: ShaderModule<'static> =
///     tessaly_render::include_shader!("shaders", "pbr", ["vs_main", "fs_main"]);
/// ```
#[macro_export]
macro_rules! include_shader {
    ($dir:literal, $name:literal, [$($entry:literal),+ $(,)?]) => {
        $crate::__private::ShaderModule {
            spirv: include_bytes!(concat!(
                env!("CARGO_MANIFEST_DIR"), "/", $dir, "/spirv/", $name, ".spv"
            )),
            dxil: &[$((
                $entry,
                include_bytes!(concat!(
                    env!("CARGO_MANIFEST_DIR"), "/", $dir, "/dxil/", $name, ".", $entry, ".dxil"
                )) as &[u8],
            )),+],
            msl: include_str!(concat!(
                env!("CARGO_MANIFEST_DIR"), "/", $dir, "/msl/", $name, ".metal"
            )),
        }
    };
}
