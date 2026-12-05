//! Runs the compiled scripts in `scripts/compiled` against real worlds.

use std::path::Path;

use tessaly_ecs::{Entity, Name, SceneRegistry, StableId, World};
use tessaly_math::{Transform, Vec3};
use tessaly_physics::{
    Collider, CollisionEvent, Physics, PhysicsSettings, RigidBody, step_physics,
};
use tessaly_script::{Script, ScriptHost, ScriptInput};

include!("../scripts/source_hash.rs");

const DT: f32 = 0.1;

fn crate_dir() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
}

fn host() -> ScriptHost {
    let _ = env_logger::builder().is_test(true).try_init();
    let mut registry = SceneRegistry::new();
    tessaly_script::register_scene_components(&mut registry);
    tessaly_physics::register_scene_components(&mut registry);
    ScriptHost::new(crate_dir().join("scripts/compiled"), registry).unwrap()
}

/// Spawns an entity with a stable ID, a name, a transform and the test
/// script.
fn scripted(world: &mut World, id: u64, name: &str) -> Entity {
    world.spawn((
        StableId(id),
        Name::new(name),
        Transform::IDENTITY,
        Script::new("test_script.wasm"),
    ))
}

fn find(world: &World, name: &str) -> Vec<Entity> {
    world
        .query::<(Entity, &Name)>()
        .into_iter()
        .filter(|(_, n)| n.as_str() == name)
        .map(|(e, _)| e)
        .collect()
}

fn translation(world: &World, entity: Entity) -> Vec3 {
    world.get::<Transform>(entity).unwrap().translation
}

#[test]
fn compiled_scripts_are_up_to_date() {
    let manifest =
        std::fs::read_to_string(crate_dir().join("scripts/compiled/manifest.txt")).unwrap();
    for script in SCRIPTS {
        let expected = format!("{script} {:016x}", source_hash(crate_dir(), script));
        assert!(
            manifest.lines().any(|line| line == expected),
            "{script} changed without rebuilding; run \
             `cargo run -p tessaly_script --example build_scripts`"
        );
    }
}

#[test]
fn scripts_move_their_entity_and_read_input() {
    let mut host = host();
    let mut world = World::new();
    let mover = scripted(&mut world, 1, "mover");
    for _ in 0..10 {
        host.update(&mut world, &ScriptInput::default(), DT);
    }
    assert!((translation(&world, mover).x - 1.0).abs() < 1e-4);

    let input = ScriptInput {
        keys: ["w".to_owned()].into(),
    };
    host.update(&mut world, &input, DT);
    assert!((translation(&world, mover).x - 1.2).abs() < 1e-4);
    assert_eq!(host.instance_count(), 1);
}

#[test]
fn start_runs_once_and_can_spawn() {
    let mut host = host();
    let mut world = World::new();
    scripted(&mut world, 1, "spawner");
    for _ in 0..3 {
        host.update(&mut world, &ScriptInput::default(), DT);
    }
    let spawned = find(&world, "spawned");
    assert_eq!(spawned.len(), 1);
    assert_eq!(translation(&world, spawned[0]).y, 2.0);
    assert_eq!(world.get::<StableId>(spawned[0]), Some(&StableId(2)));

    // A reload starts the script again.
    host.reload("test_script.wasm");
    host.update(&mut world, &ScriptInput::default(), DT);
    assert_eq!(find(&world, "spawned").len(), 2);
}

#[test]
fn components_are_read_and_written_as_ron() {
    let mut host = host();
    let mut world = World::new();
    let entity = scripted(&mut world, 1, "components");
    host.update(&mut world, &ScriptInput::default(), DT);
    assert_eq!(world.get::<Name>(entity).unwrap().as_str(), "renamed");
}

#[test]
fn a_failing_script_stops_alone() {
    let mut host = host();
    let mut world = World::new();
    let counter = scripted(&mut world, 1, "counter");
    scripted(&mut world, 2, "panicker");
    let looper = scripted(&mut world, 3, "looper");
    host.set_fuel(5_000_000);
    for _ in 0..5 {
        host.update(&mut world, &ScriptInput::default(), DT);
    }
    // Each instance has its own memory: the counter saw five updates.
    assert_eq!(translation(&world, counter).y, 5.0);
    // The looper ran out of fuel and the world survived the trap.
    assert!(world.contains(looper));
    assert_eq!(host.instance_count(), 3);
}

#[test]
fn scripts_find_and_despawn_entities() {
    let mut host = host();
    let mut world = World::new();
    scripted(&mut world, 1, "finder");
    let target = world.spawn((StableId(7), Name::new("target")));
    host.update(&mut world, &ScriptInput::default(), DT);
    assert!(!world.contains(target));
}

#[test]
fn scripts_see_collisions_and_cast_rays() {
    let mut host = host();
    let mut world = World::new();
    world.insert_resource(Physics::single_threaded(PhysicsSettings::default()).unwrap());
    world.add_event::<CollisionEvent>();
    world.spawn((
        StableId(10),
        Name::new("ground"),
        Transform::IDENTITY,
        RigidBody::fixed(),
        Collider::cuboid(10.0, 0.5, 10.0),
    ));
    let ball = world.spawn((
        StableId(11),
        Name::new("ball"),
        Transform::from_translation(Vec3::new(3.0, 3.0, 0.0)),
        RigidBody::dynamic(),
        Collider::sphere(0.5),
        Script::new("test_script.wasm"),
    ));
    let caster = scripted(&mut world, 12, "caster");
    for _ in 0..40 {
        step_physics(&mut world, DT);
        host.update(&mut world, &ScriptInput::default(), DT);
        world.update_events();
    }
    // `on-collision` set the scale when the ball landed.
    assert_eq!(world.get::<Transform>(ball).unwrap().scale.x, 2.0);
    // The ray from y = 10 straight down hits the ground's top at y = 0.5.
    assert!((translation(&world, caster).y - 9.5).abs() < 1e-3);
}

#[test]
fn removed_scripts_and_missing_files() {
    let mut host = host();
    let mut world = World::new();
    let mover = scripted(&mut world, 1, "mover");
    world.spawn((StableId(2), Script::new("missing.wasm")));
    host.update(&mut world, &ScriptInput::default(), DT);
    assert_eq!(host.instance_count(), 1);
    assert_eq!(host.errors().len(), 1);
    assert_eq!(host.errors()[0].0, "missing.wasm");

    world.remove::<Script>(mover);
    host.update(&mut world, &ScriptInput::default(), DT);
    assert_eq!(host.instance_count(), 0);
    assert!((translation(&world, mover).x - DT).abs() < 1e-4);
}

#[test]
fn scripts_are_saved_with_scenes() {
    let mut registry = SceneRegistry::new();
    tessaly_script::register_scene_components(&mut registry);
    let mut world = World::new();
    world.spawn((StableId(1), Script::new("spinner.wasm")));
    let text = world.save_scene(&registry).unwrap();
    assert!(text.contains("\"tessaly::Script\""), "{text}");
    let mut loaded = World::new();
    loaded.load_scene(&registry, &text).unwrap();
    let scripts: Vec<String> = loaded
        .query::<&Script>()
        .into_iter()
        .map(|s| s.path.clone())
        .collect();
    assert_eq!(scripts, ["spinner.wasm"]);
}

/// Scripts built against each released version of the WIT package, kept in
/// `tests/interface/<version>/`, still run: the 1.x promise of RFC 0015.
#[test]
fn scripts_built_against_every_released_interface_run() {
    let mut versions = 0;
    for dir in std::fs::read_dir(crate_dir().join("tests/interface")).unwrap() {
        let dir = dir.unwrap().path();
        let mut registry = SceneRegistry::new();
        tessaly_script::register_scene_components(&mut registry);
        tessaly_physics::register_scene_components(&mut registry);
        let mut host = ScriptHost::new(&dir, registry).unwrap();

        let mut world = World::new();
        let mover = scripted(&mut world, 1, "mover");
        scripted(&mut world, 2, "spawner");
        for _ in 0..10 {
            host.update(&mut world, &ScriptInput::default(), DT);
        }
        assert!(
            (translation(&world, mover).x - 1.0).abs() < 1e-4,
            "{} did not move its entity",
            dir.display()
        );
        assert_eq!(find(&world, "spawned").len(), 1, "{}", dir.display());
        versions += 1;
    }
    assert!(versions > 0);
}
