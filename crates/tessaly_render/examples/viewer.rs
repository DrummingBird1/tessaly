//! Shows a glTF file or a cooked `.tscene` with the scene renderer, and walks
//! through it like the atrium example.
//!
//! With `--watch` (and the `hot-reload` feature), the scene is reloaded when
//! a file in its directory changes, and the renderer's shaders are recompiled
//! and swapped in when a `.slang` file in `crates/tessaly_render/shaders`
//! changes. A shader with errors keeps the old one and logs the errors.
//!
//! ```text
//! cargo run -p tessaly_render --example viewer -- scene.gltf
//! cargo run -p tessaly_render --features hot-reload --example viewer -- scene.gltf --watch
//! ```

mod common;

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use common::Example;
use tessaly_assets::SceneData;
use tessaly_math::Vec3;
use tessaly_render::encode::{CookTarget, encode_scene};
use tessaly_render::{
    CameraInput, FpsCamera, GpuScene, Lighting, RenderGraph, SceneRenderer, TextureId,
};
use tessaly_rhi::{Device, Error, Format, Result};
use tessaly_rhi_vulkan::VulkanDevice;

struct Viewer {
    #[cfg_attr(not(feature = "hot-reload"), allow(dead_code))]
    path: PathBuf,
    renderer: SceneRenderer,
    scene: GpuScene,
    camera: FpsCamera,
    #[cfg(feature = "hot-reload")]
    watch: Option<hot_reload::Watch>,
}

/// Reads the scene: a cooked scene as it is, a glTF file imported and its
/// textures compressed for this GPU.
fn load(device: &mut VulkanDevice, path: &Path) -> Result<SceneData> {
    let failed = |e: &dyn std::fmt::Display| Error::Backend(format!("{}: {e}", path.display()));
    let data = if path.extension().is_some_and(|ext| ext == "tscene") {
        let bytes = std::fs::read(path).map_err(|e| failed(&e))?;
        tessaly_assets::read_scene(&bytes).map_err(|e| failed(&e))?
    } else {
        let mut data = tessaly_assets::import_gltf(path).map_err(|e| failed(&e))?;
        let target = CookTarget::native(device.info());
        encode_scene(device, &mut data, target)?;
        data
    };
    log::info!(
        "{}: {} nodes, {} meshes, {} textures",
        path.display(),
        data.nodes.len(),
        data.meshes.len(),
        data.textures.len()
    );
    Ok(data)
}

/// A camera that sees the whole scene, moving at a speed that suits its size.
fn camera_for(scene: &GpuScene) -> FpsCamera {
    let bounds = scene.bounds();
    let (center, size) = if bounds.is_empty() {
        (Vec3::ZERO, 1.0)
    } else {
        (bounds.center(), bounds.half_extents().length().max(0.01))
    };
    let mut camera = FpsCamera::looking_at(center + Vec3::new(0.0, 0.4, 1.6) * size, center);
    camera.speed = size * 0.5;
    camera
}

impl Example for Viewer {
    const TITLE: &'static str = "viewer";
    const ARGUMENTS: bool = true;

    fn new(device: &mut VulkanDevice, format: Format) -> Result<Self> {
        let mut path = None;
        let mut watch = false;
        for arg in common::extra_args() {
            match arg.as_str() {
                "--watch" => watch = true,
                _ if path.is_none() && !arg.starts_with("--") => path = Some(PathBuf::from(arg)),
                _ => return Err(Error::InvalidUsage(format!("unknown argument: {arg}"))),
            }
        }
        let path = path.ok_or_else(|| {
            Error::InvalidUsage(
                "usage: viewer <scene.gltf | scene.glb | scene.tscene> [--watch]".into(),
            )
        })?;
        let data = load(device, &path)?;
        let scene = GpuScene::upload(device, &data)?;
        let renderer = match SceneRenderer::new(device, format) {
            Ok(renderer) => renderer,
            Err(err) => {
                scene.destroy(device);
                return Err(err);
            }
        };
        if watch && !cfg!(feature = "hot-reload") {
            log::warn!("--watch needs the hot-reload feature: cargo run --features hot-reload ...");
        }
        let camera = camera_for(&scene);
        Ok(Self {
            #[cfg(feature = "hot-reload")]
            watch: watch.then(|| hot_reload::Watch::new(&path)).flatten(),
            path,
            renderer,
            scene,
            camera,
        })
    }

    fn update(&mut self, _time: f32, dt: f32, input: &CameraInput) {
        self.camera.update(input, dt);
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
        #[cfg(feature = "hot-reload")]
        self.reload(device);
        if let Err(err) = self.renderer.add_to_graph(
            device,
            graph,
            &self.scene,
            &self.camera.camera(),
            &Lighting::default(),
            target,
            width,
            height,
        ) {
            log::error!("rendering failed: {err}");
        }
    }

    fn destroy(self, device: &mut VulkanDevice) {
        self.renderer.destroy(device);
        self.scene.destroy(device);
    }
}

#[cfg(feature = "hot-reload")]
impl Viewer {
    /// Swaps in a changed scene or changed shaders. Failures keep what was
    /// there and are logged.
    fn reload(&mut self, device: &mut VulkanDevice) {
        let Some(watch) = &mut self.watch else { return };
        let (scene_changed, shaders) = watch.poll();
        if scene_changed {
            match load(device, &self.path).and_then(|data| GpuScene::upload(device, &data)) {
                Ok(scene) => {
                    // The device frees the old scene's resources once the
                    // GPU is done with them.
                    std::mem::replace(&mut self.scene, scene).destroy(device);
                    log::info!("reloaded {}", self.path.display());
                }
                Err(err) => log::error!("keeping the old scene: {err}"),
            }
        }
        for shader in shaders {
            match shader.result {
                Ok(compiled) => {
                    match self
                        .renderer
                        .reload_shader(device, &shader.name, compiled.code)
                    {
                        Ok(true) => log::info!("reloaded shader {}", shader.name),
                        Ok(false) => {}
                        Err(err) => log::error!("keeping the old {} shader: {err}", shader.name),
                    }
                }
                Err(err) => log::error!("keeping the old {} shader: {err}", shader.name),
            }
        }
    }
}

#[cfg(feature = "hot-reload")]
mod hot_reload {
    use std::path::{Path, PathBuf};

    use tessaly_core::watch::FileWatcher;
    use tessaly_shader::{Compiler, ReloadedShader, ShaderReloader};

    /// Watches the scene's directory and the renderer's shader sources.
    pub struct Watch {
        files: FileWatcher,
        scene_dir: PathBuf,
        shaders: Option<ShaderReloader>,
    }

    impl Watch {
        pub fn new(scene: &Path) -> Option<Self> {
            let scene_dir = scene
                .parent()
                .filter(|dir| !dir.as_os_str().is_empty())
                .unwrap_or(Path::new("."))
                .to_owned();
            let mut files = match FileWatcher::new() {
                Ok(files) => files,
                Err(err) => {
                    log::error!("{err}");
                    return None;
                }
            };
            if let Err(err) = files.watch(&scene_dir) {
                log::error!("{err}");
                return None;
            }
            let shader_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("shaders");
            let shaders = match Compiler::find() {
                Ok(compiler) => ShaderReloader::new(compiler, shader_dir)
                    .inspect_err(|err| log::error!("{err}"))
                    .ok(),
                Err(err) => {
                    log::warn!("shaders are not reloaded: {err}");
                    None
                }
            };
            log::info!("watching {} for changes", scene_dir.display());
            Some(Self {
                files,
                scene_dir,
                shaders,
            })
        }

        /// Whether a file next to the scene changed, and the recompiled
        /// shaders.
        pub fn poll(&mut self) -> (bool, Vec<ReloadedShader>) {
            let scene_changed = !self.files.changed().is_empty();
            if scene_changed {
                log::info!("{} changed", self.scene_dir.display());
            }
            let shaders = self
                .shaders
                .as_mut()
                .map(ShaderReloader::poll)
                .unwrap_or_default();
            (scene_changed, shaders)
        }
    }
}

fn main() -> ExitCode {
    common::run::<Viewer>()
}
