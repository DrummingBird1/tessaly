# RFC 0004: The full ECS

- **Status:** Draft
- **Author(s):** Tessaly contributors
- **Pull request:** the M3 pull requests that extend `tessaly_ecs`

## Summary

Grow the minimal ECS of [RFC 0002](0002-jobs-and-minimal-ecs.md) into the
one M3 needs (ADR 0007). It adds change detection and query filters, events,
a schedule that runs systems in parallel when their declared access does not
conflict, deferred commands, parent and child hierarchies with transform
propagation, and serialization with stable entity IDs. Physics, text
scenes and the editor build on it.

## Motivation

The minimal ECS runs systems one after another and has no way to react to
changes, to send messages between systems, to relate entities, or to save a
world. Gameplay code, physics synchronization, the editor (M4) and later
networking all need these. Without them, every game would build its own
versions on top of resources.

## Design

The work lands in four pull requests, in this order.

### 1. Change detection, filters and events

- **Ticks.** The world has a change tick, a `u64` that increases by one each
  time a system runs (it never wraps in practice). Every component value
  stores the tick it was added at and the tick it last changed at, in two
  columns next to the component column.
- **`Mut<T>`.** Mutable queries yield `Mut<'_, T>` instead of `&mut T`. It
  dereferences to `T`; writing through `DerefMut` records the current tick as
  the change tick. Reading through `Deref` does not. `Mut::bypass_change_detection`
  gives the plain `&mut T` for writes that should not count.
- **Filters.** `world.query_filtered::<Q, F>()` (and the mutable variant)
  takes a filter `F`: `With<T>`, `Without<T>`, `Added<T>`, `Changed<T>`, or
  a tuple of them (all must hold). `With` and `Without` select archetypes;
  `Added` and `Changed` test each row against the tick at which the current
  system last ran.
- **Last run.** Each system in a schedule remembers the tick of its last run,
  so `Changed<T>` means "changed since this system last looked". Code outside
  a schedule sees every component as changed since tick 0.
- **Events.** `Events<E>` is a resource with two buffers. `send` appends to
  the current one; `Schedule::run` swaps the buffers once per run, so an
  event lives for two runs and every system sees it exactly once if it reads
  every run. An `EventCursor<E>` remembers how far a reader got.

### 2. Parallel schedules and commands

- **Split borrows.** Before a stage runs, the schedule takes `&mut World`
  and hands each column and resource to the stage's systems: as `&mut` to
  the one system that declared a write, as `&` to every system that
  declared a read, and not at all to the others. The borrow checker proves
  this split sound, so there are no locks and no `unsafe` code.
- **Systems declare access.** A parallel system is a closure taking
  `&mut SystemContext`, plus its access: the component types it reads and
  writes, the resources it reads and writes, and whether it needs the whole
  world. For example:

  ```rust
  schedule.add(
      System::new("integrate", |ctx| {
          for (mut p, v) in ctx.query::<(&mut Position, &Velocity)>() {
              p.0 += v.0;
          }
      })
      .writes::<Position>()
      .reads::<Velocity>(),
  );
  ```

  `SystemContext` checks every query and resource access against the
  declaration and panics, naming the system and the type, when one is
  missing. A bad declaration is a bug found on the first run, never a data
  race: an undeclared column is not even reachable.
- **Stages.** The schedule keeps systems in the order they were added and
  groups consecutive systems whose access does not conflict into a stage.
  `Schedule::run_parallel` runs the systems of a stage as jobs on
  `tessaly_jobs` (`Schedule::run` runs them one after another); stages run
  one after another. Two accesses conflict when one writes something the other reads or
  writes. Systems that need the whole world (`FnMut(&mut World)`, as today)
  are a stage of their own.
- **Commands.** Systems cannot spawn, despawn, insert or remove while others
  run. `ctx.commands()` records such changes, and the schedule applies every
  system's commands in system order at the end of the stage. `Commands::spawn`
  returns an `Entity` reserved at once, so later commands can refer to it.
- **Profiling.** Each system runs inside a `profile_scope!` with its name.

### 3. Hierarchies and transforms

- `Parent(Entity)` and `Children(Vec<Entity>)` components, kept consistent
  by `World::set_parent`, `World::remove_parent` and `World::despawn_recursive`
  (and the matching commands).
- `Transform` (local, from `tessaly_math`) and `GlobalTransform` (world
  space). A `propagate_transforms` system computes `GlobalTransform` for
  every entity whose own or any ancestor's `Transform` or `Parent` changed,
  from the roots down.

### 4. Serialization with stable IDs

- **Stable IDs.** `Entity` (index and generation) is only valid inside one
  world. A `StableId(u64)` component gives an entity an ID that survives save
  and load and can later be shared over the network. Saving assigns one to
  every saved entity that lacks it, counting up from the largest in use.
- **Registry.** A `SceneRegistry` maps names that stay the same when Rust
  types move (`"game::Health"`) to component types with `serde` support:
  `registry.register::<Health>("game::Health")`. It starts with the engine's
  `tessaly::Transform` and `tessaly::Parent`; `Children` and
  `GlobalTransform` are rebuilt on load. Unregistered components are not
  saved. Components that hold entities implement `MapEntities` and are
  registered with `register_with_entities`, so their references are
  translated.
- **Format.** `World::save_scene` writes RON: a list of entities sorted by
  stable ID, each with a map from component name to value, sorted by name.
  Entity references inside a scene are stable IDs. Saving the same world
  twice gives the same text, so scenes diff well in version control.
  `World::load_scene` reads it back with `erased-serde`, which lets the
  registry deserialize each value into the type its name stands for.

## Performance and safety

- Two `u64` ticks per component value add 16 bytes per component per entity.
  Writes through `Mut<T>` store one tick. Iteration that only reads touches
  no tick columns unless the query uses `Added` or `Changed`.
- Splitting the world for a stage costs one small allocation per system
  and archetype, independent of the number of entities.
- The ECS stays free of `unsafe` code: borrows split by the schedule
  replace the `UnsafeCell` world access other engines use.
- The benchmarks of PR #16 cover iteration and spawning; parallel schedules
  get their own benchmark.

## Alternatives

- **System parameters inferred from function signatures**
  (`fn(Query<..>, Res<..>)`), as in `bevy_ecs`: no separate declaration, but
  heavy generic machinery and either `unsafe` world access or locks anyway.
  It can be added on top of the explicit declaration later.
- **`unsafe` shared world access:** no split step, but makes the ECS's
  soundness depend on the scheduler's correctness and adds `unsafe` code that
  Miri has to check.
- **A lock per column**, so that any `&World` can write: flexible, but every
  query pays for locks and a wrong declaration deadlocks or panics at a
  random point instead of at the access.
- **Building the dependency graph from explicit `before`/`after` constraints**
  instead of insertion order: more parallelism, but harder to predict. Order
  of insertion with automatic stages is enough for M3; explicit constraints
  can be added later.
- **Hierarchies as a separate scene graph:** rejected for the same reasons as
  in ADR 0007.

## Migration

- Mutable queries yield `Mut<T>`, which dereferences like `&mut T`. Code that
  passes the value to a function taking `&mut T` writes `&mut *value`.
- `Schedule::add_system` keeps working for whole-world systems.

## Unresolved questions

- Whether `Changed<T>` should ignore writes that store an equal value
  (needs `PartialEq`; left to the caller for now).
- Whether events should be cleared by the schedule or by an explicit system.
- The RON layout of text scenes, settled with the scene work in M3.
