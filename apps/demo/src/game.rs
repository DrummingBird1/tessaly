//! The game itself, without a window or a GPU: the world, the robot, the
//! beacons and the camera. `main.rs` feeds it input and draws what it
//! holds. The beacons' own logic is a script, `scripts/beacon`.

use std::path::Path;

use tessaly::anim::{AnimationPlayer, advance_animations};
use tessaly::audio::{Audio, update_audio_at};
use tessaly::ecs::{Entity, Name, World, propagate_transforms};
use tessaly::math::{Quat, Transform, Vec2, Vec3};
use tessaly::physics::{Physics, PhysicsSettings, Velocity, step_physics};
use tessaly::render::{Camera, Light, Lighting};
use tessaly::script::{ScriptHost, ScriptInput};

use crate::components::{self, Beacon};

/// What the player asks for in one frame.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Input {
    /// Walking: x to the right, y forward, each from -1 to 1.
    pub movement: Vec2,
    /// Turning the camera, in radians: x around the vertical axis, y up
    /// and down.
    pub look: Vec2,
    /// Jump, when on the ground.
    pub jump: bool,
    /// The action button: lights a beacon next to the robot.
    pub action: bool,
}

/// Walking speed, in metres per second.
const SPEED: f32 = 4.5;
/// Upward speed of a jump, in metres per second: about 0.9 m high.
const JUMP_SPEED: f32 = 4.3;
/// From the centre of the robot's capsule down to its feet.
const FEET: f32 = 0.75;
/// How far the camera stays behind the robot, when no wall is closer.
const CAMERA_DISTANCE: f32 = 7.0;
/// Below this height the robot has fallen off the island.
const FALL_LIMIT: f32 = -15.0;

/// The world of the game and the state of its player.
pub struct Game {
    /// The island, its bodies and models.
    pub world: World,
    robot: Entity,
    robot_model: Entity,
    /// Where the robot comes back after a fall.
    spawn: Vec3,
    /// The camera's angle around the robot, in radians; 0 looks along -Z.
    yaw: f32,
    /// The camera's angle above the horizon, in radians.
    pitch: f32,
    /// The direction the robot's model faces, in radians around +Y.
    facing: f32,
    grounded: bool,
    scripts: ScriptHost,
    /// The beacons, in order.
    beacons: Vec<Entity>,
    /// Seconds played.
    elapsed: f32,
    /// The seconds it took to light every beacon, once they are.
    finished: Option<f32>,
}

fn find(world: &World, name: &str) -> Result<Entity, String> {
    world
        .query::<(Entity, &Name)>()
        .into_iter()
        .find(|(_, n)| n.as_str() == name)
        .map(|(entity, _)| entity)
        .ok_or_else(|| format!("the scene has no entity named {name:?}"))
}

impl Game {
    /// Loads the island from `assets/scenes/island.scene.ron`. Without
    /// `sound`, the game plays no sound and needs no sound card, for tests.
    pub fn new(assets: &Path, sound: bool) -> Result<Self, String> {
        let path = assets.join("scenes").join("island.scene.ron");
        let text =
            std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        let mut world = World::new();
        world
            .load_scene(&components::registry(), &text)
            .map_err(|e| format!("{}: {e}", path.display()))?;
        let physics =
            Physics::new(PhysicsSettings::default()).map_err(|e| format!("physics: {e}"))?;
        world.insert_resource(physics);
        world.insert_resource(if sound {
            Audio::new(assets)
        } else {
            Audio::silent(assets)
        });
        let scripts =
            ScriptHost::new(assets, components::registry()).map_err(|e| format!("scripts: {e}"))?;
        let beacons = (1..=5)
            .map(|number| find(&world, &format!("Beacon {number}")))
            .collect::<Result<_, _>>()?;

        let robot = find(&world, "Robot")?;
        let robot_model = find(&world, "Robot model")?;
        world
            .insert(robot, Velocity::default())
            .map_err(|e| e.to_string())?;
        let spawn = world
            .get::<Transform>(robot)
            .map_or(Vec3::ZERO, |t| t.translation);
        let mut game = Self {
            world,
            robot,
            robot_model,
            spawn,
            yaw: 0.0,
            pitch: 0.35,
            facing: 0.0,
            grounded: false,
            scripts,
            beacons,
            elapsed: 0.0,
            finished: None,
        };
        propagate_transforms(&mut game.world);
        Ok(game)
    }

    /// The robot's position: the centre of its capsule.
    pub fn robot_position(&self) -> Vec3 {
        self.world
            .get::<Transform>(self.robot)
            .map_or(Vec3::ZERO, |t| t.translation)
    }

    /// Advances the game by `dt` seconds.
    pub fn update(&mut self, input: &Input, dt: f32) {
        self.yaw += input.look.x;
        self.pitch = (self.pitch + input.look.y).clamp(-0.1, 1.2);

        // Walking is relative to the camera.
        let forward = self.forward();
        let right = forward.cross(Vec3::Y);
        let mut wish = right * input.movement.x + forward * input.movement.y;
        if wish.length() > 1.0 {
            wish = wish.normalize();
        }
        let wish = wish * SPEED;

        let position = self.robot_position();
        self.grounded = self.world.resource::<Physics>().is_some_and(|physics| {
            physics
                .cast_ray_excluding(position, Vec3::NEG_Y, FEET + 0.1, self.robot)
                .is_some()
        });
        let mut velocity = self
            .world
            .get::<Velocity>(self.robot)
            .copied()
            .unwrap_or_default();
        velocity.linear.x = wish.x;
        velocity.linear.z = wish.z;
        if input.jump && self.grounded {
            velocity.linear.y = JUMP_SPEED;
        }
        velocity.angular = Vec3::ZERO;
        if let Some(mut v) = self.world.get_mut::<Velocity>(self.robot) {
            *v = velocity;
        }
        // The capsule stays upright: pushes from crates must not tip it.
        if let Some(transform) = self.world.get::<Transform>(self.robot)
            && transform.rotation.angle_between(Quat::IDENTITY) > 0.01
            && let Some(mut transform) = self.world.get_mut::<Transform>(self.robot)
        {
            transform.rotation = Quat::IDENTITY;
        }

        // The model turns towards where the robot walks.
        if wish.length_squared() > 0.01 {
            let target = (-wish.x).atan2(-wish.z);
            let mut delta = (target - self.facing) % std::f32::consts::TAU;
            if delta > std::f32::consts::PI {
                delta -= std::f32::consts::TAU;
            } else if delta < -std::f32::consts::PI {
                delta += std::f32::consts::TAU;
            }
            self.facing += delta * (12.0 * dt).min(1.0);
            if let Some(mut model) = self.world.get_mut::<Transform>(self.robot_model) {
                model.rotation = Quat::from_rotation_y(self.facing);
            }
        }

        step_physics(&mut self.world, dt);
        self.animate(dt);
        let mut keys = std::collections::HashSet::new();
        if input.action {
            keys.insert("e".to_owned());
        }
        self.scripts
            .update(&mut self.world, &ScriptInput { keys }, dt);
        for (path, err) in self.scripts.errors() {
            log::error!("script {path}: {err}");
        }

        self.elapsed += dt;
        if self.finished.is_none() && self.lit_count() == self.beacons.len() {
            self.finished = Some(self.elapsed);
            log::info!("every beacon lit in {:.1} s", self.elapsed);
        }
        if self.robot_position().y < FALL_LIMIT {
            self.respawn();
        }
        propagate_transforms(&mut self.world);

        let camera = self.camera();
        let forward = self.forward();
        let right = forward.cross(Vec3::Y);
        update_audio_at(&mut self.world, dt, camera.position, right);
    }

    /// Walks when the robot moves and idles when it stands, crossfading
    /// between the two, with the steps keeping pace with the speed.
    fn animate(&mut self, dt: f32) {
        let speed = self
            .world
            .get::<Velocity>(self.robot)
            .map_or(0.0, |v| Vec2::new(v.linear.x, v.linear.z).length());
        if let Some(mut player) = self.world.get_mut::<AnimationPlayer>(self.robot_model) {
            if speed > 0.5 {
                player.play("walk", 0.2);
                player.speed = (speed / SPEED).clamp(0.5, 1.5);
            } else {
                player.play("idle", 0.3);
                player.speed = 1.0;
            }
        }
        advance_animations(&mut self.world, dt);
    }

    /// The animation the robot plays.
    #[cfg(test)]
    pub fn robot_animation(&self) -> Option<&str> {
        self.world
            .get::<AnimationPlayer>(self.robot_model)
            .map(|player| player.animation.as_str())
    }

    /// How many beacons are lit.
    pub fn lit_count(&self) -> usize {
        self.lit_beacons().count()
    }

    /// The seconds it took to light every beacon, once they are.
    pub fn finished(&self) -> Option<f32> {
        self.finished
    }

    /// Seconds played.
    pub fn elapsed(&self) -> f32 {
        self.elapsed
    }

    /// Whether the robot stands next to a beacon it has not lit, within the
    /// beacon script's reach.
    pub fn near_unlit_beacon(&self) -> bool {
        let robot = self.robot_position();
        self.beacons.iter().any(|&entity| {
            let lit = self.world.get::<Beacon>(entity).is_some_and(|b| b.lit);
            let Some(base) = self.world.get::<Transform>(entity).map(|t| t.translation) else {
                return false;
            };
            let sideways = Vec2::new(robot.x - base.x, robot.z - base.z).length();
            !lit && sideways < 2.0 && (robot.y - base.y).abs() < 2.0
        })
    }

    /// Sets the volume of every sound, from 0 to 1.
    pub fn set_volume(&mut self, volume: f32) {
        if let Some(audio) = self.world.resource_mut::<Audio>() {
            audio.set_volume(volume);
        }
    }

    /// While the menus are open: the world stands still, sounds follow
    /// the volume setting, and the camera turns slowly around the robot
    /// when `orbit` is set.
    pub fn idle(&mut self, dt: f32, orbit: bool) {
        if orbit {
            self.yaw += 0.15 * dt;
        }
        let camera = self.camera();
        let right = self.forward().cross(Vec3::Y);
        update_audio_at(&mut self.world, 0.0, camera.position, right);
    }

    fn lit_beacons(&self) -> impl Iterator<Item = (usize, Vec3)> + '_ {
        self.beacons
            .iter()
            .enumerate()
            .filter_map(|(index, &entity)| {
                self.world
                    .get::<Beacon>(entity)
                    .filter(|beacon| beacon.lit)
                    .and(self.world.get::<Transform>(entity))
                    .map(|transform| (index, transform.translation))
            })
    }

    /// The horizontal direction the camera looks.
    fn forward(&self) -> Vec3 {
        Vec3::new(-self.yaw.sin(), 0.0, -self.yaw.cos())
    }

    /// Puts the robot back next to the last beacon it lit, or where it
    /// started.
    fn respawn(&mut self) {
        let spawn = self.lit_beacons().last().map_or(self.spawn, |(_, base)| {
            base + Vec3::new(0.0, FEET + 0.3, 1.3)
        });
        if let Some(mut transform) = self.world.get_mut::<Transform>(self.robot) {
            transform.translation = spawn;
            transform.rotation = Quat::IDENTITY;
        }
        if let Some(mut velocity) = self.world.get_mut::<Velocity>(self.robot) {
            *velocity = Velocity::default();
        }
    }

    /// The camera behind the robot, moved in front of any wall between
    /// them.
    pub fn camera(&self) -> Camera {
        let target = self.robot_position() + Vec3::new(0.0, 0.8, 0.0);
        let direction = Vec3::new(
            self.yaw.sin() * self.pitch.cos(),
            self.pitch.sin(),
            self.yaw.cos() * self.pitch.cos(),
        );
        let distance = self
            .world
            .resource::<Physics>()
            .and_then(|physics| {
                physics.cast_ray_excluding(target, direction, CAMERA_DISTANCE, self.robot)
            })
            .map_or(CAMERA_DISTANCE, |hit| (hit.distance - 0.3).max(0.5));
        Camera::look_at(target + direction * distance, target, 60f32.to_radians())
    }

    /// The light of the scene: the sun low at dusk.
    pub fn lighting(&self) -> Lighting {
        Lighting {
            sun_direction: Vec3::new(0.8, 0.3, -0.55),
            sun_radiance: Vec3::new(3.4, 2.0, 1.1),
            sky: Vec3::new(0.26, 0.24, 0.38),
            ground: Vec3::new(0.09, 0.07, 0.07),
            exposure: 1.0,
            lights: self
                .lit_beacons()
                .map(|(_, base)| {
                    Light::point(
                        base + Vec3::new(0.0, 1.42, 0.0),
                        Vec3::new(1.0, 0.7, 0.35),
                        12.0,
                        14.0,
                    )
                })
                .collect(),
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub(crate) fn game() -> Game {
        Game::new(&Path::new(env!("CARGO_MANIFEST_DIR")).join("assets"), false).unwrap()
    }

    const DT: f32 = 1.0 / 60.0;

    #[test]
    fn the_robot_lands_and_stands_still() {
        let mut game = game();
        for _ in 0..120 {
            game.update(&Input::default(), DT);
        }
        let position = game.robot_position();
        assert!(game.grounded, "the robot is on the ground");
        assert!(
            (position.y - FEET).abs() < 0.05,
            "standing on the start platform: {position}"
        );
    }

    #[test]
    fn the_robot_walks_where_the_camera_looks() {
        let mut game = game();
        let start = game.robot_position();
        let forward = Input {
            movement: Vec2::new(0.0, 1.0),
            ..Input::default()
        };
        for _ in 0..60 {
            game.update(&forward, DT);
        }
        let moved = game.robot_position() - start;
        assert!(
            moved.z < -3.5,
            "walked about SPEED metres along -Z: {moved}"
        );
        assert!(moved.x.abs() < 0.2, "and not sideways: {moved}");
        assert_eq!(game.robot_animation(), Some("walk"));
        for _ in 0..30 {
            game.update(&Input::default(), DT);
        }
        assert_eq!(game.robot_animation(), Some("idle"));
    }

    #[test]
    fn the_robot_jumps() {
        let mut game = game();
        for _ in 0..60 {
            game.update(&Input::default(), DT);
        }
        let ground = game.robot_position().y;
        let jump = Input {
            jump: true,
            ..Input::default()
        };
        game.update(&jump, DT);
        let mut highest = ground;
        for _ in 0..40 {
            game.update(&Input::default(), DT);
            highest = highest.max(game.robot_position().y);
        }
        assert!(highest - ground > 0.6, "jumped {} m", highest - ground);
    }

    #[test]
    fn a_fall_puts_the_robot_back() {
        let mut game = game();
        // Off the edge of the start platform, which ends at x = 7.
        let right = Input {
            movement: Vec2::new(1.0, 0.0),
            ..Input::default()
        };
        let mut respawned = false;
        let mut lowest = f32::MAX;
        for _ in 0..600 {
            game.update(&right, DT);
            let y = game.robot_position().y;
            if y > lowest + 5.0 {
                respawned = true;
                break;
            }
            lowest = lowest.min(y);
        }
        assert!(respawned, "lowest point {lowest}");
    }

    #[test]
    fn the_robot_pushes_a_crate() {
        let mut game = game();
        let crate_1 = find(&game.world, "Crate 1").unwrap();
        let start = game.world.get::<Transform>(crate_1).unwrap().translation;
        // The crate is at (-3, 0.5, 2) and the robot at (0, 0.8, 3): walk
        // left along z = 2 by first stepping to it.
        let back = Input {
            movement: Vec2::new(0.0, 1.0),
            ..Input::default()
        };
        for _ in 0..14 {
            game.update(&back, DT);
        }
        let left = Input {
            movement: Vec2::new(-1.0, 0.0),
            ..Input::default()
        };
        for _ in 0..90 {
            game.update(&left, DT);
        }
        let moved = game.world.get::<Transform>(crate_1).unwrap().translation - start;
        assert!(moved.x < -0.5, "the crate moved {moved}");
    }

    include!("source_hash.rs");

    #[test]
    fn compiled_scripts_are_up_to_date() {
        let demo = Path::new(env!("CARGO_MANIFEST_DIR"));
        let manifest = std::fs::read_to_string(demo.join("assets/scripts/manifest.txt")).unwrap();
        for script in SCRIPTS {
            let expected = format!("{script} {:016x}", source_hash(demo, script));
            assert!(
                manifest.lines().any(|line| line == expected),
                "assets/scripts/{script}.wasm is older than its source: run                  `cargo run -p tessaly_demo --bin build_scripts`"
            );
        }
    }

    fn teleport(game: &mut Game, position: Vec3) {
        let mut transform = game.world.get_mut::<Transform>(game.robot).unwrap();
        transform.translation = position;
    }

    fn bridge_height(game: &Game, number: u32) -> f32 {
        let bridge = find(&game.world, &format!("Bridge {number}")).unwrap();
        game.world.get::<Transform>(bridge).unwrap().translation.y
    }

    #[test]
    fn a_beacon_lights_and_raises_its_bridge() {
        let mut game = game();
        let lowered = bridge_height(&game, 1);
        assert!(lowered < -3.0, "bridge 1 starts lowered: {lowered}");

        // Too far away: nothing happens.
        let action = Input {
            action: true,
            ..Input::default()
        };
        game.update(&action, DT);
        assert_eq!(game.lit_count(), 0);
        assert!(game.lighting().lights.is_empty());

        // Next to beacon 1, at (4, 0, -4).
        teleport(&mut game, Vec3::new(4.0, FEET, -2.8));
        for _ in 0..10 {
            game.update(&Input::default(), DT);
        }
        game.update(&action, DT);
        assert_eq!(game.lit_count(), 1);
        assert_eq!(game.lighting().lights.len(), 1);
        let beacon = game.beacons[0];
        assert_eq!(
            game.world
                .get::<tessaly::render::Model>(beacon)
                .unwrap()
                .path,
            "models/beacon_lit.tscene"
        );
        for _ in 0..200 {
            game.update(&Input::default(), DT);
        }
        let raised = bridge_height(&game, 1);
        assert!(
            (raised - (lowered + 4.0)).abs() < 1e-3,
            "bridge 1 rose from {lowered} to {raised}"
        );
        assert!(bridge_height(&game, 2) < -3.0, "the others stay down");

        // A fall now brings the robot back to the lit beacon.
        teleport(&mut game, Vec3::new(30.0, -20.0, 0.0));
        game.update(&Input::default(), DT);
        let back = game.robot_position();
        assert!(
            back.distance(Vec3::new(4.0, FEET + 0.3, -2.7)) < 0.5,
            "respawned at {back}"
        );
    }

    #[test]
    fn lighting_every_beacon_finishes_the_game() {
        let mut game = game();
        let action = Input {
            action: true,
            ..Input::default()
        };
        let beacons: Vec<Vec3> = game
            .beacons
            .iter()
            .map(|&b| game.world.get::<Transform>(b).unwrap().translation)
            .collect();
        for base in beacons {
            teleport(&mut game, base + Vec3::new(0.0, FEET + 0.1, 1.2));
            for _ in 0..5 {
                game.update(&Input::default(), DT);
            }
            game.update(&action, DT);
        }
        assert_eq!(game.lit_count(), 5);
        assert!(game.finished().is_some());
    }
}
