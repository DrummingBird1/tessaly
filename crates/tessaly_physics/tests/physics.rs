//! Behaviour of the physics world as seen through the ECS.

use std::sync::Arc;

use tessaly_ecs::{Entity, EventCursor, SceneRegistry, World};
use tessaly_jobs::JobSystem;
use tessaly_math::{Quat, Transform, Vec3};
use tessaly_physics::{
    Collider, CollisionEvent, Physics, PhysicsSettings, RigidBody, Velocity,
    register_scene_components, step_physics,
};

const DT: f32 = 1.0 / 60.0;

fn world_with(physics: Physics) -> (World, Entity) {
    let mut world = World::new();
    world.insert_resource(physics);
    world.add_event::<CollisionEvent>();
    // A floor whose top face is at y = 0.
    let floor = world.spawn((
        Transform::from_translation(Vec3::new(0.0, -1.0, 0.0)),
        RigidBody::fixed(),
        Collider::cuboid(50.0, 1.0, 50.0),
    ));
    (world, floor)
}

fn world() -> (World, Entity) {
    world_with(Physics::single_threaded(PhysicsSettings::default()).unwrap())
}

fn ball(world: &mut World, at: Vec3) -> Entity {
    world.spawn((
        Transform::from_translation(at),
        RigidBody::dynamic(),
        Collider::sphere(0.5),
    ))
}

fn run(world: &mut World, seconds: f32) {
    for _ in 0..(seconds / DT).round() as usize {
        step_physics(world, DT);
    }
}

fn position(world: &World, entity: Entity) -> Vec3 {
    world.get::<Transform>(entity).unwrap().translation
}

fn physics(world: &World) -> &Physics {
    world.resource::<Physics>().unwrap()
}

fn events(world: &World, cursor: &mut EventCursor<CollisionEvent>) -> Vec<CollisionEvent> {
    cursor.read(world.resource().unwrap()).copied().collect()
}

#[test]
fn a_ball_falls_and_rests_on_the_floor() {
    let (mut world, _) = world();
    let ball = ball(&mut world, Vec3::new(0.0, 3.0, 0.0));
    step_physics(&mut world, DT);
    assert!(position(&world, ball).y < 3.0, "gravity pulls it down");
    run(&mut world, 3.0);
    let y = position(&world, ball).y;
    // Jolt lets resting bodies sink in by up to its penetration slop, 0.02.
    assert!((y - 0.49).abs() < 0.02, "rests on the floor, y = {y}");
    assert_eq!(physics(&world).body_count(), 2);
}

#[test]
fn despawning_or_removing_a_component_removes_the_body() {
    let (mut world, floor) = world();
    let a = ball(&mut world, Vec3::new(0.0, 3.0, 0.0));
    let b = ball(&mut world, Vec3::new(2.0, 3.0, 0.0));
    step_physics(&mut world, DT);
    assert_eq!(physics(&world).body_count(), 3);

    world.despawn(a);
    world.remove::<Collider>(b);
    step_physics(&mut world, DT);
    assert_eq!(physics(&world).body_count(), 1);
    assert!(physics(&world).has_body(floor));

    // Restoring the component brings the body back where the entity is.
    let before = position(&world, b);
    world.insert(b, Collider::sphere(0.5)).unwrap();
    step_physics(&mut world, DT);
    assert!(physics(&world).has_body(b));
    assert!(position(&world, b).y <= before.y);
}

#[test]
fn changing_the_collider_rebuilds_the_body() {
    let (mut world, _) = world();
    let ball = ball(&mut world, Vec3::new(0.0, 3.0, 0.0));
    run(&mut world, 3.0);
    *world.get_mut::<Collider>(ball).unwrap() = Collider::sphere(1.0);
    // Lift it so the bigger sphere does not start inside the floor.
    world.get_mut::<Transform>(ball).unwrap().translation.y = 2.0;
    run(&mut world, 3.0);
    let y = position(&world, ball).y;
    assert!(
        (y - 0.99).abs() < 0.02,
        "the bigger sphere rests higher, y = {y}"
    );
    assert_eq!(physics(&world).body_count(), 2);
}

#[test]
fn scale_applies_to_the_collider() {
    let (mut world, _) = world();
    let ball = world.spawn((
        Transform::from_translation(Vec3::new(0.0, 3.0, 0.0)).with_scale(2.0),
        RigidBody::dynamic(),
        Collider::sphere(0.5),
    ));
    run(&mut world, 3.0);
    let y = position(&world, ball).y;
    assert!(
        (y - 0.99).abs() < 0.02,
        "a sphere scaled 2x rests at 1.0, y = {y}"
    );
}

#[test]
fn moving_a_dynamic_body_teleports_it() {
    let (mut world, _) = world();
    let ball = ball(&mut world, Vec3::new(0.0, 3.0, 0.0));
    run(&mut world, 3.0);
    world.get_mut::<Transform>(ball).unwrap().translation = Vec3::new(10.0, 5.0, -4.0);
    step_physics(&mut world, DT);
    let p = position(&world, ball);
    assert!((p.x - 10.0).abs() < 1e-4 && (p.z + 4.0).abs() < 1e-4);
    assert!(
        p.y < 5.0 && p.y > 4.9,
        "it falls from the new place, y = {}",
        p.y
    );
}

#[test]
fn a_kinematic_body_moves_to_its_transform_and_pushes_dynamic_ones() {
    let (mut world, _) = world();
    let pusher = world.spawn((
        Transform::from_translation(Vec3::new(-3.0, 0.5, 0.0)),
        RigidBody::kinematic(),
        Collider::cuboid(0.5, 0.5, 0.5),
    ));
    let crate_ = world.spawn((
        Transform::from_translation(Vec3::new(0.0, 0.5, 0.0)),
        RigidBody::dynamic(),
        Collider::cuboid(0.5, 0.5, 0.5),
    ));
    run(&mut world, 0.5);
    // Slide the pusher through the crate's spot over two seconds.
    for i in 1..=120 {
        world.get_mut::<Transform>(pusher).unwrap().translation.x = -3.0 + 4.0 * i as f32 / 120.0;
        step_physics(&mut world, DT);
    }
    assert!(
        (position(&world, pusher).x - 1.0).abs() < 1e-5,
        "kinematic follows its transform"
    );
    assert!(
        position(&world, crate_).x > 1.4,
        "the crate was pushed, x = {}",
        position(&world, crate_).x
    );

    // Once the transform stops changing, the pusher stops too.
    run(&mut world, 0.5);
    assert!((position(&world, pusher).x - 1.0).abs() < 1e-5);
}

#[test]
fn collisions_start_and_stop() {
    let (mut world, floor) = world();
    let ball = ball(&mut world, Vec3::new(0.0, 1.0, 0.0));
    let mut cursor = EventCursor::default();
    let mut seen = Vec::new();
    for _ in 0..60 {
        step_physics(&mut world, DT);
        seen.extend(events(&world, &mut cursor));
        world.update_events();
    }
    let pair = if floor.to_bits() < ball.to_bits() {
        (floor, ball)
    } else {
        (ball, floor)
    };
    // The ball has gone to sleep on the floor by now, which is no reason to
    // report that they stopped touching.
    assert_eq!(seen, [CollisionEvent::Started(pair.0, pair.1)]);

    // Waking it up while it still touches reports nothing either.
    world
        .resource_mut::<Physics>()
        .unwrap()
        .apply_impulse(ball, Vec3::new(0.1, 0.0, 0.0))
        .unwrap();
    for _ in 0..10 {
        step_physics(&mut world, DT);
        assert_eq!(events(&world, &mut cursor), []);
        world.update_events();
    }

    // Lifting it off reports that they separated.
    world
        .resource_mut::<Physics>()
        .unwrap()
        .apply_impulse(ball, Vec3::new(0.0, 3000.0, 0.0))
        .unwrap();
    let mut seen = Vec::new();
    for _ in 0..10 {
        step_physics(&mut world, DT);
        seen.extend(events(&world, &mut cursor));
        world.update_events();
    }
    assert_eq!(seen, [CollisionEvent::Stopped(pair.0, pair.1)]);
    run(&mut world, 3.0);
    let _ = events(&world, &mut cursor);

    world.despawn(ball);
    step_physics(&mut world, DT);
    assert_eq!(
        events(&world, &mut cursor),
        [CollisionEvent::Stopped(pair.0, pair.1)]
    );
}

#[test]
fn a_sensor_reports_overlaps_without_colliding() {
    let (mut world, _) = world();
    let sensor = world.spawn((
        Transform::from_translation(Vec3::new(0.0, 3.0, 0.0)),
        RigidBody::fixed().with_sensor(true),
        Collider::cuboid(2.0, 0.5, 2.0),
    ));
    let ball = ball(&mut world, Vec3::new(0.0, 6.0, 0.0));
    let mut cursor = EventCursor::default();
    let mut seen = Vec::new();
    for _ in 0..180 {
        step_physics(&mut world, DT);
        seen.extend(events(&world, &mut cursor));
        world.update_events();
    }
    let involves_sensor = |e: &CollisionEvent| match e {
        CollisionEvent::Started(a, b) | CollisionEvent::Stopped(a, b) => {
            *a == sensor || *b == sensor
        }
    };
    let sensor_events: Vec<_> = seen.iter().filter(|e| involves_sensor(e)).collect();
    assert!(matches!(
        sensor_events[..],
        [CollisionEvent::Started(..), CollisionEvent::Stopped(..)]
    ));
    assert!(
        position(&world, ball).y < 0.6,
        "the ball fell through the sensor"
    );
}

#[test]
fn a_ray_hits_the_closest_body() {
    let (mut world, floor) = world();
    let ball = ball(&mut world, Vec3::new(0.0, 3.0, 0.0));
    world.get_mut::<RigidBody>(ball).unwrap().gravity_scale = 0.0;
    step_physics(&mut world, DT);

    let physics = physics(&world);
    let hit = physics
        .cast_ray(Vec3::new(0.0, 10.0, 0.0), Vec3::NEG_Y, 100.0)
        .unwrap();
    assert_eq!(hit.entity, ball);
    assert!(
        (hit.distance - 6.5).abs() < 1e-3,
        "distance {}",
        hit.distance
    );
    assert!((hit.point.y - 3.5).abs() < 1e-3);
    assert!(hit.normal.y > 0.99);

    let hit = physics
        .cast_ray(Vec3::new(5.0, 10.0, 0.0), Vec3::NEG_Y, 100.0)
        .unwrap();
    assert_eq!(hit.entity, floor);
    assert!(
        physics
            .cast_ray(Vec3::new(5.0, 10.0, 0.0), Vec3::Y, 100.0)
            .is_none()
    );
    assert!(
        physics
            .cast_ray(Vec3::new(5.0, 10.0, 0.0), Vec3::NEG_Y, 5.0)
            .is_none()
    );

    // A ray that excludes the ball passes through it to the floor, even
    // when it starts inside the ball.
    for origin in [Vec3::new(0.0, 10.0, 0.0), Vec3::new(0.0, 3.0, 0.0)] {
        let hit = physics
            .cast_ray_excluding(origin, Vec3::NEG_Y, 100.0, ball)
            .unwrap();
        assert_eq!(hit.entity, floor);
    }
    let hit = physics
        .cast_ray_excluding(Vec3::new(0.0, 10.0, 0.0), Vec3::NEG_Y, 100.0, floor)
        .unwrap();
    assert_eq!(hit.entity, ball);
}

#[test]
fn velocity_is_read_and_written() {
    let (mut world, _) = world();
    let ball = world.spawn((
        Transform::from_translation(Vec3::new(0.0, 5.0, 0.0)),
        RigidBody {
            linear_damping: 0.0,
            ..RigidBody::dynamic().with_gravity_scale(0.0)
        },
        Collider::sphere(0.5),
        Velocity {
            linear: Vec3::new(2.0, 0.0, 0.0),
            angular: Vec3::ZERO,
        },
    ));
    run(&mut world, 1.0);
    let x = position(&world, ball).x;
    assert!(
        (x - 2.0).abs() < 0.05,
        "moves at its initial velocity, x = {x}"
    );

    world.get_mut::<Velocity>(ball).unwrap().linear = Vec3::new(0.0, 0.0, -3.0);
    run(&mut world, 1.0);
    let p = position(&world, ball);
    assert!(
        (p.z + 3.0).abs() < 0.1,
        "moves at the written velocity, z = {}",
        p.z
    );

    // Gravity shows up in the component.
    world.get_mut::<RigidBody>(ball).unwrap().gravity_scale = 1.0;
    run(&mut world, 0.1);
    assert!(world.get::<Velocity>(ball).unwrap().linear.y < -0.5);
}

#[test]
fn impulses_push_bodies() {
    let (mut world, _) = world();
    let ball = ball(&mut world, Vec3::new(0.0, 0.5, 0.0));
    run(&mut world, 0.5);
    world
        .resource_mut::<Physics>()
        .unwrap()
        .apply_impulse(ball, Vec3::new(0.0, 2000.0, 0.0))
        .unwrap();
    run(&mut world, 0.2);
    assert!(position(&world, ball).y > 1.0);
}

#[test]
fn a_child_body_writes_its_local_transform() {
    let (mut world, _) = world();
    let rotation = Quat::from_rotation_y(std::f32::consts::FRAC_PI_2);
    let parent = world.spawn((Transform {
        translation: Vec3::new(10.0, 0.0, 0.0),
        rotation,
        scale: Vec3::ONE,
    },));
    let child = ball(&mut world, Vec3::new(0.0, 3.0, 2.0));
    world.set_parent(child, parent).unwrap();
    run(&mut world, 3.0);

    // World position: parent * local. Local (0, y, 2) turned 90 degrees
    // about Y is (2, y, 0), plus (10, 0, 0).
    let local = *world.get::<Transform>(child).unwrap();
    let world_position = world
        .get::<Transform>(parent)
        .unwrap()
        .transform_point(local.translation);
    assert!(
        (world_position - Vec3::new(12.0, 0.49, 0.0)).length() < 0.02,
        "{world_position}"
    );
    assert!(
        (local.translation - Vec3::new(0.0, 0.49, 2.0)).length() < 0.02,
        "{}",
        local.translation
    );
}

#[test]
fn fixed_steps_follow_elapsed_time() {
    let (mut world, _) = world();
    let ball = ball(&mut world, Vec3::new(0.0, 10.0, 0.0));
    step_physics(&mut world, DT / 2.0);
    assert_eq!(position(&world, ball).y, 10.0, "half a step runs nothing");
    step_physics(&mut world, DT / 2.0);
    assert!(position(&world, ball).y < 10.0, "two halves make a step");

    // A huge frame runs at most `max_steps_per_update` steps.
    let (mut a, _) = world_with(Physics::single_threaded(PhysicsSettings::default()).unwrap());
    let (mut b, _) = world_with(Physics::single_threaded(PhysicsSettings::default()).unwrap());
    let ball_a = self::ball(&mut a, Vec3::new(0.0, 10.0, 0.0));
    let ball_b = self::ball(&mut b, Vec3::new(0.0, 10.0, 0.0));
    step_physics(&mut a, 10.0);
    for _ in 0..PhysicsSettings::default().max_steps_per_update {
        step_physics(&mut b, DT);
    }
    assert_eq!(position(&a, ball_a), position(&b, ball_b));
}

#[test]
fn a_dynamic_mesh_is_refused_and_a_static_one_works() {
    let (mut world, _) = world();
    let mesh = Collider::TriangleMesh {
        vertices: vec![
            Vec3::new(-5.0, 2.0, -5.0),
            Vec3::new(-5.0, 2.0, 5.0),
            Vec3::new(5.0, 2.0, 5.0),
            Vec3::new(5.0, 2.0, -5.0),
        ],
        triangles: vec![[0, 1, 2], [0, 2, 3]],
    };
    let dynamic = world.spawn((Transform::IDENTITY, RigidBody::dynamic(), mesh.clone()));
    let platform = world.spawn((
        Transform::from_translation(Vec3::new(20.0, 0.0, 0.0)),
        RigidBody::fixed(),
        mesh,
    ));
    let ball = ball(&mut world, Vec3::new(20.0, 4.0, 0.0));
    run(&mut world, 2.0);
    assert!(!physics(&world).has_body(dynamic));
    assert!(physics(&world).has_body(platform));
    let y = position(&world, ball).y;
    assert!((y - 2.49).abs() < 0.02, "rests on the mesh, y = {y}");

    // Fixing the body kind brings it in.
    world.get_mut::<RigidBody>(dynamic).unwrap().kind = tessaly_physics::BodyKind::Static;
    step_physics(&mut world, DT);
    assert!(physics(&world).has_body(dynamic));
}

/// A pile of boxes, stepped for two seconds; returns every box's transform.
fn pile(physics: Physics) -> Vec<Transform> {
    let (mut world, _) = world_with(physics);
    let boxes: Vec<_> = (0..64)
        .map(|i| {
            world.spawn((
                Transform {
                    translation: Vec3::new(
                        (i % 4) as f32 * 0.9,
                        1.0 + (i / 4) as f32 * 1.2,
                        (i % 3) as f32 * 0.3,
                    ),
                    rotation: Quat::from_rotation_z(i as f32 * 0.1),
                    scale: Vec3::ONE,
                },
                RigidBody::dynamic(),
                Collider::cuboid(0.5, 0.5, 0.5),
            ))
        })
        .collect();
    run(&mut world, 2.0);
    boxes
        .iter()
        .map(|&b| *world.get::<Transform>(b).unwrap())
        .collect()
}

#[test]
fn the_simulation_is_deterministic_on_any_number_of_workers() {
    let settings = PhysicsSettings::default();
    let single = pile(Physics::single_threaded(settings).unwrap());
    let one = pile(Physics::with_jobs(settings, Arc::new(JobSystem::new(1))).unwrap());
    let four = pile(Physics::with_jobs(settings, Arc::new(JobSystem::new(4))).unwrap());
    let jolt = pile(Physics::new(settings).unwrap());
    assert_eq!(single, one);
    assert_eq!(single, four);
    assert_eq!(single, jolt);
}

#[test]
fn physics_components_survive_a_scene_round_trip() {
    let (mut world, _) = world();
    let ball = world.spawn((
        Transform::from_translation(Vec3::new(0.0, 3.0, 0.0)),
        RigidBody::dynamic().with_mass(4.0).with_restitution(0.5),
        Collider::capsule(0.5, 0.25),
        Velocity {
            linear: Vec3::X,
            angular: Vec3::ZERO,
        },
    ));
    let mut registry = SceneRegistry::new();
    register_scene_components(&mut registry);
    let text = world.save_scene(&registry).unwrap();
    assert!(text.contains("tessaly::RigidBody") && text.contains("tessaly::Collider"));

    let mut loaded = World::new();
    loaded.insert_resource(Physics::single_threaded(PhysicsSettings::default()).unwrap());
    let loaded_entities = loaded.load_scene(&registry, &text).unwrap();
    let copy = *loaded_entities
        .iter()
        .find(|&&e| matches!(loaded.get::<Collider>(e), Some(Collider::Capsule { .. })))
        .unwrap();
    assert_eq!(loaded.get::<RigidBody>(copy), world.get::<RigidBody>(ball));
    assert_eq!(loaded.get::<Velocity>(copy), world.get::<Velocity>(ball));
    step_physics(&mut loaded, DT);
    assert_eq!(physics(&loaded).body_count(), 2);
}

/// The editor's inspector edits physics components through their generic
/// form, including switching a collider to another shape.
#[test]
fn components_are_editable_as_values() {
    use tessaly_ecs::reflect::{Fields, Value};

    let mut registry = SceneRegistry::new();
    tessaly_physics::register_scene_components(&mut registry);
    let mut world = World::new();
    let body = world.spawn((
        Transform::IDENTITY,
        RigidBody::dynamic().with_mass(2.0),
        Collider::cuboid(1.0, 2.0, 3.0),
        Velocity::default(),
    ));
    for name in [
        "tessaly::RigidBody",
        "tessaly::Collider",
        "tessaly::Velocity",
    ] {
        let value = registry.get_value(&world, body, name).unwrap().unwrap();
        registry.set_value(&mut world, body, name, &value).unwrap();
    }
    assert_eq!(world.get::<RigidBody>(body).unwrap().mass, Some(2.0));
    assert_eq!(
        world.get::<Collider>(body),
        Some(&Collider::cuboid(1.0, 2.0, 3.0))
    );

    let mut collider = registry
        .get_value(&world, body, "tessaly::Collider")
        .unwrap()
        .unwrap();
    let variants = registry
        .enum_variants("tessaly::Collider", &collider)
        .unwrap();
    assert!(variants[0].1.contains(&"Sphere"));
    if let Value::Enum {
        variant, fields, ..
    } = &mut collider
    {
        *variant = "Sphere".to_owned();
        *fields = Fields::Unit;
    }
    registry
        .set_value(&mut world, body, "tessaly::Collider", &collider)
        .unwrap();
    assert_eq!(world.get::<Collider>(body), Some(&Collider::sphere(0.0)));
}
