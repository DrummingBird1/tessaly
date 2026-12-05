# 6. Physics

`tessaly::physics` simulates rigid bodies with
[Jolt Physics](https://github.com/jrouwe/JoltPhysics), the engine behind
the physics of several large games. Jolt is an implementation detail: none
of its types appear in Tessaly's API.

## Bodies

An entity becomes a body when it has a `Transform`, a `RigidBody` and a
`Collider`, and the world has a `Physics` resource. `step_physics` creates
bodies for new entities, removes those whose entities or components are
gone, simulates, and writes the new positions back into the `Transform`s:

```rust
use tessaly::physics::{PhysicsSettings, step_physics};
use tessaly::prelude::*;

fn main() -> tessaly::Result<()> {
    let mut world = World::new();
    world.insert_resource(Physics::new(PhysicsSettings::default())?);

    // The ground: a fixed box whose top is at y = 0.
    world.spawn((
        Transform::from_translation(Vec3::new(0.0, -0.5, 0.0)),
        RigidBody::fixed(),
        Collider::cuboid(50.0, 0.5, 50.0),
    ));
    // A ball dropped from 3 metres.
    let ball = world.spawn((
        Transform::from_translation(Vec3::new(0.0, 3.0, 0.0)),
        RigidBody::dynamic().with_restitution(0.5),
        Collider::sphere(0.5),
    ));

    // Two seconds at 60 frames per second.
    for _ in 0..120 {
        step_physics(&mut world, 1.0 / 60.0);
    }
    let y = world.get::<Transform>(ball).unwrap().translation.y;
    assert!((y - 0.5).abs() < 0.1, "the ball rests on the ground: {y}");
    Ok(())
}
```

The kinds of bodies:

| Kind | Moves | Use it for |
|---|---|---|
| `RigidBody::fixed()` | never | the level: floors, walls, rocks |
| `RigidBody::dynamic()` | by forces, gravity and collisions | crates, balls, ragdoll parts |
| `RigidBody::kinematic()` | only where the game puts it | moving platforms, doors, lifts |

A body's material is set with builders: `with_friction`,
`with_restitution` (bounciness), `with_mass` (in kilograms; without it, the
mass comes from the collider's volume at the density of water),
`with_gravity_scale`, and `with_sensor(true)`. A sensor detects overlaps
but does not collide: use one for trigger zones.

Colliders are in the entity's local space, and the entity's scale applies
to them:

| Collider | Shape |
|---|---|
| `Collider::cuboid(hx, hy, hz)` | a box, by half its size on each axis |
| `Collider::sphere(r)` | a sphere |
| `Collider::capsule(half_height, r)` | a capsule along Y, good for characters |
| `Collider::Cylinder { half_height, radius }` | a cylinder along Y |
| `Collider::ConvexHull { points }` | the convex hull of points |
| `Collider::TriangleMesh { vertices, triangles }` | a triangle mesh, for fixed and kinematic level geometry only |

## Moving bodies

Move a kinematic body by changing its `Transform`. Physics then moves it
there over the next step, and pushes dynamic bodies out of the way.

To push a dynamic body, apply an impulse or set its velocity:

```rust
use tessaly::physics::{PhysicsSettings, step_physics};
use tessaly::prelude::*;

fn main() -> tessaly::Result<()> {
    let mut world = World::new();
    world.insert_resource(Physics::new(PhysicsSettings::default())?);
    // A `Velocity` component reads the body's velocity after each step,
    // and writing it sets the velocity.
    let rocket = world.spawn((
        Transform::IDENTITY,
        RigidBody::dynamic().with_mass(2.0).with_gravity_scale(0.0),
        Collider::sphere(0.5),
        Velocity::default(),
    ));
    step_physics(&mut world, 1.0 / 60.0); // Creates the body.

    // 4 kg m/s on a 2 kg body: 2 m/s upwards.
    let physics = world.resource_mut::<Physics>().unwrap();
    physics.apply_impulse(rocket, Vec3::new(0.0, 4.0, 0.0))?;
    step_physics(&mut world, 1.0 / 60.0);
    let velocity = world.get::<Velocity>(rocket).unwrap().linear;
    assert!((velocity.y - 2.0).abs() < 0.01, "{velocity}");

    // Or set the velocity directly, as a character controller does.
    world.get_mut::<Velocity>(rocket).unwrap().linear = Vec3::new(3.0, 0.0, 0.0);
    step_physics(&mut world, 1.0 / 60.0);
    assert!(world.get::<Transform>(rocket).unwrap().translation.x > 0.0);
    Ok(())
}
```

Changing a `RigidBody` or a `Collider`, or an entity's scale, rebuilds its
body on the next step. Beacons' robot is a dynamic capsule whose velocity
the game sets each frame from the player's input. The game also turns the
capsule upright again whenever a collision tips it.

## Time steps

`step_physics(world, dt)` runs fixed steps of `PhysicsSettings::fixed_timestep`
(1/60 s by default), as many as the time covers, and keeps the remainder for
the next call. The simulation is therefore the same at 30, 60 or 144 frames
per second. After a very long frame it runs at most `max_steps_per_update`
steps (4 by default) and drops the rest. The game then slows down for a
moment instead of freezing.

```rust
use tessaly::physics::PhysicsSettings;
use tessaly::prelude::*;

fn main() -> tessaly::Result<()> {
    let mut settings = PhysicsSettings::default();
    settings.gravity = Vec3::new(0.0, -1.62, 0.0); // The Moon.
    settings.fixed_timestep = 1.0 / 120.0;
    let physics = Physics::new(settings)?;
    assert_eq!(physics.gravity(), Vec3::new(0.0, -1.62, 0.0));
    Ok(())
}
```

Jolt uses several threads for large scenes. `Physics::with_jobs(settings,
jobs)` lets it share the game's `JobSystem`, and
`Physics::single_threaded(settings)` keeps it on one thread.

## Raycasts

`cast_ray` finds the first body along a ray:

```rust
use tessaly::physics::{PhysicsSettings, step_physics};
use tessaly::prelude::*;

fn main() -> tessaly::Result<()> {
    let mut world = World::new();
    world.insert_resource(Physics::new(PhysicsSettings::default())?);
    let wall = world.spawn((
        Transform::from_translation(Vec3::new(0.0, 0.0, -10.0)),
        RigidBody::fixed(),
        Collider::cuboid(5.0, 5.0, 0.5),
    ));
    step_physics(&mut world, 1.0 / 60.0);

    let physics = world.resource::<Physics>().unwrap();
    let hit = physics.cast_ray(Vec3::ZERO, Vec3::NEG_Z, 100.0).unwrap();
    assert_eq!(hit.entity, wall);
    assert!((hit.distance - 9.5).abs() < 0.01);
    assert!(hit.normal.abs_diff_eq(Vec3::Z, 1e-3));
    Ok(())
}
```

`cast_ray_excluding` skips one entity, usually the one casting the ray.
Beacons uses it to check that the robot stands on the ground. It also
keeps the camera in front of walls with it.

## Collisions

Add the `CollisionEvent` event type, and `step_physics` sends an event
when two bodies start or stop touching:

```rust
use tessaly::ecs::EventCursor;
use tessaly::physics::{CollisionEvent, PhysicsSettings, step_physics};
use tessaly::prelude::*;

fn main() -> tessaly::Result<()> {
    let mut world = World::new();
    world.insert_resource(Physics::new(PhysicsSettings::default())?);
    world.add_event::<CollisionEvent>();
    let ground = world.spawn((
        Transform::from_translation(Vec3::new(0.0, -0.5, 0.0)),
        RigidBody::fixed(),
        Collider::cuboid(10.0, 0.5, 10.0),
    ));
    let ball = world.spawn((
        Transform::from_translation(Vec3::new(0.0, 1.0, 0.0)),
        RigidBody::dynamic(),
        Collider::sphere(0.5),
    ));

    let mut cursor = EventCursor::<CollisionEvent>::default();
    let mut landed = false;
    for _ in 0..60 {
        step_physics(&mut world, 1.0 / 60.0);
        let events = world.resource::<Events<CollisionEvent>>().unwrap();
        for event in cursor.read(events) {
            if let CollisionEvent::Started(a, b) = *event {
                landed |= [a, b].contains(&ball) && [a, b].contains(&ground);
            }
        }
        // Without a schedule, the game updates the events itself.
        world.update_events();
    }
    assert!(landed);
    Ok(())
}
```

The two entities of an event are always in the same order, so a pair
always reads the same way. Scripts receive the same collisions through
their `on-collision` function (chapter 7).

Next: [scripting](07-scripting.md).
