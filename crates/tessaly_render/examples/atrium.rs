//! Walk through the atrium, a test scene built in code: a courtyard with two
//! floors of colonnades, banners, a fountain and torches, under a low sun.
//!
//! WASD or the arrow keys move, Q and E go down and up, Shift sprints, and
//! dragging with the mouse looks around. Until the first input the camera
//! walks a demo path, which is also what `--frames` runs show.
//!
//! ```text
//! cargo run -p tessaly_render --example atrium
//! cargo run -p tessaly_render --example atrium -- --frames 300
//! ```

mod common;

use std::process::ExitCode;

use common::Example;
use common::atrium::AtriumScene;
use tessaly_render::encode::CookTarget;
use tessaly_render::{CameraInput, RenderGraph, TextureId};
use tessaly_rhi::{Device, Format, Result};
use tessaly_rhi_vulkan::VulkanDevice;

struct Atrium(AtriumScene);

impl Example for Atrium {
    const TITLE: &'static str = "atrium";

    fn new(device: &mut VulkanDevice, format: Format) -> Result<Self> {
        AtriumScene::new(device, format, CookTarget::native(device.info())).map(Self)
    }

    fn update(&mut self, time: f32, dt: f32, input: &CameraInput) {
        self.0.update(time, dt, input);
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
    common::run::<Atrium>()
}
