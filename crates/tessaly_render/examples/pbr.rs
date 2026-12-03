//! Physically based rendering with the library's scene renderer: spheres
//! with rising metalness (by row) and roughness (by column) above a checkered,
//! normal-mapped floor, lit by a sun and sky light and tone mapped.
//!
//! ```text
//! cargo run -p tessaly_render --example pbr
//! cargo run -p tessaly_render --example pbr -- --frames 300
//! ```

mod common;

use std::process::ExitCode;

use common::Example;
use common::scenes::PbrScene;
use tessaly_render::encode::CookTarget;
use tessaly_render::{RenderGraph, TextureId};
use tessaly_rhi::{Device, Format, Result};
use tessaly_rhi_vulkan::VulkanDevice;

struct Pbr(PbrScene);

impl Example for Pbr {
    const TITLE: &'static str = "pbr";

    fn new(device: &mut VulkanDevice, format: Format) -> Result<Self> {
        PbrScene::new(device, format, CookTarget::native(device.info())).map(Self)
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
        if let Err(err) = self
            .0
            .add_to_graph(device, graph, target, width, height, time)
        {
            log::error!("rendering failed: {err}");
        }
    }

    fn destroy(self, device: &mut VulkanDevice) {
        self.0.destroy(device);
    }
}

fn main() -> ExitCode {
    common::run::<Pbr>()
}
