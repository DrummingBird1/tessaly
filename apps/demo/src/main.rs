//! Beacons: a small game made with Tessaly (RFC 0016).
//!
//! ```text
//! tessaly_demo [--assets dir] [--frames N] [--backend auto|vulkan|d3d12]
//!              [--language en|he|ar] [--screenshot out.png]
//!              [--screen title|paused|settings|touch] [--replay walkthrough.ron]
//!              [--record walkthrough.ron]
//! ```
//!
//! Walk with W, A, S and D or the arrow keys, turn the camera with the mouse
//! while a button is held (or with Q and R), jump with Space, light a
//! beacon with E; Escape pauses. On a touch screen, a stick on the left
//! half walks, dragging on the right half turns the camera, and buttons
//! jump, light beacons and pause (`touch.rs`).
//!
//! `--frames` closes the game after that many frames, for smoke tests, and
//! the game then exits with code 1 if the graphics API's validation
//! reported errors. `--screenshot` opens no window: it walks the robot to
//! the first beacon offscreen, lights it, waits for its bridge and saves
//! the last frame as a PNG, with the HUD or the `--screen` given
//! (`touch` shows the touch controls, with a thumb on the stick).
//! `--replay` plays a walkthrough of recorded input without a window or a
//! GPU, with a fixed time step, and exits with code 1 unless it lit the
//! beacons it expects; see `replay.rs`. `--record` writes one while you
//! play, from the start of the last game, with the game stepping 1/60 s
//! each frame, and expects the beacons you lit. The assets default to the
//! `assets` directory next to the game's `Cargo.toml`.

mod components;
mod game;
mod lang;
mod menu;
mod replay;
mod touch;

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;
use std::time::Instant;

use game::{Game, Input};
use lang::Language;
use menu::{Menu, Request, Screen};
use tessaly::gpu::{AnyDevice, Backend, DeviceOptions, validation_error_count};
use tessaly::math::Vec2;
use tessaly::render::{Models, RenderGraph, SceneRenderer, TransientTextures, UiRenderer};
use tessaly::rhi::{Access, Device, Format, Texture, TextureDesc, TextureUsage};
use tessaly::ui::{GlyphAtlas, UiInput, UiOutput};
use touch::{TouchControls, TouchInput};
use winit::application::ApplicationHandler;
use winit::event::{DeviceEvent, DeviceId, ElementState, MouseButton, TouchPhase, WindowEvent};
use winit::event_loop::{ActiveEventLoop, EventLoop};
use winit::keyboard::{KeyCode, PhysicalKey};
use winit::window::{Window, WindowId};

const TITLE: &str = "Beacons";
/// Radians the camera turns per pixel the mouse moves.
const MOUSE_SENSITIVITY: f32 = 0.005;
/// Radians per second the camera turns with Q and R.
const KEY_TURN_SPEED: f32 = 2.0;

/// What draws the game: the device and everything made with it.
struct Renderer {
    scene: Option<(SceneRenderer, UiRenderer, Format)>,
    models: Models,
    transients: TransientTextures,
    // Declared last: the device must outlive the resources above.
    device: AnyDevice,
}

impl Renderer {
    fn new(device: AnyDevice, assets: &Path) -> Self {
        let info = device.info();
        log::info!("rendering on {} with {}", info.name, info.backend);
        Self {
            scene: None,
            models: Models::new(assets),
            transients: TransientTextures::new(),
            device,
        }
    }

    /// Draws the game and the interface over it into `target`, a texture
    /// of `format` left in `final_access`.
    fn draw(
        &mut self,
        game: &Game,
        (ui, atlas): (&UiOutput, &mut GlyphAtlas),
        (texture, format, final_access, width, height): (Texture, Format, Access, u32, u32),
    ) -> tessaly::Result<()> {
        if self.scene.as_ref().is_none_or(|(_, _, f)| *f != format) {
            if let Some((scene, ui, _)) = self.scene.take() {
                scene.destroy(&mut self.device);
                ui.destroy(&mut self.device);
            }
            let scene = SceneRenderer::new(&mut self.device, format)?;
            let ui = match UiRenderer::new(&mut self.device, format) {
                Ok(ui) => ui,
                Err(err) => {
                    scene.destroy(&mut self.device);
                    return Err(err.into());
                }
            };
            self.scene = Some((scene, ui, format));
        }
        let (scene, ui_renderer, _) = self.scene.as_mut().expect("created above");
        self.models.update(&mut self.device, &game.world);
        let mut graph = RenderGraph::new();
        let target = graph.import_texture("target", texture, Access::Undefined, Some(final_access));
        scene.add_scenes_to_graph(
            &mut self.device,
            &mut graph,
            &self.models.scenes(),
            &game.camera(),
            &game.lighting(),
            target,
            width,
            height,
        )?;
        ui_renderer.add_to_graph(
            &mut self.device,
            &mut graph,
            target,
            width,
            height,
            ui,
            atlas,
        )?;
        graph.execute(&mut self.device, &mut self.transients)?;
        Ok(())
    }

    fn shut_down(mut self) {
        if let Err(err) = self.device.wait_idle() {
            log::error!("wait_idle failed: {err}");
        }
        if let Some((scene, ui, _)) = self.scene.take() {
            scene.destroy(&mut self.device);
            ui.destroy(&mut self.device);
        }
        self.models.destroy(&mut self.device);
        self.transients.clear(&mut self.device);
    }
}

/// The keys and buttons held down, turned into the game's [`Input`].
#[derive(Default)]
struct Controls {
    keys: HashSet<KeyCode>,
    mouse_held: bool,
    mouse_motion: Vec2,
}

impl Controls {
    fn axis(&self, positive: [KeyCode; 2], negative: [KeyCode; 2]) -> f32 {
        let held = |keys: [KeyCode; 2]| keys.iter().any(|key| self.keys.contains(key));
        f32::from(u8::from(held(positive))) - f32::from(u8::from(held(negative)))
    }

    /// This frame's input, with the mouse turning the camera `sensitivity`
    /// times as fast as by default.
    fn take_input(&mut self, dt: f32, sensitivity: f32) -> Input {
        let turn = self.axis(
            [KeyCode::KeyQ, KeyCode::KeyQ],
            [KeyCode::KeyR, KeyCode::KeyR],
        );
        let motion = std::mem::take(&mut self.mouse_motion);
        Input {
            movement: Vec2::new(
                self.axis(
                    [KeyCode::KeyD, KeyCode::ArrowRight],
                    [KeyCode::KeyA, KeyCode::ArrowLeft],
                ),
                self.axis(
                    [KeyCode::KeyW, KeyCode::ArrowUp],
                    [KeyCode::KeyS, KeyCode::ArrowDown],
                ),
            ),
            look: Vec2::new(
                (turn * KEY_TURN_SPEED * dt - motion.x * MOUSE_SENSITIVITY) * sensitivity,
                motion.y * MOUSE_SENSITIVITY * sensitivity,
            ),
            jump: self.keys.contains(&KeyCode::Space),
            action: self.keys.contains(&KeyCode::KeyE),
        }
    }
}

struct App {
    assets: PathBuf,
    game: Game,
    menu: Menu,
    /// The walkthrough being recorded, and where it goes.
    recording: Option<(PathBuf, replay::Walkthrough)>,
    /// Where the mouse pointer is, in pixels, for the interface.
    pointer: Option<[f32; 2]>,
    quit: bool,
    window: Option<Arc<Window>>,
    renderer: Option<Renderer>,
    controls: Controls,
    touch: TouchControls,
    last_frame: Instant,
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

    /// The size of the window in pixels and its scale factor.
    fn layout(&self) -> touch::Layout {
        self.window.as_ref().map_or(
            touch::Layout {
                size: [1.0, 1.0],
                scale: 1.0,
            },
            |window| {
                let size = window.inner_size();
                touch::Layout {
                    size: [size.width as f32, size.height as f32],
                    scale: window.scale_factor() as f32,
                }
            },
        )
    }

    /// This frame's input from the keyboard, the mouse and the touch screen.
    fn take_input(&mut self, dt: f32) -> Input {
        let sensitivity = self.menu.settings.sensitivity;
        let keys = self.controls.take_input(dt, sensitivity);
        let touch = self.touch.take_input(self.layout(), sensitivity);
        combine(keys, touch)
    }

    fn frame(&mut self) -> std::result::Result<(), String> {
        let now = Instant::now();
        let dt = (now - self.last_frame).as_secs_f32().min(0.1);
        self.last_frame = now;
        self.game.set_volume(self.menu.settings.volume);
        if self.menu.playing() {
            if self.recording.is_some() {
                // A recording replays with a fixed step.
                let input = self.take_input(replay::DT);
                if let Some((_, walkthrough)) = &mut self.recording {
                    walkthrough.push(&input);
                }
                self.game.update(&input, replay::DT);
            } else {
                let input = self.take_input(dt);
                self.game.update(&input, dt);
            }
        } else {
            self.controls.mouse_motion = Vec2::ZERO;
            self.touch.release();
            self.game.idle(dt, self.menu.screen == Screen::Title);
        }
        self.draw().map_err(|e| e.to_string())
    }

    fn draw(&mut self) -> tessaly::Result<()> {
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
        let input = UiInput {
            pointer: self.pointer,
            down: self.controls.mouse_held,
        };
        let scale = self
            .window
            .as_ref()
            .map_or(1.0, |w| w.scale_factor() as f32);
        let size = [desc.width as f32, desc.height as f32];
        let (mut output, request) = self.menu.build(size, scale, input, &self.game);
        if self.menu.playing() {
            self.touch.draw(touch::Layout { size, scale }, &mut output);
        }
        renderer.draw(
            &self.game,
            (&output, self.menu.ui.atlas_mut()),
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
        match request {
            Some(Request::NewGame) => self.new_game(),
            Some(Request::Quit) => self.quit = true,
            None => {}
        }
        Ok(())
    }

    /// Starts over: the island as it was saved.
    fn new_game(&mut self) {
        match Game::new(&self.assets, true) {
            Ok(game) => {
                self.game = game;
                // A recording covers one game from its start.
                if let Some((_, walkthrough)) = &mut self.recording {
                    walkthrough.steps.clear();
                }
            }
            Err(err) => log::error!("cannot start a new game: {err}"),
        }
    }
}

impl ApplicationHandler for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.renderer.is_some() {
            return;
        }
        let attributes = Window::default_attributes()
            .with_title(TITLE)
            .with_inner_size(winit::dpi::LogicalSize::new(1280.0, 720.0));
        let window = match event_loop.create_window(attributes) {
            Ok(window) => Arc::new(window),
            Err(err) => {
                return self.fail(event_loop, format!("failed to create the window: {err}"));
            }
        };
        let size = window.inner_size();
        let device = match AnyDevice::new(
            window.clone(),
            size.width,
            size.height,
            self.backend,
            &DeviceOptions::new(TITLE),
        ) {
            Ok(device) => device,
            Err(err) => {
                return self.fail(
                    event_loop,
                    format!("failed to create the GPU device: {err}"),
                );
            }
        };
        self.renderer = Some(Renderer::new(device, &self.assets));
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
                if let PhysicalKey::Code(code) = event.physical_key {
                    match event.state {
                        ElementState::Pressed if code == KeyCode::Escape => self.menu.back(),
                        ElementState::Pressed => {
                            self.controls.keys.insert(code);
                        }
                        ElementState::Released => {
                            self.controls.keys.remove(&code);
                        }
                    }
                }
            }
            WindowEvent::MouseInput {
                state,
                button: MouseButton::Left | MouseButton::Right,
                ..
            } => {
                self.controls.mouse_held = state == ElementState::Pressed;
            }
            WindowEvent::CursorMoved { position, .. } => {
                self.pointer = Some([position.x as f32, position.y as f32]);
            }
            WindowEvent::CursorLeft { .. } => self.pointer = None,
            WindowEvent::Touch(touch) => {
                let point = Vec2::new(touch.location.x as f32, touch.location.y as f32);
                let phase = match touch.phase {
                    TouchPhase::Started => touch::Phase::Started,
                    TouchPhase::Moved => touch::Phase::Moved,
                    TouchPhase::Ended | TouchPhase::Cancelled => touch::Phase::Ended,
                };
                if self.menu.playing() {
                    let layout = self.layout();
                    if self.touch.touch(touch.id, phase, point, layout)
                        == Some(touch::Button::Pause)
                    {
                        self.menu.back();
                    }
                } else {
                    // Menus take a finger like the mouse.
                    self.pointer = Some(point.to_array());
                    self.controls.mouse_held = phase != touch::Phase::Ended;
                }
            }
            WindowEvent::Focused(false) => {
                self.controls = Controls::default();
                self.touch.release();
            }
            WindowEvent::RedrawRequested => {
                if let Err(err) = self.frame() {
                    return self.fail(event_loop, format!("frame failed: {err}"));
                }
                if self.quit || self.frame_limit.is_some_and(|limit| self.frames >= limit) {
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

    fn device_event(&mut self, _: &ActiveEventLoop, _: DeviceId, event: DeviceEvent) {
        if let DeviceEvent::MouseMotion { delta } = event
            && self.controls.mouse_held
        {
            self.controls.mouse_motion += Vec2::new(delta.0 as f32, delta.1 as f32);
        }
    }

    fn exiting(&mut self, _event_loop: &ActiveEventLoop) {
        if let Some((path, mut walkthrough)) = self.recording.take() {
            walkthrough.expect_lit = self.game.lit_count();
            match std::fs::write(&path, walkthrough.to_ron()) {
                Ok(()) => log::info!(
                    "recorded {} frames lighting {} beacons in {}",
                    walkthrough.frames(),
                    walkthrough.expect_lit,
                    path.display()
                ),
                Err(err) => log::error!("{}: {err}", path.display()),
            }
        }
        // GPU objects must be destroyed before the window.
        if let Some(renderer) = self.renderer.take() {
            renderer.shut_down();
        }
    }
}

/// The keyboard's and mouse's input together with the touch screen's.
fn combine(keys: Input, touch: TouchInput) -> Input {
    Input {
        movement: (keys.movement + touch.movement).clamp_length_max(1.0),
        look: keys.look + touch.look,
        jump: keys.jump || touch.jump,
        action: keys.action || touch.action,
    }
}

/// The input of the screenshot's walk, by frame at 60 frames per second:
/// forward to the first beacon's row, right to the beacon, light it, then
/// wait for the bridge to rise.
fn screenshot_input(frame: u32) -> Input {
    match frame {
        0..80 => Input {
            movement: Vec2::new(0.0, 1.0),
            ..Input::default()
        },
        80..128 => Input {
            movement: Vec2::new(1.0, 0.0),
            ..Input::default()
        },
        128 => Input {
            action: true,
            ..Input::default()
        },
        _ => Input::default(),
    }
}

/// Plays the screenshot's walk offscreen and saves the last frame as a PNG.
/// The interface shows `screen` in `language`.
fn screenshot(
    game: &mut Game,
    assets: &Path,
    path: &Path,
    backend: Backend,
    (screen, touch, language): (Screen, bool, Language),
) -> Result<(), String> {
    const WIDTH: u32 = 1280;
    const HEIGHT: u32 = 720;
    const FRAMES: u32 = 300;
    // Rgba, not the swapchain's Bgra: the bytes go straight into the PNG.
    const FORMAT: Format = Format::Rgba8Srgb;

    let mut device =
        AnyDevice::new_headless(backend, &DeviceOptions::new(TITLE)).map_err(|e| e.to_string())?;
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
    let mut renderer = Renderer::new(device, assets);
    let mut menu = Menu::new();
    menu.screen = screen;
    menu.settings.language = language;
    let layout = touch::Layout {
        size: [WIDTH as f32, HEIGHT as f32],
        scale: 1.0,
    };
    let mut controls = TouchControls::default();
    if touch {
        // A thumb pushing the stick forward and to the right.
        controls.touch(0, touch::Phase::Started, Vec2::new(150.0, 560.0), layout);
        controls.touch(0, touch::Phase::Moved, Vec2::new(180.0, 515.0), layout);
    }
    let mut draw = || -> tessaly::Result<Vec<u8>> {
        for frame in 0..FRAMES {
            game.update(&screenshot_input(frame), 1.0 / 60.0);
            renderer
                .device
                .begin_frame()?
                .expect("headless frames always run");
            let size = [WIDTH as f32, HEIGHT as f32];
            let (mut output, _) = menu.build(size, 1.0, UiInput::default(), game);
            controls.draw(layout, &mut output);
            renderer.draw(
                game,
                (&output, menu.ui.atlas_mut()),
                (target, FORMAT, Access::TransferSrc, WIDTH, HEIGHT),
            )?;
            renderer.device.end_frame()?;
        }
        renderer.device.wait_idle()?;
        Ok(renderer.device.read_texture(target, Access::TransferSrc)?)
    };
    let pixels = draw();
    log::info!("beacons lit: {}", game.lit_count());
    renderer.device.destroy_texture(target);
    renderer.shut_down();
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

/// Plays the walkthrough at `path` and checks that it lit its beacons.
fn replay(game: &mut Game, path: &Path) -> ExitCode {
    let walkthrough = match std::fs::read_to_string(path)
        .map_err(|e| e.to_string())
        .and_then(|text| replay::Walkthrough::parse(&text))
    {
        Ok(walkthrough) => walkthrough,
        Err(err) => {
            log::error!("{}: {err}", path.display());
            return ExitCode::FAILURE;
        }
    };
    let started = Instant::now();
    let lit = walkthrough.play(game, |_| {});
    log::info!(
        "replayed {} frames ({:.0} s of play) in {:.2} s: {lit} of {} expected beacons lit",
        walkthrough.frames(),
        walkthrough.frames() as f32 * replay::DT,
        started.elapsed().as_secs_f32(),
        walkthrough.expect_lit,
    );
    if lit >= walkthrough.expect_lit {
        ExitCode::SUCCESS
    } else {
        log::error!("the robot ended at {}", game.robot_position());
        ExitCode::FAILURE
    }
}

struct Args {
    assets: PathBuf,
    replay: Option<PathBuf>,
    record: Option<PathBuf>,
    language: Language,
    screen: Screen,
    /// Whether the screenshot shows the touch controls.
    touch: bool,
    frames: Option<u64>,
    screenshot: Option<PathBuf>,
    backend: Backend,
}

fn parse_args() -> Result<Args, String> {
    let mut args = std::env::args().skip(1);
    let mut assets = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("assets");
    let mut frames = None;
    let mut screenshot = None;
    let mut backend = None;
    let mut language = Language::default();
    let mut screen = Screen::Playing;
    let mut touch = false;
    let mut replay = None;
    let mut record = None;
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--record" => {
                record = Some(PathBuf::from(
                    args.next().ok_or("--record needs a file path")?,
                ));
            }
            "--replay" => {
                replay = Some(PathBuf::from(
                    args.next().ok_or("--replay needs a walkthrough file")?,
                ));
            }
            "--screen" => {
                let name = args.next().ok_or("--screen needs a name")?;
                screen = match name.as_str() {
                    "title" => Screen::Title,
                    "paused" => Screen::Paused,
                    "settings" => Screen::Settings {
                        from: menu::Back::Paused,
                    },
                    "touch" => {
                        touch = true;
                        Screen::Playing
                    }
                    _ => return Err(format!("unknown screen: {name}")),
                };
            }
            "--language" => {
                let code = args.next().ok_or("--language needs en, he or ar")?;
                language = match code.as_str() {
                    "en" => Language::English,
                    "he" => Language::Hebrew,
                    "ar" => Language::Arabic,
                    _ => return Err(format!("unknown language: {code}")),
                };
            }
            "--assets" => assets = PathBuf::from(args.next().ok_or("--assets needs a directory")?),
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
                    "usage: tessaly_demo [--assets dir] [--frames N] [--backend name] [--language en|he|ar] [--screenshot out.png] [--screen title|paused|settings|touch] [--replay walkthrough.ron] [--record walkthrough.ron]"
                        .to_owned(),
                );
            }
            _ => return Err(format!("unknown argument: {arg}")),
        }
    }
    Ok(Args {
        assets,
        replay,
        record,
        language,
        screen,
        touch,
        frames,
        screenshot,
        backend: backend.unwrap_or_else(Backend::from_env),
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
    let mut game = match Game::new(&args.assets, args.screenshot.is_none()) {
        Ok(game) => game,
        Err(err) => {
            log::error!("{err}");
            return ExitCode::FAILURE;
        }
    };
    if let Some(path) = &args.replay {
        return replay(&mut game, path);
    }
    if let Some(path) = &args.screenshot {
        let result = screenshot(
            &mut game,
            &args.assets,
            path,
            args.backend,
            (args.screen, args.touch, args.language),
        );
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
    let event_loop = match EventLoop::new() {
        Ok(event_loop) => event_loop,
        Err(err) => {
            log::error!("failed to create the event loop: {err}");
            return ExitCode::FAILURE;
        }
    };
    let mut menu = Menu::new();
    menu.settings.language = args.language;
    if args.record.is_some() {
        // The title screen turns the camera, which the replay would not.
        menu.screen = Screen::Playing;
    }
    let mut app = App {
        assets: args.assets,
        game,
        menu,
        recording: args
            .record
            .map(|path| (path, replay::Walkthrough::default())),
        pointer: None,
        quit: false,
        window: None,
        renderer: None,
        controls: Controls::default(),
        touch: TouchControls::default(),
        last_frame: Instant::now(),
        frames: 0,
        frame_limit: args.frames,
        backend: args.backend,
        failed: false,
    };
    if let Err(err) = event_loop.run_app(&mut app) {
        log::error!("event loop error: {err}");
        return ExitCode::FAILURE;
    }
    if let Some(renderer) = app.renderer.take() {
        renderer.shut_down();
    }
    let errors = validation_error_count();
    log::info!("frames drawn: {}, validation errors: {errors}", app.frames);
    if app.failed || errors > 0 {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}
