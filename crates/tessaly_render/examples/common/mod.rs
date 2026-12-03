//! A small windowed runner shared by the examples.

pub mod scenes;

use std::process::ExitCode;
use std::sync::Arc;
use std::time::Instant;

use tessaly_render::{RenderGraph, TextureId, TransientTextures};
use tessaly_rhi::{Access, Device, Format, Result};
use tessaly_rhi_vulkan::{ContextDesc, VulkanDevice, validation_error_count};
use winit::application::ApplicationHandler;
use winit::event::{ElementState, TouchPhase, WindowEvent};
use winit::event_loop::{ActiveEventLoop, EventLoop};
use winit::window::{Window, WindowId};

/// An example program.
pub trait Example: Sized {
    /// Window title.
    const TITLE: &'static str;

    /// Creates the example's resources for a backbuffer of `format`.
    fn new(device: &mut VulkanDevice, format: Format) -> Result<Self>;

    /// Advances the simulation to `time` seconds. Called before `render`.
    fn update(&mut self, _time: f32) {}

    /// Adds the frame's passes, which render into `target`.
    fn render(
        &mut self,
        device: &mut VulkanDevice,
        graph: &mut RenderGraph<'_>,
        target: TextureId,
        width: u32,
        height: u32,
        time: f32,
    );

    /// Destroys the example's resources.
    fn destroy(self, device: &mut VulkanDevice);

    /// Called when the window is clicked or tapped.
    fn tapped(&mut self) {}
}

struct Running<E> {
    example: Option<E>,
    format: Option<Format>,
    transients: TransientTextures,
    // Declared last: the device must outlive the resources above.
    device: VulkanDevice,
}

impl<E: Example> Running<E> {
    fn frame(&mut self, time: f32) -> Result<()> {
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
        example.update(time);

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

struct App<E> {
    window: Option<Arc<Window>>,
    running: Option<Running<E>>,
    start: Instant,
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
        let desc = ContextDesc {
            app_name: E::TITLE.to_owned(),
            ..ContextDesc::default()
        };
        match VulkanDevice::new(window.clone(), size.width, size.height, &desc) {
            Ok(device) => {
                log::info!("rendering on {}", device.context().device_name());
                self.running = Some(Running {
                    example: None,
                    format: None,
                    transients: TransientTextures::new(),
                    device,
                });
            }
            Err(err) => {
                log::error!("failed to initialize Vulkan: {err}");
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
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::Resized(size) => {
                if let Some(running) = &mut self.running {
                    running.device.resize(size.width, size.height);
                }
            }
            WindowEvent::MouseInput {
                state: ElementState::Pressed,
                ..
            }
            | WindowEvent::Touch(winit::event::Touch {
                phase: TouchPhase::Started,
                ..
            }) => {
                if let Some(example) = self
                    .running
                    .as_mut()
                    .and_then(|running| running.example.as_mut())
                {
                    example.tapped();
                }
            }
            WindowEvent::RedrawRequested => {
                let (Some(window), Some(running)) = (&self.window, &mut self.running) else {
                    return;
                };
                if let Err(err) = running.frame(self.start.elapsed().as_secs_f32()) {
                    log::error!("frame failed: {err}");
                    self.failed = true;
                    event_loop.exit();
                    return;
                }
                self.frames_drawn += 1;
                if self.frames_drawn.is_multiple_of(600) {
                    log::info!(
                        "frames drawn: {}, validation errors: {}",
                        self.frames_drawn,
                        validation_error_count()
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

fn parse_frame_limit() -> std::result::Result<Option<u64>, String> {
    let mut args = std::env::args().skip(1);
    let mut limit = None;
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--frames" => {
                let value = args.next().ok_or("--frames needs a number")?;
                limit = Some(
                    value
                        .parse()
                        .map_err(|_| format!("invalid frame count: {value}"))?,
                );
            }
            other => return Err(format!("unknown argument: {other}")),
        }
    }
    Ok(limit)
}

/// Runs an example until its window is closed, or for `--frames N` frames.
///
/// Exits with code 1 if anything failed or the validation layers reported an
/// error, so the examples double as smoke tests.
#[cfg_attr(target_os = "android", allow(dead_code))] // The Android app uses `run_android`.
pub fn run<E: Example>() -> ExitCode {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();
    let frame_limit = match parse_frame_limit() {
        Ok(limit) => limit,
        Err(err) => {
            eprintln!("{err}");
            return ExitCode::FAILURE;
        }
    };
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
