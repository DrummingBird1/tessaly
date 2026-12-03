# RFC 0005: Physics with Jolt

- **Status:** Draft
- **Author(s):** Tessaly contributors
- **Pull request:** the M3 pull request that implements `tessaly_physics`

## Summary

Implement `tessaly_physics` as ADR 0011 decides: Jolt Physics behind a Rust
interface that the rest of the engine depends on. Entities with a
`RigidBody`, a `Collider` and a `Transform` become bodies; a
`step_physics` function keeps the Jolt world in step with the ECS, runs
fixed steps on the engine's job system, writes poses back to transforms and
sends collision events. The binding to Jolt is the `oxijolt` crate, built
from source; none of its types appear in Tessaly's interface.

## Motivation

M3 ("the world") needs things that fall, collide and can be hit by rays:
gameplay, the editor's play mode (M4) and the sample games all build on it.
Physics is the one large subsystem ADR 0011 does not write ourselves.

## Design

### The binding

Jolt is C++. Three Rust bindings exist on crates.io:

| Crate | Jolt | Build | Notes |
|---|---|---|---|
| `joltc-sys` 0.3.1 | 5.0 | CMake, bindgen at build time | Fails on current MSVC (a Windows SDK warning under Jolt's `/WX`); its build script tests the host instead of the target, so it cannot cross-compile from Windows to Android; needs libclang. |
| `oxijolt-sys` 1.6 | 5.6 | CMake, committed bindings | Builds from the vendored Jolt and joltc sources with warnings-as-errors off, checks the target (Windows, Linux, macOS, Android, wasm), maps the C runtime and the Android NDK itself. Its default `prebuilt` feature downloads binaries; with default features off it downloads nothing. |
| `oxijolt` 1.6 | 5.6 | on `oxijolt-sys` | A safe API: worlds, bodies, shapes, queries, contact events, a pluggable job system, and tests that a step gives bit-identical results on 1 and 4 threads. |

`tessaly_physics` depends on `oxijolt = "=1.6.0"` with default features off.
The exact version is pinned because the crate is young (first release
October 2026, one maintainer): an update is a reviewed change, not a side
effect of `cargo update`. Building needs CMake 3.20 and a C++17 compiler,
which ADR 0011 already accepts; Android builds also need Ninja.

Because the interface hides the binding, replacing it later (with our own
binding over `oxijolt-sys`, over joltc, or with another backend as ADR 0011
allows) changes only this crate. `tessaly_physics` itself contains no
`unsafe` code.

iOS is not among `oxijolt-sys`'s targets yet. Adding it means verifying the
generated bindings for `aarch64-apple-ios`, which needs a Mac; it is part of
the iOS work in M6.

### Components

- `RigidBody { kind, friction, restitution, linear_damping, angular_damping,
  gravity_scale, mass, sensor }`, where `kind` is `Static`, `Dynamic` or
  `Kinematic`. Constructors `RigidBody::dynamic()`, `fixed()`,
  `kinematic()` and builder methods.
- `Collider`: `Box`, `Sphere`, `Capsule`, `Cylinder`, `ConvexHull` and
  `TriangleMesh` (static and kinematic bodies only, as in Jolt), in the
  entity's local space. The entity's world scale applies to it.
- `Velocity { linear, angular }`, optional: present, it is read after each
  step and written to the body when the game changes it.
- `CollisionEvent::Started(a, b)` and `Stopped(a, b)`, sent through
  `Events<CollisionEvent>` when the world has them. The pair is ordered by
  entity bits, so the same pair always reads the same way.

All three components derive `serde` and are registered with
`register_scene_components`, so text scenes keep their physics.

### The world and the step

`Physics` is a resource that owns the Jolt world and maps entities to
bodies. `Physics::with_jobs(settings, Arc<JobSystem>)` runs Jolt's jobs on
`tessaly_jobs` (ADR 0014) through `oxijolt`'s job system trait;
`Physics::new` uses Jolt's own threads and `single_threaded` the calling
thread. It also offers `cast_ray`, `apply_impulse` and gravity.

`step_physics(world, delta_seconds)` does, in order:

1. **Bodies follow entities.** Entities with all three components and no
   body get one, in entity order so that the same world builds the same
   bodies. A body is rebuilt when its `RigidBody` or `Collider` changed or
   its scale changed, and removed when its entity or a component is gone.
   Changes are found by comparing change ticks (`World::last_changed`, new
   in this RFC), which works with and without a schedule; `step_physics`
   advances the change tick at its end (`World::increment_change_tick`) so
   that later writes are never mistaken for ones it already saw. A body
   Jolt refuses (a dynamic triangle mesh) is logged once and retried when
   its components change.
2. **The game's changes go in.** A dynamic body whose `Transform` differs
   from the value physics last wrote is teleported. Static bodies follow
   their world pose. Kinematic bodies get the velocity that takes them to
   their transform over the coming steps, and stop once it no longer
   changes. Written `Velocity` values are applied. Only bodies that change
   are touched, since locking a Jolt body has a cost.
3. **Fixed steps.** Elapsed time accumulates; every `fixed_timestep`
   (default 1/60 s) runs one Jolt step, at most `max_steps_per_update`
   (default 4) per call, so a long frame slows the simulation instead of
   spiralling.
4. **Results go out.** Every active dynamic body's pose is written to its
   `Transform`, relative to its parent if it has one, and its `Velocity` if
   it has one. Sleeping bodies are not written, so they cause no change
   detection.
5. **Collision events.** Jolt reports contacts per pair of sub-shapes; the
   world counts them per pair of bodies and sends `Started` when the first
   appears and `Stopped` when the last goes. Jolt also reports contacts as
   removed when both bodies fall asleep; such pairs are kept as dormant and
   only reported as stopped if they wake up without touching.

### Determinism

Jolt is deterministic for the same binary, the same inputs and the same
order of calls, independent of the number of threads. `step_physics` keeps
its own order fixed (bodies are created and removed in entity order), and a
test compares a pile of boxes stepped on one thread, on 1 and 4 workers of
`tessaly_jobs` and on Jolt's own threads: the transforms are bit-identical.
Determinism across platforms needs `oxijolt`'s `cross-platform-deterministic`
feature, which is slower; it is left for networking.

## Performance and safety

- One frame of 1000 boxes that are all awake: 0.72 ms on one thread and
  0.45 ms on four job workers. The same pile asleep: 71 µs, nearly all of it
  the sync with the ECS (developer desktop, release build). The benchmarks
  run in CI with the others.
- Bodies cost one hash map entry each on the Tessaly side.
- No `unsafe` code in `tessaly_physics`. The FFI boundary is `oxijolt`'s,
  whose `unsafe` code is documented and tested upstream.

## Alternatives

- **`joltc-sys`:** fails to build on current MSVC and cannot cross-compile
  to Android from Windows (see the table), and it ships the older Jolt 5.0.
- **Our own `-sys` crate over joltc:** full control, but repeats the
  binding work `oxijolt-sys` has done (target registry, CRT and NDK
  handling, committed bindings). Kept as the fallback if `oxijolt` stops
  being maintained; the hidden interface makes the switch local.
- **Rapier:** pure Rust and easy to build, which ADR 0011 weighed and
  rejected for large scenes; it remains possible behind the same interface.
- **Interpolating rendered poses between fixed steps:** smoother at frame
  rates that are not a multiple of 60 Hz. Left for later; it needs the
  previous pose per body and a render-side blend.

## Migration

None: the crate was a placeholder.

## Unresolved questions

- Collision layers and filters (which bodies collide with which), and
  joints, characters and vehicles, which Jolt and `oxijolt` already offer.
  They are added when gameplay needs them.
- Whether bodies should be built from the cooked scene's meshes
  automatically (a `Collider::from_mesh` in the asset pipeline).
- Interpolation for rendering, see above.
