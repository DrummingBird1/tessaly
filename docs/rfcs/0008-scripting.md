# RFC 0008: WebAssembly scripting

- **Status:** Draft
- **Author(s):** Tessaly contributors
- **Pull request:** the M5 pull requests that add `tessaly_script`

## Summary

Implement `tessaly_script` as [ADR 0009](../adr/0009-gameplay-rust-and-wasm.md)
decides: game logic as WebAssembly components run by wasmtime, against an
API defined in WIT. An entity gets behaviour from a `Script` component that
names a `.wasm` file. Each script instance exports `start`, `update` and
`on-collision`, and imports functions that read and change the world
through stable entity IDs. Scripts reload when their file changes, and the
editor runs them in Play.

## Motivation

M4 can build a world but not make it do anything without recompiling the
engine. Scripts let a game's logic, and mods, change without rebuilding
Rust, in any language that compiles to WebAssembly, sandboxed so a broken
or hostile mod cannot touch anything the host does not hand it.

## Design

### The API

The API is a WIT package, `tessaly:engine@0.1.0`, in
`crates/tessaly_script/wit`. Entities are their stable IDs (`u64`), the
same numbers saved scenes use, so a script never holds a pointer into the
engine and an ID stays valid while the entity exists.

```wit
package tessaly:engine@0.1.0;

interface types {
    type entity = u64;
    record vec3 { x: f32, y: f32, z: f32 }
    record quat { x: f32, y: f32, z: f32, w: f32 }
    record transform { translation: vec3, rotation: quat, scale: vec3 }
}

// `world` is a WIT keyword, hence `scene`.
interface scene {
    use types.{entity, transform};
    log: func(message: string);
    find: func(name: string) -> option<entity>;
    name: func(entity: entity) -> option<string>;
    spawn: func(name: string) -> entity;
    despawn: func(entity: entity);
    get-transform: func(entity: entity) -> option<transform>;
    set-transform: func(entity: entity, transform: transform);
    /// Any registered component, as RON text.
    get-component: func(entity: entity, component: string) -> option<string>;
    set-component: func(entity: entity, component: string, ron: string) -> result<_, string>;
    remove-component: func(entity: entity, component: string);
}

interface physics {
    use types.{entity, vec3};
    record hit { entity: entity, distance: f32, point: vec3, normal: vec3 }
    velocity: func(entity: entity) -> option<vec3>;
    set-velocity: func(entity: entity, velocity: vec3);
    apply-impulse: func(entity: entity, impulse: vec3);
    raycast: func(origin: vec3, direction: vec3, max-distance: f32) -> option<hit>;
}

interface input {
    /// Key names as in `tessaly_platform::Key`, such as "w" or "space".
    key-down: func(key: string) -> bool;
    time: func() -> f64;
}

world script {
    import scene;
    import physics;
    import input;
    use types.{entity};
    export start: func(entity: entity);
    export update: func(entity: entity, dt: f32);
    export on-collision: func(entity: entity, other: entity);
}
```

Transforms, velocities and ray casts have typed functions because scripts
use them every frame. Everything else goes through `get-component` and
`set-component`, which use the RON form of the scene registry, so a
component registered for scenes is scriptable with no extra code.

### The host

- `Script { path: String }` is a component, saved as `tessaly::Script`.
  `path` is relative to the project, like `Model::path`.
- `ScriptHost` owns the wasmtime `Engine` and a cache of compiled
  `Component`s by path. `ScriptHost::update(world, registry, input, dt)`
  instantiates scripts for new `Script` components (calling `start`),
  drops instances whose component or entity went away, delivers collision
  events, then calls `update` on every instance in stable-ID order, so a
  run is reproducible.
- Each instance has its own `Store`, so one script's memory and failures
  are its own. A trap logs the error and disables that instance until its
  file changes; the game keeps running.
- During a call the host moves the `World` into the store's data
  (`std::mem::take`) and back afterwards. Host functions then reach the
  world through `&mut` safely, with no raw pointers.
- Fuel limits how many instructions a call may run (200 million by
  default), so an infinite loop is an error, not a hang. Unlike a time
  limit, fuel stops a script at the same point on every machine.
- `ScriptHost::reload(path)` recompiles a changed file and restarts its
  instances (`start` runs again; script memory does not survive). With
  the `hot-reload` feature, the editor and the examples watch `.wasm`
  files.

### Determinism and platforms

wasmtime is configured for determinism: NaN canonicalization and
deterministic relaxed SIMD, no threads. Cranelift compiles scripts on
Windows, Linux, macOS and Android. On platforms without JIT (iOS,
consoles) the same API runs on wasmtime's Pulley interpreter or on
modules compiled ahead of time; that is M6 work.

### Writing scripts

Scripts in Rust use `wit-bindgen` with the WIT file above and build for
`wasm32-unknown-unknown`; the module is then turned into a component
(`wit-component`, or `wasm-tools component new`). Scripts get no WASI
imports, so they cannot reach files, the network or the clock except
through the API above. Example scripts live
in `crates/tessaly_script/scripts`, a separate Cargo workspace so the
engine's build does not need the WebAssembly target. Their compiled
`.wasm` files are committed, like the compiled shaders, with a manifest of
source hashes that a test checks.

### The editor

The inspector shows `Script` like any component. Play starts the script
host on the copy of the world; Stop drops it with the copy.

## Performance and safety

wasmtime adds compile time and binary size to crates that use
`tessaly_script`; nothing else depends on it. A call into a script costs
well under a microsecond; a game with thousands of scripted entities
should batch work into fewer scripts. No new `unsafe` code: the world
moves into the store instead of being reached through a pointer.

## Alternatives

- **Lua or another embedded language.** Smaller and quicker to start, but
  one language, no sandbox as strong as WebAssembly's, and ADR 0009 chose
  WebAssembly.
- **Core WebAssembly modules with a hand-written ABI.** Avoids the
  component model, but every language would need hand-written bindings;
  WIT generates them.
- **WASI (`wasm32-wasip2`).** Rust's standard library on WASI imports
  input and output interfaces even when a script never prints, so the
  host would have to link a WASI implementation. Without WASI, scripts
  stay sandboxed by construction.
- **A pointer to the world in the store.** Saves two moves per call but
  needs `unsafe` and care around re-entrancy; the move is a few words.

## Migration

None: this adds a crate and a component.

## Unresolved questions

- Script properties set per entity in the editor (an exported record type
  the inspector edits) are left for later.
- Whether scripts should see events other than collisions.
