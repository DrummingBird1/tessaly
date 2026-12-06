//! Playing a saved scene as a game, as the editor's Play mode does.
//!
//! A [`ScenePlayer`] loads a scene of a project and runs the engine's
//! systems on it each frame: physics, scripts (with the `script` feature),
//! animation, transforms and audio. It does not draw: the game renders
//! [`ScenePlayer::world`] with the camera and the lighting it reports, as
//! `tessaly_runtime` does.
//!
//! ```
//! use tessaly::play::{PlayOptions, ScenePlayer};
//! use tessaly::prelude::*;
//!
//! // A ball 3 metres up. A game loads its scene with `ScenePlayer::open`.
//! let mut world = World::new();
//! world.spawn((
//!     Transform::from_translation(Vec3::new(0.0, 3.0, 0.0)),
//!     RigidBody::dynamic(),
//!     Collider::sphere(0.5),
//! ));
//! let mut player = ScenePlayer::from_world(".", world, &PlayOptions::silent())?;
//! for _ in 0..30 {
//!     player.update(1.0 / 60.0);
//! }
//! // Half a second of falling.
//! let ball = player.world().query::<&Transform>().into_iter().next().unwrap();
//! assert!(ball.translation.y < 2.0);
//! # Ok::<(), tessaly::Error>(())
//! ```

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use crate::audio::{Audio, AudioListener};
use crate::ecs::World;
use crate::math::Vec3;
use crate::physics::{CollisionEvent, Physics, PhysicsSettings};
use crate::platform::Project;
use crate::render::{Camera, Lighting};

/// How a [`ScenePlayer`] plays.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct PlayOptions {
    /// Whether sounds go to the default audio output. Without it, or
    /// without an output device, they play silently, in time.
    pub audio_output: bool,
    /// The physics world's settings.
    pub physics: PhysicsSettings,
}

impl Default for PlayOptions {
    fn default() -> Self {
        Self {
            audio_output: true,
            physics: PhysicsSettings::default(),
        }
    }
}

impl PlayOptions {
    /// Options that open no audio device: for tests, servers and offscreen
    /// rendering.
    pub fn silent() -> Self {
        Self {
            audio_output: false,
            ..Self::default()
        }
    }
}

/// A scene being played: its world and the systems that run on it.
pub struct ScenePlayer {
    world: World,
    root: PathBuf,
    keys: HashSet<String>,
    #[cfg(feature = "script")]
    scripts: Option<crate::script::ScriptHost>,
}

impl std::fmt::Debug for ScenePlayer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ScenePlayer")
            .field("root", &self.root)
            .field("entities", &self.world.len())
            .field("keys", &self.keys)
            .finish_non_exhaustive()
    }
}

impl ScenePlayer {
    /// Starts playing `scene`, the text of a `.scene.ron` file, whose
    /// models, scripts and sounds are relative to `root`.
    ///
    /// The scene is read with [`scene_registry`](crate::scene_registry), so
    /// a scene with scripts needs the `script` feature. Scripts that cannot
    /// run do not stop the scene: [`script_errors`](Self::script_errors)
    /// reports them.
    pub fn new(
        root: impl Into<PathBuf>,
        scene: &str,
        options: &PlayOptions,
    ) -> crate::Result<Self> {
        let mut world = World::new();
        world.load_scene(&crate::scene_registry(), scene)?;
        Self::from_world(root, world, options)
    }

    /// Starts playing a world built in code, whose models, scripts and
    /// sounds are relative to `root`.
    pub fn from_world(
        root: impl Into<PathBuf>,
        mut world: World,
        options: &PlayOptions,
    ) -> crate::Result<Self> {
        let root = root.into();
        world.insert_resource(Physics::new(options.physics)?);
        world.add_event::<CollisionEvent>();
        world.insert_resource(if options.audio_output {
            Audio::new(&root)
        } else {
            Audio::silent(&root)
        });
        #[cfg(feature = "script")]
        let scripts = match crate::script::ScriptHost::new(&root, crate::scene_registry()) {
            Ok(host) => Some(host),
            Err(err) => {
                log::error!("scripts do not run: {err}");
                None
            }
        };
        crate::ecs::propagate_transforms(&mut world);
        Ok(Self {
            world,
            root,
            keys: HashSet::new(),
            #[cfg(feature = "script")]
            scripts,
        })
    }

    /// Starts playing a scene of `project`: `scene`, relative to the
    /// project, or the manifest's start scene.
    pub fn open(
        project: &Project,
        scene: Option<&str>,
        options: &PlayOptions,
    ) -> crate::Result<Self> {
        let relative = scene.unwrap_or(&project.manifest().start_scene);
        let path = project.path(relative)?;
        let text = std::fs::read_to_string(&path).map_err(|source| crate::platform::Error::Io {
            path: path.clone(),
            source,
        })?;
        Self::new(project.root(), &text, options)
    }

    /// The folder the scene's files are relative to.
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// The world being played.
    pub fn world(&self) -> &World {
        &self.world
    }

    /// The world being played, to change it.
    pub fn world_mut(&mut self) -> &mut World {
        &mut self.world
    }

    /// Sets the keys held down, by the names scripts use: a lowercase
    /// letter or digit, `"space"`, `"shift"`, `"ctrl"`, `"up"`, `"down"`,
    /// `"left"` or `"right"`.
    pub fn set_keys(&mut self, keys: HashSet<String>) {
        self.keys = keys;
    }

    /// Advances the game by `dt` seconds: physics, scripts, animations,
    /// events, transforms and audio, in the order of the editor's Play
    /// mode. Without an `AudioListener` in the scene, the camera hears.
    pub fn update(&mut self, dt: f32) {
        crate::physics::step_physics(&mut self.world, dt);
        #[cfg(feature = "script")]
        if let Some(scripts) = &mut self.scripts {
            let input = crate::script::ScriptInput {
                keys: self.keys.clone(),
            };
            scripts.update(&mut self.world, &input, dt);
        }
        crate::anim::advance_animations(&mut self.world, dt);
        self.world.update_events();
        crate::ecs::propagate_transforms(&mut self.world);
        let has_listener = self
            .world
            .query::<&AudioListener>()
            .into_iter()
            .next()
            .is_some();
        if has_listener {
            crate::audio::update_audio(&mut self.world, dt);
        } else {
            let camera = self.camera();
            let to_world = camera.view.inverse();
            let right = to_world.x_axis.truncate().normalize_or(Vec3::X);
            crate::audio::update_audio_at(&mut self.world, dt, camera.position, right);
        }
    }

    /// The camera to draw with: the scene's first camera
    /// ([`render::view::SceneCamera`](crate::render::view::SceneCamera)),
    /// or [`default_camera`] if it has none.
    pub fn camera(&self) -> Camera {
        crate::render::view::scene_camera(&self.world).unwrap_or_else(default_camera)
    }

    /// The light to draw with: the default daylight and the scene's lights
    /// ([`render::view::scene_lighting`](crate::render::view::scene_lighting)).
    pub fn lighting(&self) -> Lighting {
        crate::render::view::scene_lighting(&self.world)
    }

    /// The scripts that failed to compile or stopped with an error, with
    /// their errors. Always empty without the `script` feature.
    pub fn script_errors(&self) -> Vec<(String, String)> {
        #[cfg(feature = "script")]
        if let Some(scripts) = &self.scripts {
            return scripts
                .errors()
                .into_iter()
                .map(|(path, error)| (path.to_owned(), error.to_string()))
                .collect();
        }
        Vec::new()
    }
}

/// The camera of a scene without one: the editor's starting view, from
/// above and to the side of the origin, 8 metres away.
pub fn default_camera() -> Camera {
    let (yaw, pitch, distance) = (0.6f32, 0.45f32, 8.0);
    let direction = Vec3::new(
        pitch.cos() * yaw.sin(),
        pitch.sin(),
        pitch.cos() * yaw.cos(),
    );
    let mut camera = Camera::look_at(direction * distance, Vec3::ZERO, 60f32.to_radians());
    camera.near = 0.04;
    camera.far = 400.0;
    camera
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ecs::Name;
    use crate::math::Transform;
    use crate::physics::{Collider, RigidBody};
    use crate::render::Model;
    use crate::render::view::{SceneCamera, SceneLight};

    /// A ground, a cube 3 metres above it, a camera and a light, saved as a
    /// scene.
    fn scene() -> String {
        let mut world = World::new();
        world.spawn((
            Name::new("Ground"),
            Transform {
                scale: Vec3::new(10.0, 1.0, 10.0),
                ..Transform::default()
            },
            Model::new("builtin:plane"),
            RigidBody::fixed(),
            Collider::cuboid(0.5, 0.01, 0.5),
        ));
        world.spawn((
            Name::new("Cube"),
            Transform::from_translation(Vec3::new(0.0, 3.0, 0.0)),
            Model::new("builtin:cube"),
            RigidBody::dynamic(),
            Collider::cuboid(0.5, 0.5, 0.5),
        ));
        world.spawn((
            Transform::from_translation(Vec3::new(0.0, 2.0, 6.0)),
            SceneCamera::new(50.0),
        ));
        world.spawn((
            Transform::default(),
            SceneLight::point(Vec3::ONE, 20.0, 8.0),
        ));
        world.save_scene(&crate::scene_registry()).unwrap()
    }

    fn cube_height(player: &ScenePlayer) -> f32 {
        player
            .world()
            .query::<(&Name, &Transform)>()
            .into_iter()
            .find(|(name, _)| name.as_str() == "Cube")
            .map(|(_, transform)| transform.translation.y)
            .unwrap()
    }

    #[test]
    fn the_cube_falls_onto_the_ground() {
        let mut player = ScenePlayer::new(".", &scene(), &PlayOptions::silent()).unwrap();
        assert_eq!(cube_height(&player), 3.0);
        for _ in 0..300 {
            player.update(1.0 / 60.0);
        }
        // Resting flat, its centre is 0.51 up. How it lands differs a
        // little between CPUs (on a Windows CI runner it was at 0.64), so
        // the test only checks that it fell and stopped on the ground.
        let height = cube_height(&player);
        assert!((0.4..0.9).contains(&height), "{height}");
        assert!(player.script_errors().is_empty());
    }

    #[test]
    fn the_scene_has_the_camera_and_light() {
        let player = ScenePlayer::new(".", &scene(), &PlayOptions::silent()).unwrap();
        let camera = player.camera();
        assert_eq!(camera.position, Vec3::new(0.0, 2.0, 6.0));
        assert_eq!(camera.fov, 50f32.to_radians());
        assert_eq!(player.lighting().lights.len(), 1);
        let empty = ScenePlayer::new(".", "(entities: [])", &PlayOptions::silent()).unwrap();
        assert_eq!(empty.camera(), default_camera());
    }

    #[test]
    fn broken_scenes_are_errors() {
        let unknown = "(entities: [(id: 1, components: {\"x\": ()})])";
        let error = ScenePlayer::new(".", unknown, &PlayOptions::silent()).unwrap_err();
        assert!(matches!(error, crate::Error::Ecs(_)), "{error}");
        let dir = std::env::temp_dir().join(format!("tessaly-play-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("a.scene.ron"), "(entities: [])").unwrap();
        let project = Project::open(&dir).unwrap();
        assert!(ScenePlayer::open(&project, None, &PlayOptions::silent()).is_ok());
        let error = ScenePlayer::open(&project, Some("missing.scene.ron"), &PlayOptions::silent())
            .unwrap_err();
        assert!(matches!(error, crate::Error::Platform(_)), "{error}");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
