# 3. The ECS

Tessaly keeps a game's state in an entity-component-system, `tessaly::ecs`:

- An **entity** is an ID, `Entity`. It has no data of its own.
- A **component** is data on an entity. Any `Send + Sync + 'static` type
  can be a component: a struct, an enum, a `Vec`.
- A **resource** is data that exists once per world, such as the physics
  simulation or the sound mixer.
- A **system** is a function that reads and changes the world. A
  `Schedule` runs systems in order, and runs them in parallel when they
  touch different data.

Entities with the same set of components are stored together in one table
(an archetype). Queries walk over whole tables, so they are fast.

## Entities and components

```rust
use tessaly::prelude::*;

struct Health(u32);
struct Enemy;

fn main() {
    let mut world = World::new();
    let player = world.spawn((Name::new("Player"), Health(10)));
    let goblin = world.spawn((Name::new("Goblin"), Health(3), Enemy));

    // Read and change one entity's component.
    assert_eq!(world.get::<Health>(goblin).map(|h| h.0), Some(3));
    if let Some(mut health) = world.get_mut::<Health>(player) {
        health.0 -= 1;
    }

    // Add and remove components later.
    world.insert(player, Transform::IDENTITY).unwrap();
    world.remove::<Enemy>(goblin);
    assert!(!world.has::<Enemy>(goblin));

    world.despawn(goblin);
    assert!(!world.contains(goblin));
}
```

`spawn` takes a tuple of up to 8 components (a *bundle*). An `Entity` is
an index and a generation: once an entity is despawned, its `Entity` never
finds anything again, even after the index is reused.

## Queries

A query visits every entity that has the components it asks for:

```rust
use tessaly::prelude::*;

struct Health(u32);
struct Enemy;
struct Poisoned;

fn main() {
    let mut world = World::new();
    world.spawn((Name::new("Player"), Health(10)));
    world.spawn((Name::new("Goblin"), Health(3), Enemy, Poisoned));
    world.spawn((Name::new("Orc"), Health(8), Enemy));

    // Reading: `query` takes `&World`.
    let total: u32 = world.query::<&Health>().into_iter().map(|h| h.0).sum();
    assert_eq!(total, 21);

    // `Entity` in a query gives the entity itself, and `Option` makes a
    // component optional.
    for (entity, name, poisoned) in world.query::<(Entity, &Name, Option<&Poisoned>)>() {
        println!("{entity:?} {} poisoned: {}", name.as_str(), poisoned.is_some());
    }

    // Writing: `query_mut` takes `&mut World` and gives `Mut<T>`.
    for (mut health, _) in world.query_mut::<(&mut Health, &Poisoned)>() {
        health.0 = health.0.saturating_sub(1);
    }

    // Filters: entities with `Enemy`, without reading it.
    let enemies = world.query_filtered::<&Name, With<Enemy>>().len();
    assert_eq!(enemies, 2);
    let others = world.query_filtered::<&Name, Without<Enemy>>().len();
    assert_eq!(others, 1);
}
```

A query that changes data needs `query_mut`. The compiler rejects
`&mut T` in `query`, so two parts of a program never write the same
component at the same time.

Large queries can run on several threads with the job system:

```rust
use tessaly::jobs::JobSystem;
use tessaly::prelude::*;

struct Velocity(Vec3);

fn main() {
    let jobs = JobSystem::with_default_workers();
    let mut world = World::new();
    for i in 0..10_000 {
        world.spawn((Transform::IDENTITY, Velocity(Vec3::new(i as f32, 0.0, 0.0))));
    }
    // Batches of 1024 entities run as separate jobs.
    world
        .query_mut::<(&mut Transform, &Velocity)>()
        .par_for_each(&jobs, 1024, |(mut transform, velocity)| {
            transform.translation += velocity.0 / 60.0;
        });
}
```

## Resources

A resource is one value of a type, stored in the world:

```rust
use tessaly::prelude::*;

struct Score(u32);

fn main() {
    let mut world = World::new();
    world.insert_resource(Score(0));
    if let Some(score) = world.resource_mut::<Score>() {
        score.0 += 10;
    }
    assert_eq!(world.resource::<Score>().map(|s| s.0), Some(10));
}
```

The engine's subsystems are resources: `Physics`, `Audio`. Their update
functions, such as `step_physics(&mut world, dt)`, find them in the world.

## Events

Events carry messages from one part of the game to another, for example
"this enemy died". Each event type is added once. Readers keep an
`EventCursor`, so each of them sees every event once:

```rust
use tessaly::ecs::EventCursor;
use tessaly::prelude::*;

struct Died(Entity);

fn main() {
    let mut world = World::new();
    world.add_event::<Died>();
    let goblin = world.spawn((Name::new("Goblin"),));
    world.send_event(Died(goblin));

    let mut cursor = EventCursor::<Died>::default();
    let events = world.resource::<Events<Died>>().unwrap();
    let died: Vec<Entity> = cursor.read(events).map(|event| event.0).collect();
    assert_eq!(died, [goblin]);
    // Read once: the cursor has moved past it.
    assert_eq!(cursor.read(events).count(), 0);
}
```

An event lives for two runs of a schedule (`Schedule::run` updates the
events when it starts). A system that reads every frame sees each event
whether it runs before or after the one that sent it. Physics sends its
`CollisionEvent`s this way (chapter 6).

## Systems and schedules

A `Schedule` runs systems in the order they were added. A system can be
any `FnMut(&mut World)`, which may do anything and therefore runs alone. It
can also be a `System` that says which components and resources it reads
and writes. Consecutive `System`s whose access does not conflict form a
*stage*, and `run_parallel` runs a stage's systems at the same time:

```rust
use tessaly::ecs::System;
use tessaly::jobs::JobSystem;
use tessaly::prelude::*;

struct Velocity(Vec3);
struct Spin(f32);

fn main() {
    let mut schedule = Schedule::new();
    schedule
        .add(
            System::new("move", |ctx| {
                for (mut transform, velocity) in ctx.query::<(&mut Transform, &Velocity)>() {
                    transform.translation += velocity.0;
                }
            })
            .writes::<Transform>()
            .reads::<Velocity>(),
        )
        // Also writes `Transform`: a conflict, so it starts a new stage.
        .add(
            System::new("spin", |ctx| {
                for (mut transform, spin) in ctx.query::<(&mut Transform, &Spin)>() {
                    transform.rotation *= Quat::from_rotation_y(spin.0);
                }
            })
            .writes::<Transform>()
            .reads::<Spin>(),
        )
        // Runs alone, after the others.
        .add_system(tessaly::ecs::propagate_transforms);

    let mut world = World::new();
    let ball = world.spawn((Transform::IDENTITY, Velocity(Vec3::X), Spin(0.1)));

    let jobs = JobSystem::with_default_workers();
    schedule.run_parallel(&mut world, &jobs);
    assert_eq!(world.get::<Transform>(ball).unwrap().translation, Vec3::X);
    assert_eq!(schedule.stages().len(), 3);
}
```

A `System` that uses something it did not declare panics with a message
that names the system and the type. A schedule therefore never runs two
systems that write the same data at the same time.

Inside a system, `ctx.commands()` records changes that would otherwise
conflict with the running stage, such as spawning or despawning entities.
They are applied when the stage ends:

```rust
use tessaly::ecs::System;
use tessaly::prelude::*;

struct Health(u32);

fn main() {
    let mut schedule = Schedule::new();
    schedule.add(
        System::new("remove the dead", |ctx| {
            let dead: Vec<Entity> = ctx
                .query::<(Entity, &Health)>()
                .into_iter()
                .filter(|(_, health)| health.0 == 0)
                .map(|(entity, _)| entity)
                .collect();
            let mut commands = ctx.commands();
            for entity in dead {
                commands.despawn(entity);
            }
        })
        .reads::<Health>(),
    );

    let mut world = World::new();
    world.spawn((Health(0),));
    world.spawn((Health(5),));
    schedule.run(&mut world);
    assert_eq!(world.len(), 1);
}
```

### Change detection

Inside a system, the `Changed<T>` and `Added<T>` filters select the
entities whose `T` changed, or was added, since that system last ran.
Writing through a `Mut<T>` marks the component changed. This lets a system
skip the entities that stayed the same:

```rust
use tessaly::ecs::System;
use tessaly::prelude::*;

struct Health(u32);
/// The health values the system saw, in order.
#[derive(Default)]
struct Seen(Vec<u32>);

fn main() {
    let mut schedule = Schedule::new();
    schedule.add(
        System::new("show health", |ctx| {
            let changed: Vec<u32> = ctx
                .query_filtered::<&Health, Changed<Health>>()
                .into_iter()
                .map(|health| health.0)
                .collect();
            ctx.resource_mut::<Seen>().unwrap().0.extend(changed);
        })
        .reads::<Health>()
        .writes_resource::<Seen>(),
    );
    let mut world = World::new();
    world.insert_resource(Seen::default());
    let player = world.spawn((Health(10),));
    schedule.run(&mut world); // Sees 10: the component is new.
    schedule.run(&mut world); // Sees nothing.
    world.get_mut::<Health>(player).unwrap().0 = 9;
    schedule.run(&mut world); // Sees 9.
    assert_eq!(world.resource::<Seen>().unwrap().0, [10, 9]);
}
```

Games are not required to use schedules. Beacons calls its update functions
in order from `Game::update`, as chapter 2 does. Reach for a schedule when
the game has many systems and you want them to run in parallel.

## Hierarchies

An entity can have a parent. Its `Transform` is then relative to the
parent, and `propagate_transforms` computes the `GlobalTransform` of every
entity. Renderers, physics and audio use the global transform.

```rust
use tessaly::ecs::propagate_transforms;
use tessaly::prelude::*;

fn main() -> tessaly::Result<()> {
    let mut world = World::new();
    let ship = world.spawn((Transform::from_translation(Vec3::new(10.0, 0.0, 0.0)),));
    let cannon = world.spawn((Transform::from_translation(Vec3::new(0.0, 2.0, 0.0)),));
    world.set_parent(cannon, ship)?;

    propagate_transforms(&mut world);
    let global = world.get::<GlobalTransform>(cannon).unwrap();
    assert_eq!(global.0.transform_point3(Vec3::ZERO), Vec3::new(10.0, 2.0, 0.0));

    // Despawning the ship takes the cannon with it.
    world.despawn_recursive(ship);
    assert!(!world.contains(cannon));
    Ok(())
}
```

Call `propagate_transforms` after the game moves things and before
drawing. A parent's `Children` component lists its children. `set_parent`
refuses to make an entity its own ancestor.

Next: [scenes and assets](04-scenes-and-assets.md).
