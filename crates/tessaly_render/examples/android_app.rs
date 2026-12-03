//! The examples as an Android app: the textured mesh first; each tap moves on
//! to the next scene (cube field, triangle, then back to the mesh).
//!
//! Needs the Android NDK and `cargo-apk` (see CONTRIBUTING.md):
//!
//! ```text
//! cargo apk run -p tessaly_render --example android_app --target aarch64-linux-android
//! cargo apk run -p tessaly_render --example android_app --target x86_64-linux-android  # emulator
//! adb logcat -s tessaly
//! ```
//!
//! On other systems this example builds to an empty library.

#[cfg(target_os = "android")]
mod common;

#[cfg(target_os = "android")]
mod app {
    use super::common::Example;
    use super::common::scenes::{CubeFieldScene, MeshScene, TriangleScene};
    use tessaly_render::{RenderGraph, TextureId};
    use tessaly_rhi::{Format, Result};
    use tessaly_rhi_vulkan::VulkanDevice;
    use winit::platform::android::activity::AndroidApp;

    const SCENE_NAMES: [&str; 3] = ["textured mesh", "cube field", "triangle"];

    struct Scenes {
        triangle: TriangleScene,
        mesh: MeshScene,
        field: CubeFieldScene,
        current: usize,
    }

    impl Example for Scenes {
        const TITLE: &'static str = "examples";

        fn new(device: &mut VulkanDevice, format: Format) -> Result<Self> {
            let triangle = TriangleScene::new(device, format)?;
            let mesh = match MeshScene::new(device, format) {
                Ok(mesh) => mesh,
                Err(err) => {
                    triangle.destroy(device);
                    return Err(err);
                }
            };
            let field = match CubeFieldScene::new(device, format) {
                Ok(field) => field,
                Err(err) => {
                    triangle.destroy(device);
                    mesh.destroy(device);
                    return Err(err);
                }
            };
            Ok(Self {
                triangle,
                mesh,
                field,
                current: 0,
            })
        }

        fn update(&mut self, time: f32) {
            if self.current == 1 {
                self.field.update(time);
            }
        }

        fn render(
            &self,
            device: &VulkanDevice,
            graph: &mut RenderGraph<'_>,
            target: TextureId,
            width: u32,
            height: u32,
            time: f32,
        ) {
            match self.current {
                0 => self
                    .mesh
                    .add_to_graph(device, graph, target, width, height, time),
                1 => self
                    .field
                    .add_to_graph(device, graph, target, width, height),
                _ => {
                    let aspect = width as f32 / height.max(1) as f32;
                    self.triangle
                        .add_to_graph(graph, target, aspect, time * 0.8);
                }
            }
        }

        fn destroy(self, device: &mut VulkanDevice) {
            self.triangle.destroy(device);
            self.mesh.destroy(device);
            self.field.destroy(device);
        }

        fn tapped(&mut self) {
            self.current = (self.current + 1) % SCENE_NAMES.len();
            log::info!("showing the {}", SCENE_NAMES[self.current]);
        }
    }

    /// The entry point that `android-activity` calls on its own thread.
    // SAFETY: `android_main` is the one symbol of this name in the library,
    // with the signature that `android-activity` declares for it.
    #[unsafe(no_mangle)]
    fn android_main(app: AndroidApp) {
        super::common::run_android::<Scenes>(app);
    }
}
