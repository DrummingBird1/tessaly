//! A rotating textured cube: indexed drawing, a bindless texture and sampler,
//! push constants and a transient depth buffer from the render graph.
//!
//! ```text
//! cargo run -p tessaly_render --example textured_mesh
//! cargo run -p tessaly_render --example textured_mesh -- --frames 300
//! ```

mod common;

use std::process::ExitCode;

use common::Example;
use common::scenes::MeshScene;
use tessaly_render::{RenderGraph, TextureId};
use tessaly_rhi::{Format, Result};
use tessaly_rhi_vulkan::VulkanDevice;

struct TexturedMesh(MeshScene);

impl Example for TexturedMesh {
    const TITLE: &'static str = "textured mesh";

    fn new(device: &mut VulkanDevice, format: Format) -> Result<Self> {
        MeshScene::new(device, format).map(Self)
    }

    fn render(
        &mut self,
        device: &mut VulkanDevice,
        graph: &mut RenderGraph<'_>,
        target: TextureId,
        width: u32,
        height: u32,
        time: f32,
    ) {
        self.0
            .add_to_graph(device, graph, target, width, height, time);
    }

    fn destroy(self, device: &mut VulkanDevice) {
        self.0.destroy(device);
    }
}

fn main() -> ExitCode {
    common::run::<TexturedMesh>()
}
