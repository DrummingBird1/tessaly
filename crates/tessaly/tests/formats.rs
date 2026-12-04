//! The file format promise of RFC 0015: RON scenes written by an earlier
//! release load in this one, and cooked scenes either load exactly or are
//! refused with an error naming their version, never misread.
//!
//! Each release keeps its files in `tests/formats/<version>/`, written by
//! the ignored test `write_format_fixtures`; `docs/RELEASING.md` says when
//! to run it.

use std::path::{Path, PathBuf};

use tessaly::anim::AnimationPlayer;
use tessaly::assets::{Error as AssetError, FORMAT_VERSION, read_scene, write_scene};
use tessaly::audio::{AudioListener, AudioSource};
use tessaly::ecs::{Name, SceneRegistry, World};
use tessaly::math::{Quat, Transform, Vec3};
use tessaly::physics::{Collider, RigidBody, Velocity};
use tessaly::render::Model;

/// The version of the cooked format of the release being written.
const COOKED_VERSION_FILE: &str = "cooked-version.txt";

fn formats_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/formats")
}

/// Every release's fixture folder.
fn releases() -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = std::fs::read_dir(formats_dir())
        .expect("tests/formats exists")
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.is_dir())
        .collect();
    dirs.sort();
    assert!(!dirs.is_empty(), "no fixtures in tests/formats");
    dirs
}

/// Every component the engine saves in scenes.
fn registry() -> SceneRegistry {
    let mut registry = SceneRegistry::new();
    tessaly::anim::register_scene_components(&mut registry);
    tessaly::audio::register_scene_components(&mut registry);
    tessaly::physics::register_scene_components(&mut registry);
    tessaly::render::model::register_scene_components(&mut registry);
    tessaly_script::register_scene_components(&mut registry);
    registry
}

/// A scene with every saved component, some of them changed from their
/// defaults.
fn reference_world() -> World {
    let mut world = World::new();
    world.spawn((
        Name::new("Ground"),
        Transform::from_translation(Vec3::new(0.0, -1.0, 0.0)),
        RigidBody::fixed(),
        Collider::cuboid(10.0, 1.0, 10.0),
        Model::new("models/ground.tscene"),
    ));
    let robot = world.spawn((
        Name::new("Robot"),
        Transform {
            translation: Vec3::new(1.0, 2.0, 3.0),
            rotation: Quat::from_rotation_y(0.5),
            scale: Vec3::splat(1.5),
        },
        RigidBody::dynamic(),
        Collider::capsule(0.4, 0.35),
        Velocity {
            linear: Vec3::new(0.0, 0.0, -2.0),
            angular: Vec3::ZERO,
        },
        tessaly_script::Script::new("scripts/robot.wasm"),
        AudioListener::default(),
    ));
    let model = world.spawn((
        Name::new("Robot model"),
        Transform::from_translation(Vec3::new(0.0, -0.75, 0.0)),
        Model::new("models/robot.tscene"),
        AnimationPlayer::new("walk"),
    ));
    world.set_parent(model, robot).unwrap();
    world.spawn((
        Name::new("Wind"),
        Transform::IDENTITY,
        AudioSource {
            volume: 0.35,
            spatial: false,
            ..AudioSource::new("sounds/wind.wav").looping()
        },
    ));
    world
}

/// A cooked scene: the editor demo's windmill.
fn reference_cooked() -> Vec<u8> {
    let path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../apps/editor/demo/models/windmill.tscene");
    std::fs::read(path).unwrap()
}

#[test]
fn scenes_of_every_release_load() {
    let registry = registry();
    let expected = reference_world().save_scene(&registry).unwrap();
    for dir in releases() {
        let text = std::fs::read_to_string(dir.join("scene.ron")).unwrap();
        let mut world = World::new();
        world
            .load_scene(&registry, &text)
            .unwrap_or_else(|e| panic!("{}: {e}", dir.display()));
        // Saved again, the scene is what this release writes for the same
        // world: every value survived, and new fields took their defaults.
        assert_eq!(
            world.save_scene(&registry).unwrap(),
            expected,
            "{}",
            dir.display()
        );
    }
}

#[test]
fn cooked_scenes_of_every_release_load_or_name_their_version() {
    for dir in releases() {
        let bytes = std::fs::read(dir.join("scene.tscene")).unwrap();
        let version: u32 = std::fs::read_to_string(dir.join(COOKED_VERSION_FILE))
            .unwrap()
            .trim()
            .parse()
            .unwrap();
        match read_scene(&bytes) {
            Ok(scene) => {
                assert_eq!(version, FORMAT_VERSION, "{}", dir.display());
                // Nothing was lost or misread: it writes back byte for byte.
                assert_eq!(write_scene(&scene), bytes, "{}", dir.display());
            }
            Err(AssetError::CookedVersion { found, expected }) => {
                assert_ne!(version, FORMAT_VERSION, "{}", dir.display());
                assert_eq!((found, expected), (version, FORMAT_VERSION));
            }
            Err(e) => panic!("{}: {e}", dir.display()),
        }
    }
}

/// Writes this release's fixtures: run it when releasing, with
/// `cargo test -p tessaly --test formats -- --ignored write`.
#[test]
#[ignore = "writes the fixtures of a release; see docs/RELEASING.md"]
fn write_format_fixtures() {
    let dir = formats_dir().join(env!("CARGO_PKG_VERSION"));
    std::fs::create_dir_all(&dir).unwrap();
    let scene = reference_world().save_scene(&registry()).unwrap();
    std::fs::write(dir.join("scene.ron"), scene).unwrap();
    let cooked = reference_cooked();
    // The windmill is rewritten in this release's format first.
    let cooked = write_scene(&read_scene(&cooked).expect("the windmill is current"));
    std::fs::write(dir.join("scene.tscene"), cooked).unwrap();
    std::fs::write(dir.join(COOKED_VERSION_FILE), format!("{FORMAT_VERSION}\n")).unwrap();
    println!("wrote {}", dir.display());
}
