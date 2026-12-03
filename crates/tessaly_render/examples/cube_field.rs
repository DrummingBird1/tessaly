//! A grid of spinning cubes driven by the ECS: each cube is an entity with a
//! `Transform`, and a system updates them in parallel on the job system.
//!
//! ```text
//! cargo run -p tessaly_render --example cube_field
//! cargo run -p tessaly_render --example cube_field -- --frames 300
//! ```

mod common;

use std::process::ExitCode;

use common::Example;
use common::scenes::CubeFieldScene;
use tessaly_render::{CameraInput, RenderGraph, TextureId};
use tessaly_rhi::{Format, Result};
use tessaly_rhi_vulkan::VulkanDevice;

struct CubeField(CubeFieldScene);

impl Example for CubeField {
    const TITLE: &'static str = "cube field";

    fn new(device: &mut VulkanDevice, format: Format) -> Result<Self> {
        CubeFieldScene::new(device, format).map(Self)
    }

    fn update(&mut self, time: f32, _dt: f32, _input: &CameraInput) {
        self.0.update(time);
    }

    fn render(
        &mut self,
        device: &mut VulkanDevice,
        graph: &mut RenderGraph<'_>,
        target: TextureId,
        width: u32,
        height: u32,
        _time: f32,
    ) {
        self.0.add_to_graph(device, graph, target, width, height);
    }

    fn destroy(self, device: &mut VulkanDevice) {
        self.0.destroy(device);
    }
}

fn main() -> ExitCode {
    common::run::<CubeField>()
}
