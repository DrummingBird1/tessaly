# 2. A first game

This chapter builds a small game: a ball that you roll with the keyboard
into a row of crates. The whole game is one file,
[`crates/tessaly/examples/first_game.rs`](../../crates/tessaly/examples/first_game.rs).
Run it from the repository:

```sh
cargo run -p tessaly --example first_game
```

Roll the ball with the arrow keys or W, A, S and D.

The game has three parts, and most Tessaly games are built the same way:

- **`Game`** holds the world and changes it each frame. It knows nothing
  about windows or GPUs, so tests can play it without either.
- **`Renderer`** owns the GPU device and draws the world.
- **`App`** owns the window, turns its events into input, and runs one
  frame each time the window asks to be redrawn.

## The world

A game's state lives in a `World`: entities, the components on them, and
resources that exist once, such as the physics simulation. Chapter 3 covers
them in detail.

```rust
/// The game without a window or a GPU: the world and its ball.
struct Game {
    world: World,
    ball: Entity,
}
```

```rust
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
```

Each `spawn` takes a tuple of components:

- `Transform` places the entity: its translation, rotation and scale.
- `RigidBody` and `Collider` make it a body in the physics world. A
  `fixed` body never moves, and a `dynamic` one falls, slides and is
  pushed. The `Physics` resource builds the bodies the first time it steps
  (chapter 6).
- `Model` draws a model file. Paths starting with `builtin:` name
  shapes that need no file: `builtin:cube`, `builtin:sphere`,
  `builtin:plane` and `builtin:cylinder`. A real game loads glTF files or
  cooked `.tscene` files instead (chapter 4).
- `Name` is for you, the editor and scripts: `world.query::<(Entity, &Name)>()`
  finds an entity by name.

## A frame of the game

```rust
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
```

`step_physics` moves the bodies and writes their new positions back to
their `Transform`s. It runs fixed steps of 1/60 s, as many as `dt` covers,
so the simulation does not depend on the frame rate.
`propagate_transforms` then computes each entity's `GlobalTransform`, its
place in the world after its parents' transforms, which the renderer
draws.

```rust
    /// A camera above and behind the ball, looking at it.
    fn camera(&self) -> Camera {
        let ball = self
            .world
            .get::<Transform>(self.ball)
            .map_or(Vec3::ZERO, |t| t.translation);
        Camera::look_at(ball + Vec3::new(0.0, 6.0, 9.0), ball, 60f32.to_radians())
    }
```

## Drawing

The renderer keeps everything it made on the GPU. The device is declared
last, because Rust drops fields in order and the other resources must be
destroyed before it.

```rust
/// What draws the game: the device and everything made with it.
struct Renderer {
    /// Made on the first frame, for the format of the window's backbuffer.
    scene: Option<SceneRenderer>,
    models: Models,
    transients: TransientTextures,
    // Declared last: the device must outlive the resources above.
    device: AnyDevice,
}
```

```rust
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
```

A frame goes like this:

1. `begin_frame` waits for a free backbuffer of the window. It returns
   `None` when the window is minimized and there is nothing to draw into.
2. `Models::update` loads the files of new `Model` components. Each file
   is loaded once, however many entities show it. Then it places one
   instance of the model for each entity.
3. A `RenderGraph` collects the frame's passes. `import_texture` gives it
   the backbuffer. The final access `Present` tells it to leave the image
   ready for the window when the frame ends.
4. `SceneRenderer::add_scenes_to_graph` adds the passes that draw the
   models: shadows, lights, the lit scene and tone mapping, with this
   camera and `Lighting`. Chapter 5 explains them.
5. `execute` orders the passes, puts barriers between them and records
   them. `end_frame` submits the work and presents the image.

At the end, the renderer waits for the GPU and destroys what it made:

```rust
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
```

## The window

Tessaly uses [winit](https://docs.rs/winit/0.30) for windows and input.
An `ApplicationHandler` receives its events:

```rust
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
```

The window and the device are made in `resumed`, not before the event loop
starts. Android and iOS can only create a window at that point, so the
same code works there too (chapter 11). `AnyDevice` is a device of whichever
graphics API the platform has.

The keys are kept in a set. Each frame turns the keys that are held into
a push:

```rust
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
```

The window asks for a redraw, and each redraw runs one frame. Then it asks
for the next one:

```rust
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
```

`dt` is capped at 0.1 s. Dragging a window can pause the program, and the
game should not jump a whole second forward afterwards.

## Next steps

- Give the crates your own models: export a glTF file from Blender, cook
  it, and set `Model::new("models/crate.tscene")` (chapter 4).
- Count the crates that fell off the floor. Read their `Transform` in
  `Game::update`, or listen for collisions (chapter 6).
- Show the count on screen with the UI (chapter 10).
- Play a sound when the ball hits a crate (chapter 8).

Beacons, in `apps/demo`, is this structure grown into a whole game. It adds
a menu, touch controls, scripts, sound and an animated character.

Next: [the ECS](03-ecs.md).
