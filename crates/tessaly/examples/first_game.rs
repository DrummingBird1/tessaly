//! A first game with Tessaly: roll a ball with the arrow keys or W, A, S
//! and D, and push the crates off the floor. Chapter 2 of the guide,
//! `docs/guide/02-first-game.md`, walks through this file.
//!
//! ```text
//! cargo run -p tessaly --example first_game
//! cargo run -p tessaly --example first_game -- --frames 300
//! ```
//!
//! `--frames` closes the game after that many frames and exits with code 1
//! if the graphics API's validation reported errors, for smoke tests.

use std::collections::HashSet;
use std::process::ExitCode;
use std::sync::Arc;
use std::time::Instant;

use tessaly::ecs::propagate_transforms;
use tessaly::gpu::{AnyDevice, Backend, DeviceOptions, validation_error_count};
use tessaly::physics::{PhysicsSettings, step_physics};
use tessaly::prelude::*;
use tessaly::render::{Camera, Lighting, Models, RenderGraph, SceneRenderer, TransientTextures};
use tessaly::rhi::{Access, Device};
use winit::application::ApplicationHandler;
use winit::event::{ElementState, WindowEvent};
use winit::event_loop::{ActiveEventLoop, EventLoop};
use winit::keyboard::{KeyCode, PhysicalKey};
use winit::window::{Window, WindowId};

/// How hard the keys push the ball, in newtons.
const PUSH: f32 = 3.0;

/// The game without a window or a GPU: the world and its ball.
struct Game {
    world: World,
    ball: Entity,
}

impl Game {
    fn new() -> Result<Self> {
        let mut world = World::new();
        world.insert_resource(Physics::new(PhysicsSettings::default())?);

        // The floor: the built-in unit cube, scaled to 20 x 1 x 20 with its
        // top at y = 0. The scale applies to the collider too.
        world.spawn((
            Name::new("Floor"),
            Transform {
                scale: Vec3::new(20.0, 1.0, 20.0),
                ..Transform::from_translation(Vec3::new(0.0, -0.5, 0.0))
            },
            RigidBody::fixed(),
            Collider::cuboid(0.5, 0.5, 0.5),
            Model::new("builtin:cube"),
        ));
        // A row of light crates to push off the edge.
        for i in 0..5 {
            world.spawn((
                Transform::from_translation(Vec3::new(i as f32 * 2.0 - 4.0, 0.5, -4.0)),
                RigidBody::dynamic().with_mass(0.3),
                Collider::cuboid(0.5, 0.5, 0.5),
                Model::new("builtin:cube"),
            ));
        }
        // The ball: the built-in sphere has a radius of 1, scaled to 0.5.
        let ball = world.spawn((
            Name::new("Ball"),
            Transform::from_translation(Vec3::new(0.0, 2.0, 4.0)).with_scale(0.5),
            RigidBody::dynamic().with_mass(1.0).with_friction(0.9),
            Collider::sphere(1.0),
            Model::new("builtin:sphere"),
        ));
        Ok(Self { world, ball })
    }

    /// Advances the game by `dt` seconds. `push` comes from the keys: x to
    /// the right, y away from the camera, each from -1 to 1.
    fn update(&mut self, push: Vec2, dt: f32) {
        if let Some(physics) = self.world.resource_mut::<Physics>() {
            let impulse = Vec3::new(push.x, 0.0, -push.y) * PUSH * dt;
            // Fails only before the first step has created the ball's body.
            let _ = physics.apply_impulse(self.ball, impulse);
        }
        step_physics(&mut self.world, dt);
        propagate_transforms(&mut self.world);
    }

    /// A camera above and behind the ball, looking at it.
    fn camera(&self) -> Camera {
        let ball = self
            .world
            .get::<Transform>(self.ball)
            .map_or(Vec3::ZERO, |t| t.translation);
        Camera::look_at(ball + Vec3::new(0.0, 6.0, 9.0), ball, 60f32.to_radians())
    }
}

/// What draws the game: the device and everything made with it.
struct Renderer {
    /// Made on the first frame, for the format of the window's backbuffer.
    scene: Option<SceneRenderer>,
    models: Models,
    transients: TransientTextures,
    // Declared last: the device must outlive the resources above.
    device: AnyDevice,
}

impl Renderer {
    fn new(device: AnyDevice) -> Self {
        Self {
            scene: None,
            // Paths of `Model` components are relative to this directory.
            // The built-in models need no files.
            models: Models::new("assets"),
            transients: TransientTextures::new(),
            device,
        }
    }

    fn draw(&mut self, game: &Game) -> Result<()> {
        let Some(frame) = self.device.begin_frame()? else {
            return Ok(()); // The window is minimized.
        };
        let backbuffer = frame.backbuffer.expect("the device has a window");
        let desc = self
            .device
            .texture_desc(backbuffer)
            .expect("a live texture");
        let scene = match &mut self.scene {
            Some(scene) => scene,
            None => self
                .scene
                .insert(SceneRenderer::new(&mut self.device, desc.format)?),
        };

        // Loads the model files that new entities use and places every
        // model where its entity is.
        self.models.update(&mut self.device, &game.world);

        let mut graph = RenderGraph::new();
        let target = graph.import_texture(
            "backbuffer",
            backbuffer,
            Access::Undefined,
            Some(Access::Present),
        );
        scene.add_scenes_to_graph(
            &mut self.device,
            &mut graph,
            &self.models.scenes(),
            &game.camera(),
            &Lighting::default(),
            target,
            desc.width,
            desc.height,
        )?;
        graph.execute(&mut self.device, &mut self.transients)?;
        self.device.end_frame()?;
        Ok(())
    }

    fn shut_down(mut self) {
        if let Err(err) = self.device.wait_idle() {
            log::error!("wait_idle failed: {err}");
        }
        if let Some(scene) = self.scene.take() {
            scene.destroy(&mut self.device);
        }
        self.models.destroy(&mut self.device);
        self.transients.clear(&mut self.device);
    }
}

/// The window, its events and the frame loop, with winit.
struct App {
    game: Game,
    keys: HashSet<KeyCode>,
    window: Option<Arc<Window>>,
    renderer: Option<Renderer>,
    last_frame: Instant,
    frames: u64,
    frame_limit: Option<u64>,
    failed: bool,
}

impl App {
    fn fail(&mut self, event_loop: &ActiveEventLoop, message: String) {
        log::error!("{message}");
        self.failed = true;
        event_loop.exit();
    }

    /// The push of the keys held down.
    fn push(&self) -> Vec2 {
        let held = |a, b| self.keys.contains(&a) || self.keys.contains(&b);
        let axis = |positive: bool, negative: bool| f32::from(positive) - f32::from(negative);
        Vec2::new(
            axis(
                held(KeyCode::KeyD, KeyCode::ArrowRight),
                held(KeyCode::KeyA, KeyCode::ArrowLeft),
            ),
            axis(
                held(KeyCode::KeyW, KeyCode::ArrowUp),
                held(KeyCode::KeyS, KeyCode::ArrowDown),
            ),
        )
    }
}

impl ApplicationHandler for App {
    // Desktop platforms call this once at start; mobile ones also when the
    // app comes back to the foreground.
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.renderer.is_some() {
            return;
        }
        let attributes = Window::default_attributes().with_title("First game");
        let window = match event_loop.create_window(attributes) {
            Ok(window) => Arc::new(window),
            Err(err) => return self.fail(event_loop, format!("cannot open a window: {err}")),
        };
        let size = window.inner_size();
        // `TESSALY_BACKEND=d3d12` (or `vulkan`, `metal`) picks a backend.
        let options = DeviceOptions::new("first game");
        let renderer = AnyDevice::new(
            window.clone(),
            size.width,
            size.height,
            Backend::from_env(),
            &options,
        )
        .map(Renderer::new);
        match renderer {
            Ok(renderer) => self.renderer = Some(renderer),
            Err(err) => return self.fail(event_loop, format!("cannot start the GPU: {err}")),
        }
        self.last_frame = Instant::now();
        window.request_redraw();
        self.window = Some(window);
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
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
                        ElementState::Pressed => self.keys.insert(code),
                        ElementState::Released => self.keys.remove(&code),
                    };
                }
            }
            WindowEvent::RedrawRequested => {
                let now = Instant::now();
                // A long pause (a dragged window) must not launch the ball.
                let dt = (now - self.last_frame).as_secs_f32().min(0.1);
                self.last_frame = now;
                self.game.update(self.push(), dt);
                if let Some(renderer) = &mut self.renderer
                    && let Err(err) = renderer.draw(&self.game)
                {
                    return self.fail(event_loop, format!("frame failed: {err}"));
                }
                self.frames += 1;
                if self.frame_limit.is_some_and(|limit| self.frames >= limit) {
                    event_loop.exit();
                } else if let Some(window) = &self.window {
                    window.request_redraw();
                }
            }
            _ => {}
        }
    }

    fn exiting(&mut self, _: &ActiveEventLoop) {
        // GPU objects go before the window they draw into.
        if let Some(renderer) = self.renderer.take() {
            renderer.shut_down();
        }
    }
}

fn main() -> ExitCode {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();
    let frame_limit = match std::env::args().skip(1).collect::<Vec<_>>().as_slice() {
        [] => None,
        [flag, n] if flag == "--frames" && n.parse::<u64>().is_ok() => n.parse().ok(),
        _ => {
            eprintln!("usage: first_game [--frames N]");
            return ExitCode::FAILURE;
        }
    };
    let game = match Game::new() {
        Ok(game) => game,
        Err(err) => {
            log::error!("cannot start the game: {err}");
            return ExitCode::FAILURE;
        }
    };
    let mut app = App {
        game,
        keys: HashSet::new(),
        window: None,
        renderer: None,
        last_frame: Instant::now(),
        frames: 0,
        frame_limit,
        failed: false,
    };
    let result = EventLoop::new().and_then(|event_loop| event_loop.run_app(&mut app));
    if let Err(err) = result {
        log::error!("event loop error: {err}");
        return ExitCode::FAILURE;
    }
    let errors = validation_error_count();
    log::info!("frames drawn: {}, validation errors: {errors}", app.frames);
    if app.failed || errors > 0 {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}
