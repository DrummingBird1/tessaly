//! The Tessaly editor (RFC 0007).
//!
//! ```text
//! tessaly_editor [project directory] [--open path.scene.ron] [--frames N]
//!                [--screenshot out.png] [--backend auto|vulkan|d3d12]
//!                [--select NAME,...] [--gizmo move|rotate|scale] [--local]
//!                [--translate X,Y,Z] [--rotate x|y|z,DEGREES] [--scale X,Y,Z]
//!                [--save out.scene.ron]
//! ```
//!
//! The project directory defaults to the current one. Models and scenes are
//! stored with paths relative to it. `--frames` closes the editor after that
//! many frames, for smoke tests; like the examples, the editor then exits
//! with code 1 if the Vulkan validation layers or the Direct3D 12 debug
//! layer reported errors. `--backend` chooses the graphics API; without it
//! the `TESSALY_BACKEND` environment variable does.
//! `--screenshot` opens no window: it draws a few frames offscreen at
//! 1600×900 and saves the last one as a PNG.
//!
//! The other options script an edit, for tests. `--select` selects the
//! entities with the given names, and `--gizmo` and `--local` choose the
//! transform handles, as a screenshot then shows them. `--translate`,
//! `--rotate` and `--scale` change the selection around its pivot as the
//! handles do, along the handles' axes, each as one undo step, in the order
//! given. The editor then checks that undoing them gives back the opened
//! scene and redoing them the edited one, and fails if not. `--save` writes
//! the scene to a file (a path, not one in the project). With edits or
//! `--save` but neither `--frames` nor `--screenshot`, no window opens.

mod editor;
mod gizmo;
mod history;
mod inspector;
mod selection;
mod viewport;

use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;
use std::time::Instant;

use editor::{Editor, FrameInfo, Request, VIEWPORT_TEXTURE};
use gizmo::{Delta, Mode, Space};
use tessaly::gpu::{AnyDevice, Backend, DeviceOptions, validation_error_count};
use tessaly_core::watch::FileWatcher;
use tessaly_math::{Quat, Vec3};
use tessaly_render::{
    EguiRenderer, Lighting, Models, RenderGraph, RenderStats, SceneRenderer, TransientTextures,
};
use tessaly_rhi::{
    Access, Device, Format, LoadOp, Result, StoreOp, Texture, TextureDesc, TextureUsage,
};
use winit::application::ApplicationHandler;
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, EventLoop};
use winit::window::{Window, WindowId};

/// The format of the rendered viewport, which egui samples.
const VIEWPORT_FORMAT: Format = Format::Rgba8Srgb;

struct Gpu {
    egui: Option<(EguiRenderer, Format)>,
    scene: SceneRenderer,
    models: Models,
    transients: TransientTextures,
    // Declared last: the device must outlive the resources above.
    device: AnyDevice,
}

impl Gpu {
    fn shut_down(mut self) {
        if let Err(err) = self.device.wait_idle() {
            log::error!("wait_idle failed: {err}");
        }
        if let Some((egui, _)) = self.egui.take() {
            egui.destroy(&mut self.device);
        }
        self.scene.destroy(&mut self.device);
        self.models.destroy(&mut self.device);
        self.transients.clear(&mut self.device);
    }

    /// Records the viewport and the interface into a render graph that
    /// draws to `target`: a texture, the access it is left in, and its
    /// size. The egui renderer must exist.
    fn record(
        &mut self,
        ctx: &egui::Context,
        editor: &Editor,
        output: &mut egui::FullOutput,
        (texture, final_access, width, height): (Texture, Access, u32, u32),
    ) -> Result<RenderStats> {
        let (egui_renderer, _) = self.egui.as_mut().expect("the egui renderer exists");
        let mut graph = RenderGraph::new();
        let target = graph.import_texture("target", texture, Access::Undefined, Some(final_access));
        graph
            .add_pass("clear")
            .color(target, LoadOp::Clear([0.1, 0.1, 0.1, 1.0]), StoreOp::Store)
            .execute(|_, _| {});
        let [viewport_width, viewport_height] = editor.viewport_size;
        let viewport = graph.create_texture(
            "viewport",
            TextureDesc::new_2d(
                viewport_width,
                viewport_height,
                VIEWPORT_FORMAT,
                TextureUsage::COLOR_ATTACHMENT | TextureUsage::SAMPLED,
            ),
        );
        let scenes = self.models.scenes();
        let stats = self.scene.add_scenes_to_graph(
            &mut self.device,
            &mut graph,
            &scenes,
            &editor.camera.camera(),
            &Lighting::default(),
            viewport,
            viewport_width,
            viewport_height,
        )?;
        let primitives =
            ctx.tessellate(std::mem::take(&mut output.shapes), output.pixels_per_point);
        egui_renderer.update_textures(&mut self.device, &mut output.textures_delta)?;
        egui_renderer.add_to_graph(
            &mut self.device,
            &mut graph,
            target,
            width,
            height,
            output.pixels_per_point,
            &primitives,
            &[(VIEWPORT_TEXTURE, viewport)],
        )?;
        graph.execute(&mut self.device, &mut self.transients)?;
        Ok(stats)
    }
}

struct App {
    window: Option<Arc<Window>>,
    egui_state: Option<egui_winit::State>,
    ctx: egui::Context,
    gpu: Option<Gpu>,
    editor: Editor,
    watcher: Option<FileWatcher>,
    last_frame: Instant,
    stats: String,
    frames: u64,
    frame_limit: Option<u64>,
    backend: Backend,
    failed: bool,
}

impl App {
    fn frame(&mut self, event_loop: &ActiveEventLoop) -> Result<()> {
        let (Some(window), Some(state), Some(gpu)) =
            (&self.window, &mut self.egui_state, &mut self.gpu)
        else {
            return Ok(());
        };
        let now = Instant::now();
        let dt = (now - self.last_frame).as_secs_f32().clamp(0.0, 0.1);
        self.last_frame = now;

        // The interface, which may change the world.
        let raw = state.take_egui_input(window);
        let info = FrameInfo {
            models: &gpu.models,
            dt,
            stats: self.stats.clone(),
        };
        let editor = &mut self.editor;
        let mut output = self.ctx.run_ui(raw, |ui| editor.ui(ui, &info));
        state.handle_platform_output(window, std::mem::take(&mut output.platform_output));
        for request in self.editor.take_requests() {
            match request {
                Request::ReloadModels => gpu.models.reload_all(&mut gpu.device),
                Request::Quit => event_loop.exit(),
            }
        }

        // Model files changed on disk are loaded again.
        if let Some(watcher) = &mut self.watcher {
            for path in watcher.changed() {
                if let Some(relative) = editor::relative_path(self.editor.project(), &path) {
                    if relative.ends_with(".wasm") {
                        self.editor.reload_script(&relative);
                    } else if relative.ends_with(".wav") || relative.ends_with(".ogg") {
                        self.editor.reload_sound(&relative);
                    } else {
                        gpu.models.reload(&mut gpu.device, &relative);
                    }
                }
            }
        }
        self.editor.update(dt);
        gpu.models.update(&mut gpu.device, &self.editor.world);

        let Some(frame) = gpu.device.begin_frame()? else {
            output.textures_delta.clear();
            return Ok(()); // Minimized.
        };
        let backbuffer = frame.backbuffer.expect("the device has a window");
        let desc = gpu
            .device
            .texture_desc(backbuffer)
            .expect("the backbuffer is a live texture");
        if gpu
            .egui
            .as_ref()
            .is_none_or(|(_, format)| *format != desc.format)
        {
            if let Some((old, _)) = gpu.egui.take() {
                old.destroy(&mut gpu.device);
            }
            gpu.egui = Some((
                EguiRenderer::new(&mut gpu.device, desc.format)?,
                desc.format,
            ));
            // A new renderer has none of egui's textures: send them again.
            self.ctx.set_fonts(egui::FontDefinitions::default());
        }
        let target = (backbuffer, Access::Present, desc.width, desc.height);
        let stats = gpu.record(&self.ctx, &self.editor, &mut output, target)?;
        gpu.device.end_frame()?;
        let (egui_renderer, _) = gpu.egui.as_mut().expect("created above");
        egui_renderer.free_textures(&mut gpu.device, &mut output.textures_delta);

        self.frames += 1;
        if self.frames.is_multiple_of(30) {
            let gpu_ms = gpu
                .device
                .gpu_timings()
                .first()
                .map_or(0.0, |t| t.milliseconds);
            self.stats = format!(
                "{} entities · {}/{} instances visible · {} draws · GPU {gpu_ms:.2} ms",
                self.editor.world.len(),
                stats.visible_instances,
                stats.instances,
                stats.draws
            );
        }
        Ok(())
    }
}

impl ApplicationHandler for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.gpu.is_some() {
            return;
        }
        let attributes = Window::default_attributes()
            .with_title("Tessaly Editor")
            .with_inner_size(winit::dpi::LogicalSize::new(1600.0, 900.0));
        let window = match event_loop.create_window(attributes) {
            Ok(window) => Arc::new(window),
            Err(err) => {
                log::error!("failed to create window: {err}");
                self.failed = true;
                event_loop.exit();
                return;
            }
        };
        let size = window.inner_size();
        let options = DeviceOptions::new("Tessaly Editor");
        let mut device = match AnyDevice::new(
            window.clone(),
            size.width,
            size.height,
            self.backend,
            &options,
        ) {
            Ok(device) => device,
            Err(err) => {
                log::error!("failed to initialize the GPU: {err}");
                self.failed = true;
                event_loop.exit();
                return;
            }
        };
        log_device(&device);
        let scene = match SceneRenderer::new(&mut device, VIEWPORT_FORMAT) {
            Ok(scene) => scene,
            Err(err) => {
                log::error!("failed to create the scene renderer: {err}");
                self.failed = true;
                event_loop.exit();
                return;
            }
        };
        self.egui_state = Some(egui_winit::State::new(
            self.ctx.clone(),
            egui::ViewportId::ROOT,
            &window,
            Some(window.scale_factor() as f32),
            window.theme(),
            None,
        ));
        self.gpu = Some(Gpu {
            egui: None,
            scene,
            models: Models::new(self.editor.project().to_path_buf()),
            transients: TransientTextures::new(),
            device,
        });
        window.request_redraw();
        self.window = Some(window);
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        if let (Some(window), Some(state)) = (&self.window, &mut self.egui_state) {
            let _ = state.on_window_event(window, &event);
        }
        match event {
            WindowEvent::CloseRequested => {
                if self.editor.is_dirty() {
                    log::warn!("closing with unsaved changes");
                }
                event_loop.exit();
            }
            WindowEvent::Resized(size) => {
                if let Some(gpu) = &mut self.gpu {
                    gpu.device.resize(size.width, size.height);
                }
            }
            WindowEvent::RedrawRequested => {
                if let Err(err) = self.frame(event_loop) {
                    log::error!("frame failed: {err}");
                    self.failed = true;
                    event_loop.exit();
                    return;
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
        if let Some(gpu) = self.gpu.take() {
            gpu.shut_down();
        }
    }
}

/// Draws the editor offscreen and saves the last frame as a PNG.
fn screenshot(
    editor: &mut Editor,
    path: &std::path::Path,
    backend: Backend,
) -> std::result::Result<(), String> {
    const WIDTH: u32 = 1600;
    const HEIGHT: u32 = 900;
    /// Enough frames for egui's layout to settle.
    const FRAMES: u32 = 4;
    // Rgba, not the swapchain's Bgra: the bytes go straight into the PNG.
    const FORMAT: Format = Format::Rgba8Srgb;

    let mut device = AnyDevice::new_headless(backend, &DeviceOptions::new("Tessaly Editor"))
        .map_err(|e| e.to_string())?;
    log_device(&device);
    let scene = SceneRenderer::new(&mut device, VIEWPORT_FORMAT).map_err(|e| e.to_string())?;
    let egui = EguiRenderer::new(&mut device, FORMAT).map_err(|e| e.to_string())?;
    let target = device
        .create_texture(
            &TextureDesc::new_2d(
                WIDTH,
                HEIGHT,
                FORMAT,
                TextureUsage::COLOR_ATTACHMENT | TextureUsage::TRANSFER_SRC,
            ),
            "screenshot",
        )
        .map_err(|e| e.to_string())?;
    let mut gpu = Gpu {
        egui: Some((egui, FORMAT)),
        scene,
        models: Models::new(editor.project().to_path_buf()),
        transients: TransientTextures::new(),
        device,
    };
    let ctx = egui::Context::default();
    let mut draw = || -> Result<()> {
        let dt = 1.0 / 60.0;
        for _ in 0..FRAMES {
            let raw = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(WIDTH as f32, HEIGHT as f32),
                )),
                ..egui::RawInput::default()
            };
            let info = FrameInfo {
                models: &gpu.models,
                dt,
                stats: String::new(),
            };
            let mut output = ctx.run_ui(raw, |ui| editor.ui(ui, &info));
            editor.take_requests();
            editor.update(dt);
            gpu.models.update(&mut gpu.device, &editor.world);
            gpu.device
                .begin_frame()?
                .expect("headless frames always run");
            gpu.record(
                &ctx,
                editor,
                &mut output,
                (target, Access::TransferSrc, WIDTH, HEIGHT),
            )?;
            gpu.device.end_frame()?;
            let (egui, _) = gpu.egui.as_mut().expect("created above");
            egui.free_textures(&mut gpu.device, &mut output.textures_delta);
        }
        gpu.device.wait_idle()
    };
    let drawn = draw();
    let pixels = drawn.and_then(|()| gpu.device.read_texture(target, Access::TransferSrc));
    gpu.device.destroy_texture(target);
    gpu.shut_down();
    let pixels = pixels.map_err(|e| e.to_string())?;

    if let Some(dir) = path.parent().filter(|dir| !dir.as_os_str().is_empty()) {
        std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    let file = std::fs::File::create(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut encoder = png::Encoder::new(std::io::BufWriter::new(file), WIDTH, HEIGHT);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.set_source_srgb(png::SrgbRenderingIntent::Perceptual);
    let mut writer = encoder.write_header().map_err(|e| e.to_string())?;
    writer.write_image_data(&pixels).map_err(|e| e.to_string())
}

/// A scripted change of the selection, in the handles' axes.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Edit {
    Translate(Vec3),
    /// Around axis 0, 1 or 2, by degrees.
    Rotate(usize, f32),
    Scale(Vec3),
}

struct Args {
    project: PathBuf,
    open: Option<String>,
    frames: Option<u64>,
    screenshot: Option<PathBuf>,
    backend: Backend,
    select: Option<Vec<String>>,
    gizmo: Option<Mode>,
    local: bool,
    edits: Vec<Edit>,
    save: Option<PathBuf>,
}

fn parse_vec3(text: &str) -> std::result::Result<Vec3, String> {
    let numbers: Vec<f32> = text
        .split(',')
        .map(|n| n.trim().parse::<f32>())
        .collect::<std::result::Result<_, _>>()
        .map_err(|_| format!("not three numbers: {text}"))?;
    match numbers[..] {
        [x, y, z] => Ok(Vec3::new(x, y, z)),
        _ => Err(format!("not three numbers: {text}")),
    }
}

fn parse_rotation(text: &str) -> std::result::Result<Edit, String> {
    let (axis, degrees) = text
        .split_once(',')
        .ok_or_else(|| format!("not an axis and an angle: {text}"))?;
    let axis = match axis.trim() {
        "x" | "X" => 0,
        "y" | "Y" => 1,
        "z" | "Z" => 2,
        other => return Err(format!("not an axis: {other}")),
    };
    let degrees = degrees
        .trim()
        .parse()
        .map_err(|_| format!("not an angle: {degrees}"))?;
    Ok(Edit::Rotate(axis, degrees))
}

/// Selects entities and applies the scripted edits, then checks undo and
/// redo and saves the scene, as `args` asks.
fn edit_scene(editor: &mut Editor, args: &Args) -> std::result::Result<(), String> {
    if let Some(names) = &args.select {
        let names: Vec<&str> = names.iter().map(String::as_str).collect();
        editor.select_names(&names)?;
    }
    if let Some(mode) = args.gizmo {
        editor.gizmo.mode = mode;
    }
    if args.local {
        editor.gizmo.space = Space::Local;
    }
    if !args.edits.is_empty() {
        if editor.gizmo_frame(1.0).is_none() {
            return Err("--translate, --rotate and --scale need --select with entities that have a transform".to_owned());
        }
        let original = editor.scene_text()?;
        for edit in &args.edits {
            let delta = match *edit {
                Edit::Translate(offset) => {
                    Delta::Translate(editor.handle_orientation(Mode::Translate) * offset)
                }
                Edit::Rotate(axis, degrees) => {
                    let mut direction = Vec3::ZERO;
                    direction[axis] = 1.0;
                    let axis = editor.handle_orientation(Mode::Rotate) * direction;
                    Delta::Rotate(Quat::from_axis_angle(axis, degrees.to_radians()))
                }
                Edit::Scale(factors) => Delta::Scale {
                    factors,
                    orientation: editor.handle_orientation(Mode::Scale),
                },
            };
            editor.transform_selection(&delta);
        }
        let edited = editor.scene_text()?;
        if edited == original {
            return Err("the edits changed nothing".to_owned());
        }
        for _ in &args.edits {
            editor.undo();
        }
        if editor.scene_text()? != original {
            return Err("undoing the edits did not restore the scene".to_owned());
        }
        for _ in &args.edits {
            editor.redo();
        }
        if editor.scene_text()? != edited {
            return Err("redoing the edits did not repeat them".to_owned());
        }
        log::info!(
            "applied {} edit(s) to {} selected entities; undo and redo work",
            args.edits.len(),
            editor.selection.len()
        );
    }
    if let Some(path) = &args.save {
        let text = editor.scene_text()?;
        if let Some(dir) = path.parent().filter(|dir| !dir.as_os_str().is_empty()) {
            std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        }
        std::fs::write(path, text).map_err(|e| format!("{}: {e}", path.display()))?;
        log::info!("saved {}", path.display());
    }
    Ok(())
}

fn log_device(device: &AnyDevice) {
    let info = device.info();
    log::info!("rendering on {} with {}", info.name, info.backend);
}

fn parse_args() -> std::result::Result<Args, String> {
    let mut args = std::env::args().skip(1);
    let mut project = None;
    let mut open = None;
    let mut frames = None;
    let mut screenshot = None;
    let mut backend = None;
    let mut select = None;
    let mut gizmo = None;
    let mut local = false;
    let mut edits = Vec::new();
    let mut save = None;
    while let Some(arg) = args.next() {
        let mut value = |what: &str| args.next().ok_or_else(|| format!("{arg} needs {what}"));
        match arg.as_str() {
            "--select" => {
                select = Some(
                    value("entity names")?
                        .split(',')
                        .map(|name| name.trim().to_owned())
                        .collect(),
                );
            }
            "--gizmo" => {
                gizmo = Some(match value("a mode")?.as_str() {
                    "move" => Mode::Translate,
                    "rotate" => Mode::Rotate,
                    "scale" => Mode::Scale,
                    other => return Err(format!("unknown handle mode: {other}")),
                });
            }
            "--local" => local = true,
            "--translate" => edits.push(Edit::Translate(parse_vec3(&value("x,y,z")?)?)),
            "--rotate" => edits.push(parse_rotation(&value("an axis and degrees")?)?),
            "--scale" => edits.push(Edit::Scale(parse_vec3(&value("x,y,z")?)?)),
            "--save" => save = Some(PathBuf::from(value("a file path")?)),
            "--open" => open = Some(args.next().ok_or("--open needs a scene path")?),
            "--frames" => {
                let value = args.next().ok_or("--frames needs a number")?;
                frames = Some(
                    value
                        .parse()
                        .map_err(|_| format!("not a number: {value}"))?,
                );
            }
            "--screenshot" => {
                screenshot = Some(PathBuf::from(
                    args.next().ok_or("--screenshot needs a file path")?,
                ));
            }
            "--backend" => {
                let name = args.next().ok_or("--backend needs a name")?;
                backend =
                    Some(Backend::parse(&name).ok_or_else(|| format!("unknown backend: {name}"))?);
            }
            "--help" | "-h" => {
                return Err(
                    "usage: tessaly_editor [project] [--open scene] [--frames N] [--screenshot out.png] [--backend name]\n                      [--select names] [--gizmo move|rotate|scale] [--local]\n                      [--translate x,y,z] [--rotate axis,degrees] [--scale x,y,z] [--save out.scene.ron]"
                        .to_owned(),
                );
            }
            _ if project.is_none() && !arg.starts_with("--") => project = Some(PathBuf::from(arg)),
            _ => return Err(format!("unknown argument: {arg}")),
        }
    }
    let project = project.unwrap_or_else(|| PathBuf::from("."));
    let project =
        std::path::absolute(&project).map_err(|e| format!("{}: {e}", project.display()))?;
    if !project.is_dir() {
        return Err(format!("{} is not a directory", project.display()));
    }
    Ok(Args {
        project,
        open,
        frames,
        screenshot,
        backend: backend.unwrap_or_else(Backend::from_env),
        select,
        gizmo,
        local,
        edits,
        save,
    })
}

fn main() -> ExitCode {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();
    let args = match parse_args() {
        Ok(args) => args,
        Err(err) => {
            eprintln!("{err}");
            return ExitCode::FAILURE;
        }
    };
    let mut editor = Editor::new(args.project.clone());
    if let Some(path) = &args.open {
        editor.open(path);
    }
    if let Err(err) = edit_scene(&mut editor, &args) {
        log::error!("{err}");
        return ExitCode::FAILURE;
    }
    let scripted = !args.edits.is_empty() || args.save.is_some();
    if scripted && args.screenshot.is_none() && args.frames.is_none() {
        return ExitCode::SUCCESS;
    }
    if let Some(path) = &args.screenshot {
        let result = screenshot(&mut editor, path, args.backend);
        let errors = validation_error_count();
        return match result {
            Ok(()) if errors == 0 => {
                log::info!("saved {}", path.display());
                ExitCode::SUCCESS
            }
            Ok(()) => {
                log::error!("validation errors: {errors}");
                ExitCode::FAILURE
            }
            Err(err) => {
                log::error!("screenshot failed: {err}");
                ExitCode::FAILURE
            }
        };
    }
    let watcher = FileWatcher::new()
        .and_then(|mut watcher| watcher.watch(&args.project).map(|()| watcher))
        .inspect_err(|err| log::warn!("model files are not reloaded on change: {err}"))
        .ok();
    let event_loop = match EventLoop::new() {
        Ok(event_loop) => event_loop,
        Err(err) => {
            log::error!("failed to create the event loop: {err}");
            return ExitCode::FAILURE;
        }
    };
    let mut app = App {
        window: None,
        egui_state: None,
        ctx: egui::Context::default(),
        gpu: None,
        editor,
        watcher,
        last_frame: Instant::now(),
        stats: String::new(),
        frames: 0,
        frame_limit: args.frames,
        backend: args.backend,
        failed: false,
    };
    if let Err(err) = event_loop.run_app(&mut app) {
        log::error!("event loop error: {err}");
        return ExitCode::FAILURE;
    }
    if let Some(gpu) = app.gpu.take() {
        gpu.shut_down();
    }
    let errors = validation_error_count();
    log::info!("frames drawn: {}, validation errors: {errors}", app.frames);
    if app.failed || errors > 0 {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}
