//! Playing a project: in a window, or offscreen for a screenshot.

use std::collections::{HashSet, VecDeque};
use std::path::Path;
use std::process::ExitCode;
use std::sync::Arc;
use std::time::Instant;

use tessaly::gpu::{AnyDevice, Backend, DeviceOptions, validation_error_count};
use tessaly::platform::Project;
use tessaly::play::{PlayOptions, ScenePlayer};
use tessaly::render::{Models, RenderGraph, SceneRenderer, TransientTextures};
use tessaly::rhi::{Access, Device, Format, Texture, TextureDesc, TextureUsage};
use winit::application::ApplicationHandler;
use winit::event::{ElementState, WindowEvent};
use winit::event_loop::{ActiveEventLoop, EventLoop};
use winit::keyboard::{KeyCode, PhysicalKey};
use winit::window::{Fullscreen, Window, WindowId};

use crate::RunOptions;

/// Frames a screenshot plays when `--frames` is not given.
const SCREENSHOT_FRAMES: u64 = 60;

/// What draws the game: the device and everything made with it.
struct Renderer {
    scene: Option<(SceneRenderer, Format)>,
    models: Models,
    transients: TransientTextures,
    /// Model files whose errors were already logged.
    reported: HashSet<String>,
    // Declared last: the device must outlive the resources above.
    device: AnyDevice,
}

impl Renderer {
    fn new(device: AnyDevice, root: &Path) -> Self {
        let info = device.info();
        log::info!("rendering on {} with {}", info.name, info.backend);
        Self {
            scene: None,
            models: Models::new(root),
            transients: TransientTextures::new(),
            reported: HashSet::new(),
            device,
        }
    }

    /// Draws the world into `target`: a texture of `format` left in
    /// `final_access`, `width` by `height` pixels.
    fn draw(
        &mut self,
        player: &ScenePlayer,
        (texture, format, final_access, width, height): (Texture, Format, Access, u32, u32),
    ) -> tessaly::Result<()> {
        if self.scene.as_ref().is_none_or(|(_, f)| *f != format) {
            if let Some((scene, _)) = self.scene.take() {
                scene.destroy(&mut self.device);
            }
            self.scene = Some((SceneRenderer::new(&mut self.device, format)?, format));
        }
        let (scene, _) = self.scene.as_mut().expect("created above");
        self.models.update(&mut self.device, player.world());
        for (path, error) in self.models.errors() {
            if self.reported.insert(path.to_owned()) {
                log::error!("cannot load {path}: {error}");
            }
        }
        let mut graph = RenderGraph::new();
        let target = graph.import_texture("target", texture, Access::Undefined, Some(final_access));
        scene.add_scenes_to_graph(
            &mut self.device,
            &mut graph,
            &self.models.scenes(),
            &player.camera(),
            &player.lighting(),
            target,
            width,
            height,
        )?;
        graph.execute(&mut self.device, &mut self.transients)?;
        Ok(())
    }

    fn shut_down(mut self) {
        if let Err(err) = self.device.wait_idle() {
            log::error!("wait_idle failed: {err}");
        }
        if let Some((scene, _)) = self.scene.take() {
            scene.destroy(&mut self.device);
        }
        self.models.destroy(&mut self.device);
        self.transients.clear(&mut self.device);
    }
}

/// Logs the scripts' errors that were not logged before.
fn report_script_errors(player: &ScenePlayer, reported: &mut HashSet<String>) {
    for (path, error) in player.script_errors() {
        if reported.insert(format!("{path}: {error}")) {
            log::error!("script {path}: {error}");
        }
    }
}

/// The name scripts use for a key, if they can see it.
fn script_key(code: KeyCode) -> Option<&'static str> {
    const LETTERS: [&str; 26] = [
        "a", "b", "c", "d", "e", "f", "g", "h", "i", "j", "k", "l", "m", "n", "o", "p", "q", "r",
        "s", "t", "u", "v", "w", "x", "y", "z",
    ];
    const DIGITS: [&str; 10] = ["0", "1", "2", "3", "4", "5", "6", "7", "8", "9"];
    const LETTER_CODES: [KeyCode; 26] = [
        KeyCode::KeyA,
        KeyCode::KeyB,
        KeyCode::KeyC,
        KeyCode::KeyD,
        KeyCode::KeyE,
        KeyCode::KeyF,
        KeyCode::KeyG,
        KeyCode::KeyH,
        KeyCode::KeyI,
        KeyCode::KeyJ,
        KeyCode::KeyK,
        KeyCode::KeyL,
        KeyCode::KeyM,
        KeyCode::KeyN,
        KeyCode::KeyO,
        KeyCode::KeyP,
        KeyCode::KeyQ,
        KeyCode::KeyR,
        KeyCode::KeyS,
        KeyCode::KeyT,
        KeyCode::KeyU,
        KeyCode::KeyV,
        KeyCode::KeyW,
        KeyCode::KeyX,
        KeyCode::KeyY,
        KeyCode::KeyZ,
    ];
    const DIGIT_CODES: [KeyCode; 10] = [
        KeyCode::Digit0,
        KeyCode::Digit1,
        KeyCode::Digit2,
        KeyCode::Digit3,
        KeyCode::Digit4,
        KeyCode::Digit5,
        KeyCode::Digit6,
        KeyCode::Digit7,
        KeyCode::Digit8,
        KeyCode::Digit9,
    ];
    if let Some(i) = LETTER_CODES.iter().position(|&c| c == code) {
        return Some(LETTERS[i]);
    }
    if let Some(i) = DIGIT_CODES.iter().position(|&c| c == code) {
        return Some(DIGITS[i]);
    }
    Some(match code {
        KeyCode::Space => "space",
        KeyCode::ShiftLeft | KeyCode::ShiftRight => "shift",
        KeyCode::ControlLeft | KeyCode::ControlRight => "ctrl",
        KeyCode::ArrowUp => "up",
        KeyCode::ArrowDown => "down",
        KeyCode::ArrowLeft => "left",
        KeyCode::ArrowRight => "right",
        _ => return None,
    })
}

struct App {
    title: String,
    size: (u32, u32),
    root: std::path::PathBuf,
    player: ScenePlayer,
    window: Option<Arc<Window>>,
    renderer: Option<Renderer>,
    held: HashSet<KeyCode>,
    reported: HashSet<String>,
    last_frame: Instant,
    /// The lengths of the last frames, for the frame rate in the log.
    frame_times: VecDeque<f32>,
    frames: u64,
    frame_limit: Option<u64>,
    backend: Backend,
    failed: bool,
}

impl App {
    fn fail(&mut self, event_loop: &ActiveEventLoop, message: String) {
        log::error!("{message}");
        self.failed = true;
        event_loop.exit();
    }

    fn frame(&mut self) -> tessaly::Result<()> {
        let now = Instant::now();
        let dt = (now - self.last_frame).as_secs_f32().min(0.1);
        self.last_frame = now;
        let keys = self
            .held
            .iter()
            .filter_map(|&code| script_key(code))
            .map(str::to_owned)
            .collect();
        self.player.set_keys(keys);
        self.player.update(dt);
        report_script_errors(&self.player, &mut self.reported);

        let Some(renderer) = &mut self.renderer else {
            return Ok(());
        };
        let Some(frame) = renderer.device.begin_frame()? else {
            return Ok(()); // Minimized.
        };
        let backbuffer = frame.backbuffer.expect("the device has a window");
        let desc = renderer
            .device
            .texture_desc(backbuffer)
            .expect("the backbuffer is a live texture");
        renderer.draw(
            &self.player,
            (
                backbuffer,
                desc.format,
                Access::Present,
                desc.width,
                desc.height,
            ),
        )?;
        renderer.device.end_frame()?;
        self.frames += 1;
        self.frame_times.push_back(dt);
        if self.frame_times.len() > 600 {
            self.frame_times.pop_front();
        }
        if self.frames.is_multiple_of(600) {
            let average = self.frame_times.iter().sum::<f32>() / self.frame_times.len() as f32;
            log::info!(
                "{} frames, {:.0} frames per second",
                self.frames,
                1.0 / average.max(1e-6)
            );
        }
        Ok(())
    }
}

impl ApplicationHandler for App {
    fn suspended(&mut self, _event_loop: &ActiveEventLoop) {
        // Where the platform takes the window away, draw again from
        // `resumed`.
        if let Some(renderer) = self.renderer.take() {
            renderer.shut_down();
        }
        self.window = None;
        self.held.clear();
    }

    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.renderer.is_some() {
            return;
        }
        let attributes = Window::default_attributes()
            .with_title(self.title.clone())
            .with_inner_size(winit::dpi::LogicalSize::new(self.size.0, self.size.1));
        let window = match event_loop.create_window(attributes) {
            Ok(window) => Arc::new(window),
            Err(err) => return self.fail(event_loop, format!("cannot create the window: {err}")),
        };
        let size = window.inner_size();
        let device = match AnyDevice::new(
            window.clone(),
            size.width,
            size.height,
            self.backend,
            &DeviceOptions::new(self.title.clone()),
        ) {
            Ok(device) => device,
            Err(err) => {
                return self.fail(event_loop, format!("cannot create the GPU device: {err}"));
            }
        };
        self.renderer = Some(Renderer::new(device, &self.root));
        self.last_frame = Instant::now();
        window.request_redraw();
        self.window = Some(window);
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::Resized(size) => {
                if let Some(renderer) = &mut self.renderer {
                    renderer.device.resize(size.width, size.height);
                }
            }
            WindowEvent::KeyboardInput { event, .. } => {
                let PhysicalKey::Code(code) = event.physical_key else {
                    return;
                };
                match (event.state, code) {
                    (ElementState::Pressed, KeyCode::Escape) => event_loop.exit(),
                    (ElementState::Pressed, KeyCode::F11) if !event.repeat => {
                        if let Some(window) = &self.window {
                            let full = window.fullscreen().is_some();
                            window.set_fullscreen((!full).then_some(Fullscreen::Borderless(None)));
                        }
                    }
                    (ElementState::Pressed, code) => {
                        self.held.insert(code);
                    }
                    (ElementState::Released, code) => {
                        self.held.remove(&code);
                    }
                }
            }
            WindowEvent::Focused(false) => self.held.clear(),
            WindowEvent::RedrawRequested => {
                if let Err(err) = self.frame() {
                    return self.fail(event_loop, format!("frame failed: {err}"));
                }
                if self.frame_limit.is_some_and(|limit| self.frames >= limit) {
                    event_loop.exit();
                    return;
                }
                if let Some(window) = &self.window {
                    window.request_redraw();
                }
            }
            _ => {}
        }
    }

    fn exiting(&mut self, _event_loop: &ActiveEventLoop) {
        // GPU objects must be destroyed before the window.
        if let Some(renderer) = self.renderer.take() {
            renderer.shut_down();
        }
    }
}

/// Plays `frames` frames of 1/60 s offscreen, `width` by `height` pixels,
/// and saves the last as a PNG.
fn screenshot(
    player: &mut ScenePlayer,
    (width, height): (u32, u32),
    frames: u64,
    path: &Path,
    backend: Backend,
) -> Result<(), String> {
    // Rgba, not the swapchain's Bgra: the bytes go straight into the PNG.
    const FORMAT: Format = Format::Rgba8Srgb;
    let device = AnyDevice::new_headless(backend, &DeviceOptions::new("tessaly_runtime"))
        .map_err(|e| format!("cannot create the GPU device: {e}"))?;
    let mut renderer = Renderer::new(device, player.root());
    let target = renderer
        .device
        .create_texture(
            &TextureDesc::new_2d(
                width,
                height,
                FORMAT,
                TextureUsage::COLOR_ATTACHMENT | TextureUsage::TRANSFER_SRC,
            ),
            "screenshot",
        )
        .map_err(|e| e.to_string())?;
    let mut reported = HashSet::new();
    let mut draw = || -> tessaly::Result<Vec<u8>> {
        for _ in 0..frames.max(1) {
            player.update(1.0 / 60.0);
            report_script_errors(player, &mut reported);
            renderer
                .device
                .begin_frame()?
                .expect("headless frames always run");
            renderer.draw(player, (target, FORMAT, Access::TransferSrc, width, height))?;
            renderer.device.end_frame()?;
        }
        renderer.device.wait_idle()?;
        Ok(renderer.device.read_texture(target, Access::TransferSrc)?)
    };
    let pixels = draw();
    renderer.device.destroy_texture(target);
    renderer.shut_down();
    let pixels = pixels.map_err(|e| e.to_string())?;

    if let Some(dir) = path.parent().filter(|dir| !dir.as_os_str().is_empty()) {
        std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    let file = std::fs::File::create(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut encoder = png::Encoder::new(std::io::BufWriter::new(file), width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.set_source_srgb(png::SrgbRenderingIntent::Perceptual);
    let mut writer = encoder.write_header().map_err(|e| e.to_string())?;
    writer.write_image_data(&pixels).map_err(|e| e.to_string())
}

/// Plays `project` as `options` say, and returns the process's exit code.
pub(crate) fn run(project: &Project, options: &RunOptions) -> ExitCode {
    let manifest = project.manifest();
    let scene = options.scene.as_deref().unwrap_or(&manifest.start_scene);
    log::info!("playing {} {} ({scene})", manifest.name, manifest.version);
    let play_options = if options.screenshot.is_some() {
        PlayOptions::silent()
    } else {
        PlayOptions::default()
    };
    let mut player = match ScenePlayer::open(project, Some(scene), &play_options) {
        Ok(player) => player,
        Err(err) => {
            log::error!("cannot play {scene}: {err}");
            return ExitCode::FAILURE;
        }
    };
    let size = (manifest.window.width, manifest.window.height);

    let failed = if let Some(path) = &options.screenshot {
        let frames = options.frames.unwrap_or(SCREENSHOT_FRAMES);
        match screenshot(&mut player, size, frames, path, options.backend) {
            Ok(()) => {
                log::info!("saved {}", path.display());
                false
            }
            Err(err) => {
                log::error!("screenshot failed: {err}");
                true
            }
        }
    } else {
        let event_loop = match EventLoop::new() {
            Ok(event_loop) => event_loop,
            Err(err) => {
                log::error!("cannot create the event loop: {err}");
                return ExitCode::FAILURE;
            }
        };
        let mut app = App {
            title: manifest.title().to_owned(),
            size,
            root: project.root().to_path_buf(),
            player,
            window: None,
            renderer: None,
            held: HashSet::new(),
            reported: HashSet::new(),
            last_frame: Instant::now(),
            frame_times: VecDeque::new(),
            frames: 0,
            frame_limit: options.frames,
            backend: options.backend,
            failed: false,
        };
        if let Err(err) = event_loop.run_app(&mut app) {
            log::error!("event loop error: {err}");
            app.failed = true;
        }
        if let Some(renderer) = app.renderer.take() {
            renderer.shut_down();
        }
        log::info!("frames drawn: {}", app.frames);
        app.failed
    };
    let errors = validation_error_count();
    if errors > 0 {
        log::error!("validation errors: {errors}");
    } else if cfg!(debug_assertions) {
        log::info!("validation errors: 0");
    }
    if failed || errors > 0 {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_have_the_names_scripts_use() {
        assert_eq!(script_key(KeyCode::KeyW), Some("w"));
        assert_eq!(script_key(KeyCode::KeyZ), Some("z"));
        assert_eq!(script_key(KeyCode::Digit7), Some("7"));
        assert_eq!(script_key(KeyCode::ShiftRight), Some("shift"));
        assert_eq!(script_key(KeyCode::ArrowLeft), Some("left"));
        assert_eq!(script_key(KeyCode::Space), Some("space"));
        assert_eq!(script_key(KeyCode::F1), None);
    }
}
