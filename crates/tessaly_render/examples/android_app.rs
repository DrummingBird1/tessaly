//! The examples as an Android app: the atrium first, where the left half of
//! the screen moves and the right half looks around; each tap moves on to the
//! next scene (PBR scene, textured mesh, cube field, triangle, then back).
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
    use super::common::atrium::AtriumScene;
    use super::common::scenes::{CubeFieldScene, MeshScene, PbrScene, TriangleScene};
    use tessaly_render::encode::CookTarget;
    use tessaly_render::{CameraInput, RenderGraph, TextureId};
    use tessaly_rhi::{Device, Format, Result};
    use tessaly_rhi_vulkan::VulkanDevice;
    use winit::platform::android::activity::AndroidApp;

    const SCENE_NAMES: [&str; 5] = [
        "atrium",
        "PBR scene",
        "textured mesh",
        "cube field",
        "triangle",
    ];

    struct Scenes {
        triangle: TriangleScene,
        mesh: MeshScene,
        field: CubeFieldScene,
        pbr: PbrScene,
        atrium: AtriumScene,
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
            // Scenes cooked for phones use ASTC; fall back to what the GPU
            // samples where it has no ASTC.
            let textures = if device.info().supports_astc {
                CookTarget::Mobile
            } else {
                CookTarget::native(device.info())
            };
            let pbr = match PbrScene::new(device, format, textures) {
                Ok(pbr) => pbr,
                Err(err) => {
                    triangle.destroy(device);
                    mesh.destroy(device);
                    field.destroy(device);
                    return Err(err);
                }
            };
            let atrium = match AtriumScene::new(device, format, textures) {
                Ok(atrium) => atrium,
                Err(err) => {
                    triangle.destroy(device);
                    mesh.destroy(device);
                    field.destroy(device);
                    pbr.destroy(device);
                    return Err(err);
                }
            };
            Ok(Self {
                triangle,
                mesh,
                field,
                pbr,
                atrium,
                current: 0,
            })
        }

        fn update(&mut self, time: f32, dt: f32, input: &CameraInput) {
            match self.current {
                0 => self.atrium.update(time, dt, input),
                3 => self.field.update(time),
                _ => {}
            }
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
            let result = match self.current {
                0 => self
                    .atrium
                    .add_to_graph(device, graph, target, width, height, time),
                1 => self
                    .pbr
                    .add_to_graph(device, graph, target, width, height, time),
                2 => {
                    self.mesh
                        .add_to_graph(device, graph, target, width, height, time);
                    Ok(())
                }
                3 => {
                    self.field
                        .add_to_graph(device, graph, target, width, height);
                    Ok(())
                }
                _ => {
                    let aspect = width as f32 / height.max(1) as f32;
                    self.triangle
                        .add_to_graph(graph, target, aspect, time * 0.8);
                    Ok(())
                }
            };
            if let Err(err) = result {
                log::error!("rendering failed: {err}");
            }
        }

        fn destroy(self, device: &mut VulkanDevice) {
            self.triangle.destroy(device);
            self.mesh.destroy(device);
            self.field.destroy(device);
            self.pbr.destroy(device);
            self.atrium.destroy(device);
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
