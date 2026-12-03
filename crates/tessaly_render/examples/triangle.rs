//! A rotating triangle, drawn through the RHI and the render graph.
//!
//! ```text
//! cargo run -p tessaly_render --example triangle
//! cargo run -p tessaly_render --example triangle -- --frames 300
//! ```

mod common;

use std::process::ExitCode;

use common::Example;
use common::scenes::TriangleScene;
use tessaly_render::{RenderGraph, TextureId};
use tessaly_rhi::{Format, Result};
use tessaly_rhi_vulkan::VulkanDevice;

struct Triangle(TriangleScene);

impl Example for Triangle {
    const TITLE: &'static str = "triangle";

    fn new(device: &mut VulkanDevice, format: Format) -> Result<Self> {
        TriangleScene::new(device, format).map(Self)
    }

    fn render(
        &mut self,
        _device: &mut VulkanDevice,
        graph: &mut RenderGraph<'_>,
        target: TextureId,
        width: u32,
        height: u32,
        time: f32,
    ) {
        let aspect = width as f32 / height.max(1) as f32;
        self.0.add_to_graph(graph, target, aspect, time * 0.8);
    }

    fn destroy(self, device: &mut VulkanDevice) {
        self.0.destroy(device);
    }
}

fn main() -> ExitCode {
    common::run::<Triangle>()
}
