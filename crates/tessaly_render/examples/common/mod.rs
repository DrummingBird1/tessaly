//! A small windowed runner shared by the examples.

pub mod atrium;
#[cfg(any(target_os = "android", target_os = "ios"))]
#[allow(dead_code)] // Only the `android_app` and `ios_app` examples use it.
pub mod mobile;
pub mod scenes;

use std::collections::{HashMap, HashSet};
use std::process::ExitCode;
use std::sync::Arc;
use std::time::Instant;

use tessaly::gpu::{AnyDevice, Backend, DeviceOptions, validation_error_count};
use tessaly_math::{Vec2, Vec3};
use tessaly_render::{CameraInput, RenderGraph, TextureId, TransientTextures};
use tessaly_rhi::{Access, Device, Format, GpuTiming, Result};
use winit::application::ApplicationHandler;
use winit::event::{ElementState, MouseButton, TouchPhase, WindowEvent};
use winit::event_loop::{ActiveEventLoop, EventLoop};
use winit::keyboard::{KeyCode, PhysicalKey};
use winit::window::{Window, WindowId};

/// An example program.
pub trait Example: Sized {
    /// Window title.
    const TITLE: &'static str;

    /// Whether the example takes arguments besides `--frames`; it reads
    /// them with [`extra_args`]. Others reject them.
    const ARGUMENTS: bool = false;

    /// Creates the example's resources for a backbuffer of `format`.
    fn new(device: &mut AnyDevice, format: Format) -> Result<Self>;

    /// Advances the simulation to `time` seconds, `dt` seconds after the
    /// previous frame, with the input gathered since then. Called before
    /// `render`.
    fn update(&mut self, _time: f32, _dt: f32, _input: &CameraInput) {}

    /// Adds the frame's passes, which render into `target`.
    fn render(
        &mut self,
        device: &mut AnyDevice,
        graph: &mut RenderGraph<'_>,
        target: TextureId,
        width: u32,
        height: u32,
        time: f32,
    );

    /// Destroys the example's resources.
    fn destroy(self, device: &mut AnyDevice);

    /// Called when the window is clicked or tapped (pressed and released
    /// without dragging).
    fn tapped(&mut self) {}
}

struct Running<E> {
    example: Option<E>,
    format: Option<Format>,
    transients: TransientTextures,
    // Declared last: the device must outlive the resources above.
    device: AnyDevice,
}

impl<E: Example> Running<E> {
    fn frame(&mut self, time: f32, dt: f32, input: &CameraInput) -> Result<()> {
        let Some(frame) = self.device.begin_frame()? else {
            return Ok(()); // Minimized.
        };
        let backbuffer = frame.backbuffer.expect("the device has a window");
        let desc = self
            .device
            .texture_desc(backbuffer)
            .expect("the backbuffer is a live texture");
        if self.format != Some(desc.format) {
            if let Some(example) = self.example.take() {
                example.destroy(&mut self.device);
            }
            self.example = Some(E::new(&mut self.device, desc.format)?);
            self.format = Some(desc.format);
        }
        let example = self.example.as_mut().expect("created above");
        example.update(time, dt, input);

        let mut graph = RenderGraph::new();
        let target = graph.import_texture(
            "backbuffer",
            backbuffer,
            Access::Undefined,
            Some(Access::Present),
        );
        example.render(
            &mut self.device,
            &mut graph,
            target,
            desc.width,
            desc.height,
            time,
        );
        graph.execute(&mut self.device, &mut self.transients)?;
        self.device.end_frame()
    }

    fn shut_down(mut self) {
        if let Err(err) = self.device.wait_idle() {
            log::error!("wait_idle failed: {err}");
        }
        if let Some(example) = self.example.take() {
            example.destroy(&mut self.device);
        }
        self.transients.clear(&mut self.device);
    }
}

/// Movement of a touch, in pixels, below which lifting it is a tap.
const TAP_DISTANCE: f32 = 24.0;
/// Distance of a movement-stick touch from where it started, as a fraction of
/// the window's shorter side, that counts as full speed.
const STICK_RANGE: f32 = 0.15;

/// What a touch controls: touches that start on the left half of the window
/// move, those on the right half look around.
#[derive(Clone, Copy, PartialEq)]
enum TouchRole {
    Move,
    Look,
}

struct TouchState {
    role: TouchRole,
    start: Vec2,
    last: Vec2,
    travel: f32,
}

/// Keyboard, mouse and touch input, turned into a [`CameraInput`] each frame:
/// WASD (or the arrow keys) to move, Q and E for down and up, Shift to
/// sprint, and dragging with the mouse to look around. On touch screens the
/// left half of the window is a movement stick and the right half looks.
#[derive(Default)]
struct Input {
    keys: HashSet<KeyCode>,
    mouse_down: bool,
    mouse_travel: f32,
    cursor: Option<Vec2>,
    look: Vec2,
    touches: HashMap<u64, TouchState>,
}

impl Input {
    fn key(&self, code: KeyCode) -> f32 {
        if self.keys.contains(&code) { 1.0 } else { 0.0 }
    }

    /// The input since the last call.
    fn take(&mut self, window_size: Vec2) -> CameraInput {
        let axis = |positive: [KeyCode; 2], negative: [KeyCode; 2]| {
            let held = |codes: [KeyCode; 2]| codes.iter().map(|&c| self.key(c)).fold(0.0, f32::max);
            held(positive) - held(negative)
        };
        let mut movement = Vec3::new(
            axis(
                [KeyCode::KeyD, KeyCode::ArrowRight],
                [KeyCode::KeyA, KeyCode::ArrowLeft],
            ),
            axis(
                [KeyCode::KeyE, KeyCode::Space],
                [KeyCode::KeyQ, KeyCode::ControlLeft],
            ),
            axis(
                [KeyCode::KeyW, KeyCode::ArrowUp],
                [KeyCode::KeyS, KeyCode::ArrowDown],
            ),
        );
        let range = window_size.min_element().max(1.0) * STICK_RANGE;
        for touch in self.touches.values() {
            if touch.role == TouchRole::Move {
                let stick = ((touch.last - touch.start) / range).clamp_length_max(1.0);
                // Up the screen is forward.
                movement += Vec3::new(stick.x, 0.0, -stick.y);
            }
        }
        CameraInput {
            movement,
            look: std::mem::take(&mut self.look),
            sprint: self.keys.contains(&KeyCode::ShiftLeft)
                || self.keys.contains(&KeyCode::ShiftRight),
        }
    }

    /// Handles a window event. Returns `true` for a tap or click.
    fn event(&mut self, event: &WindowEvent, window_size: Vec2) -> bool {
        match event {
            WindowEvent::KeyboardInput { event, .. } => {
                if let PhysicalKey::Code(code) = event.physical_key {
                    if event.state == ElementState::Pressed {
                        self.keys.insert(code);
                    } else {
                        self.keys.remove(&code);
                    }
                }
            }
            WindowEvent::Focused(false) => {
                self.keys.clear();
                self.mouse_down = false;
            }
            WindowEvent::MouseInput {
                state,
                button: MouseButton::Left | MouseButton::Right,
                ..
            } => {
                if *state == ElementState::Pressed {
                    self.mouse_down = true;
                    self.mouse_travel = 0.0;
                } else if self.mouse_down {
                    self.mouse_down = false;
                    return self.mouse_travel < TAP_DISTANCE;
                }
            }
            WindowEvent::CursorMoved { position, .. } => {
                let position = Vec2::new(position.x as f32, position.y as f32);
                if let Some(last) = self.cursor
                    && self.mouse_down
                {
                    self.look += position - last;
                    self.mouse_travel += (position - last).length();
                }
                self.cursor = Some(position);
            }
            WindowEvent::Touch(touch) => {
                let position = Vec2::new(touch.location.x as f32, touch.location.y as f32);
                match touch.phase {
                    TouchPhase::Started => {
                        let role = if position.x < window_size.x * 0.5 {
                            TouchRole::Move
                        } else {
                            TouchRole::Look
                        };
                        self.touches.insert(
                            touch.id,
                            TouchState {
                                role,
                                start: position,
                                last: position,
                                travel: 0.0,
                            },
                        );
                    }
                    TouchPhase::Moved => {
                        if let Some(state) = self.touches.get_mut(&touch.id) {
                            let delta = position - state.last;
                            if state.role == TouchRole::Look {
                                self.look += delta;
                            }
                            state.travel += delta.length();
                            state.last = position;
                        }
                    }
                    TouchPhase::Ended | TouchPhase::Cancelled => {
                        if let Some(state) = self.touches.remove(&touch.id) {
                            return touch.phase == TouchPhase::Ended && state.travel < TAP_DISTANCE;
                        }
                    }
                }
            }
            _ => {}
        }
        false
    }
}

struct App<E> {
    window: Option<Arc<Window>>,
    running: Option<Running<E>>,
    start: Instant,
    last_frame: f32,
    /// When the frames of the next progress report began.
    report_start: f32,
    input: Input,
    frames_drawn: u64,
    frame_limit: Option<u64>,
    failed: bool,
}

impl<E: Example> ApplicationHandler for App<E> {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.running.is_some() {
            return;
        }
        let window = match &self.window {
            Some(window) => window.clone(),
            None => {
                let attributes = Window::default_attributes()
                    .with_title(format!("Tessaly: {}", E::TITLE))
                    .with_inner_size(winit::dpi::LogicalSize::new(1280.0, 720.0));
                match event_loop.create_window(attributes) {
                    Ok(window) => Arc::new(window),
                    Err(err) => {
                        log::error!("failed to create window: {err}");
                        self.failed = true;
                        event_loop.exit();
                        return;
                    }
                }
            }
        };
        let size = window.inner_size();
        let options = DeviceOptions::new(E::TITLE);
        match AnyDevice::new(window.clone(), size.width, size.height, backend(), &options) {
            Ok(device) => {
                log::info!(
                    "rendering on {} with {}",
                    device.info().name,
                    device.info().backend
                );
                self.running = Some(Running {
                    example: None,
                    format: None,
                    transients: TransientTextures::new(),
                    device,
                });
            }
            Err(err) => {
                log::error!("failed to create the GPU device: {err}");
                self.failed = true;
                event_loop.exit();
                return;
            }
        }
        window.request_redraw();
        self.window = Some(window);
    }

    fn suspended(&mut self, _event_loop: &ActiveEventLoop) {
        // On Android the native window, and with it the Vulkan surface, goes
        // away while the app is in the background. Rebuild everything on
        // `resumed`.
        if let Some(running) = self.running.take() {
            running.shut_down();
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        let window_size = self.window.as_ref().map_or(Vec2::ONE, |window| {
            let size = window.inner_size();
            Vec2::new(size.width as f32, size.height as f32)
        });
        if self.input.event(&event, window_size)
            && let Some(example) = self
                .running
                .as_mut()
                .and_then(|running| running.example.as_mut())
        {
            example.tapped();
        }
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::Resized(size) => {
                if let Some(running) = &mut self.running {
                    running.device.resize(size.width, size.height);
                }
            }
            WindowEvent::RedrawRequested => {
                let (Some(window), Some(running)) = (&self.window, &mut self.running) else {
                    return;
                };
                let time = self.start.elapsed().as_secs_f32();
                // Long pauses (such as a debugger break) do not jump ahead.
                let dt = (time - self.last_frame).clamp(0.0, 0.1);
                self.last_frame = time;
                let input = self.input.take(window_size);
                if let Err(err) = running.frame(time, dt, &input) {
                    log::error!("frame failed: {err}");
                    self.failed = true;
                    event_loop.exit();
                    return;
                }
                self.frames_drawn += 1;
                if tessaly_core::profiling::ENABLED {
                    for timing in running.device.gpu_timings() {
                        if timing.depth <= 1 {
                            let name = format!("GPU {} (ms)", timing.name);
                            tessaly_core::profiling::plot(&name, timing.milliseconds);
                        }
                    }
                }
                tessaly_core::profiling::frame_mark();
                if self.frames_drawn.is_multiple_of(600) {
                    let average = (time - self.report_start) / 600.0 * 1000.0;
                    self.report_start = time;
                    log::info!(
                        "frames drawn: {}, validation errors: {}, {average:.2} ms per frame, GPU: {}",
                        self.frames_drawn,
                        validation_error_count(),
                        describe_timings(running.device.gpu_timings())
                    );
                }
                if self
                    .frame_limit
                    .is_some_and(|limit| self.frames_drawn >= limit)
                {
                    event_loop.exit();
                    return;
                }
                window.request_redraw();
            }
            _ => {}
        }
    }

    fn exiting(&mut self, _event_loop: &ActiveEventLoop) {
        // GPU objects must be destroyed before the window.
        if let Some(running) = self.running.take() {
            running.shut_down();
        }
    }
}

/// A one-line summary of GPU timings: the frame, then its passes.
fn describe_timings(timings: &[GpuTiming]) -> String {
    let Some(frame) = timings.first() else {
        return "no timings".to_owned();
    };
    let passes: Vec<String> = timings
        .iter()
        .filter(|t| t.depth == 1)
        .map(|t| format!("{} {:.2}", t.name, t.milliseconds))
        .collect();
    format!("{:.2} ms ({})", frame.milliseconds, passes.join(", "))
}

/// The parsed command line.
struct Args {
    /// `--frames N`: stop after N frames.
    frames: Option<u64>,
    /// `--screenshot out.png`: draw offscreen and save the last frame.
    screenshot: Option<std::path::PathBuf>,
    /// `--backend vulkan|d3d12|metal`: the graphics API.
    backend: Option<Backend>,
    /// Everything else, for examples with [`Example::ARGUMENTS`].
    extra: Vec<String>,
}

/// The backend `--backend` names, or else `TESSALY_BACKEND`.
fn backend() -> Backend {
    parse_args()
        .ok()
        .and_then(|args| args.backend)
        .unwrap_or_else(Backend::from_env)
}

/// The command line split into `--frames N`, `--screenshot out.png`,
/// `--backend NAME` and everything else.
fn parse_args() -> std::result::Result<Args, String> {
    let mut args = std::env::args().skip(1);
    let mut parsed = Args {
        frames: None,
        screenshot: None,
        backend: None,
        extra: Vec::new(),
    };
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--frames" => {
                let value = args.next().ok_or("--frames needs a number")?;
                parsed.frames = Some(
                    value
                        .parse()
                        .map_err(|_| format!("invalid frame count: {value}"))?,
                );
            }
            "--screenshot" => {
                let value = args.next().ok_or("--screenshot needs a file path")?;
                parsed.screenshot = Some(value.into());
            }
            "--backend" => {
                let value = args.next().ok_or("--backend needs a name")?;
                parsed.backend =
                    Some(Backend::parse(&value).ok_or(format!("unknown backend: {value}"))?);
            }
            _ => parsed.extra.push(arg),
        }
    }
    Ok(parsed)
}

/// The command-line arguments other than `--frames N`, for examples with
/// [`Example::ARGUMENTS`].
#[allow(dead_code)] // Only some examples take arguments.
pub fn extra_args() -> Vec<String> {
    parse_args().map(|args| args.extra).unwrap_or_default()
}

/// Runs an example until its window is closed, or for `--frames N` frames.
///
/// Exits with code 1 if anything failed or the validation layers reported an
/// error, so the examples double as smoke tests.
#[cfg_attr(target_os = "android", allow(dead_code))] // The Android app uses `run_android`.
pub fn run<E: Example>() -> ExitCode {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();
    tessaly_core::profiling::start();
    let args = match parse_args() {
        Ok(args) if !E::ARGUMENTS && !args.extra.is_empty() => {
            eprintln!("unknown argument: {}", args.extra[0]);
            return ExitCode::FAILURE;
        }
        Ok(args) => args,
        Err(err) => {
            eprintln!("{err}");
            return ExitCode::FAILURE;
        }
    };
    if let Some(path) = &args.screenshot {
        let frames = args.frames.unwrap_or(SCREENSHOT_FRAMES).max(1);
        let result = screenshot::<E>(path, frames);
        let errors = validation_error_count();
        log::info!("screenshot frames: {frames}, validation errors: {errors}");
        return match result {
            Ok(()) if errors == 0 => {
                log::info!("saved {}", path.display());
                ExitCode::SUCCESS
            }
            Ok(()) => ExitCode::FAILURE,
            Err(err) => {
                log::error!("screenshot failed: {err}");
                ExitCode::FAILURE
            }
        };
    }
    let frame_limit = args.frames;
    let event_loop = match EventLoop::new() {
        Ok(event_loop) => event_loop,
        Err(err) => {
            log::error!("failed to create the event loop: {err}");
            return ExitCode::FAILURE;
        }
    };
    let mut app = App::<E> {
        window: None,
        running: None,
        start: Instant::now(),
        last_frame: 0.0,
        report_start: 0.0,
        input: Input::default(),
        frames_drawn: 0,
        frame_limit,
        failed: false,
    };
    if let Err(err) = event_loop.run_app(&mut app) {
        log::error!("event loop error: {err}");
        return ExitCode::FAILURE;
    }
    if let Some(running) = app.running.take() {
        running.shut_down();
    }

    let errors = validation_error_count();
    log::info!(
        "frames drawn: {}, validation errors: {errors}",
        app.frames_drawn
    );
    if app.failed || errors > 0 {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}

/// Frames drawn before a screenshot when `--frames` is not given: enough for
/// temporal effects and exposure to settle.
#[cfg_attr(target_os = "android", allow(dead_code))]
const SCREENSHOT_FRAMES: u64 = 60;
/// Size of `--screenshot` images.
#[cfg_attr(target_os = "android", allow(dead_code))]
const SCREENSHOT_SIZE: (u32, u32) = (1600, 900);

/// Draws `frames` frames of an example offscreen, with no window and no
/// input, and saves the last one as a PNG at `path`.
#[cfg_attr(target_os = "android", allow(dead_code))]
fn screenshot<E: Example>(path: &std::path::Path, frames: u64) -> std::result::Result<(), String> {
    use tessaly_rhi::{TextureDesc, TextureUsage};

    let (width, height) = SCREENSHOT_SIZE;
    // Rgba, not a swapchain's Bgra: the bytes go straight into the PNG.
    let format = Format::Rgba8Srgb;
    let device = AnyDevice::new_headless(backend(), &DeviceOptions::new(E::TITLE))
        .map_err(|e| e.to_string())?;
    log::info!(
        "rendering on {} with {}",
        device.info().name,
        device.info().backend
    );
    let mut running = Running::<E> {
        example: None,
        format: Some(format),
        transients: TransientTextures::new(),
        device,
    };
    let target = running
        .device
        .create_texture(
            &TextureDesc::new_2d(
                width,
                height,
                format,
                TextureUsage::COLOR_ATTACHMENT | TextureUsage::TRANSFER_SRC,
            ),
            "screenshot",
        )
        .map_err(|e| e.to_string())?;
    let dt = 1.0 / 60.0;
    let draw = |running: &mut Running<E>| -> Result<()> {
        running.example = Some(E::new(&mut running.device, format)?);
        let input = CameraInput::default();
        for frame in 0..frames {
            let time = frame as f32 * dt;
            running
                .device
                .begin_frame()?
                .expect("headless frames always run");
            let example = running.example.as_mut().expect("created above");
            example.update(time, dt, &input);
            let mut graph = RenderGraph::new();
            let output = graph.import_texture(
                "screenshot",
                target,
                Access::Undefined,
                Some(Access::TransferSrc),
            );
            example.render(&mut running.device, &mut graph, output, width, height, time);
            graph.execute(&mut running.device, &mut running.transients)?;
            running.device.end_frame()?;
        }
        running.device.wait_idle()
    };
    let drawn = draw(&mut running);
    let pixels = drawn.and_then(|()| running.device.read_texture(target, Access::TransferSrc));
    running.device.destroy_texture(target);
    running.shut_down();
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

/// Runs an example as an Android app, until the activity is destroyed.
///
/// Called from `android_main`. Progress and validation errors go to logcat
/// under the `tessaly` tag.
#[cfg(target_os = "android")]
#[allow(dead_code)] // Only the `android_app` example uses it.
pub fn run_android<E: Example>(android_app: winit::platform::android::activity::AndroidApp) {
    use winit::platform::android::EventLoopBuilderExtAndroid;

    android_logger::init_once(
        android_logger::Config::default()
            .with_max_level(log::LevelFilter::Info)
            .with_tag("tessaly"),
    );
    tessaly_core::profiling::start();
    let event_loop = match EventLoop::builder().with_android_app(android_app).build() {
        Ok(event_loop) => event_loop,
        Err(err) => {
            log::error!("failed to create the event loop: {err}");
            return;
        }
    };
    let mut app = App::<E> {
        window: None,
        running: None,
        start: Instant::now(),
        last_frame: 0.0,
        report_start: 0.0,
        input: Input::default(),
        frames_drawn: 0,
        frame_limit: None,
        failed: false,
    };
    if let Err(err) = event_loop.run_app(&mut app) {
        log::error!("event loop error: {err}");
    }
    if let Some(running) = app.running.take() {
        running.shut_down();
    }
    if app.failed {
        log::error!("the example failed; see the errors above");
    }
    log::info!(
        "exiting; frames drawn: {}, validation errors: {}",
        app.frames_drawn,
        validation_error_count()
    );
}
