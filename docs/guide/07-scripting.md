# 7. Scripting

Game logic can live in **scripts**: WebAssembly components that the engine
loads at run time. A designer can change a script, rebuild it in seconds,
and play the change without rebuilding the game. A script runs in a
sandbox: it reaches the world only through the functions the engine gives
it, and it cannot touch files or the network. That makes scripts safe for
mods too.

Scripting needs the `script` feature:

```toml
tessaly = { git = "https://github.com/DrummingBird1/tessaly", features = ["script"] }
```

## How a script is attached

An entity runs a script when it has a `Script` component naming a `.wasm`
file, relative to the project:

```ron
"tessaly::Script": (path: "scripts/beacon.wasm"),
```

`ScriptHost` compiles each file once, starts one instance per entity, and
calls the script's functions each frame:

```rust no_run
use tessaly::prelude::*;
use tessaly::script::{Script, ScriptHost, ScriptInput};

fn main() -> tessaly::Result<()> {
    // The registry lets scripts read and write components by name.
    let mut host = ScriptHost::new("assets", tessaly::scene_registry())?;
    let mut world = World::new();
    world.spawn((
        Name::new("Beacon 1"),
        Transform::IDENTITY,
        Script::new("scripts/beacon.wasm"),
    ));

    // Each frame: the keys held and the frame's length.
    let mut input = ScriptInput::default();
    input.keys.insert("e".to_owned());
    host.update(&mut world, &input, 1.0 / 60.0);

    for (path, error) in host.errors() {
        log::error!("script {path}: {error}");
    }
    Ok(())
}
```

Each `update` does three things. It starts instances for new `Script`
components and drops those whose entities are gone. Then it calls
`on-collision` for collisions that started since the last update, if the
world has `Events<CollisionEvent>` (chapter 6). Last, it calls `start` on new
instances and `update` on all of them.

Scripts run one at a time, in the order of their entities' stable IDs, so
the same input always gives the same result.

## The interface

Scripts and the engine talk through a [WIT](https://component-model.bytecodealliance.org/design/wit.html)
interface, `crates/tessaly_script/wit/tessaly.wit`. It is the package
`tessaly:script@1.0.0`. A script exports three functions:

| Function | When it is called |
|---|---|
| `start(entity)` | once, before the first update |
| `update(entity, dt)` | every frame, with the frame's length in seconds |
| `on-collision(entity, other)` | when the entity's body starts touching another |

It can call these functions of the engine:

| Interface | Functions |
|---|---|
| `scene` | `log`, `find` (an entity by name), `name`, `spawn`, `despawn`, `get-transform`, `set-transform`, and `get-component`, `set-component` and `remove-component` for any registered component, as RON text |
| `physics` | `velocity`, `set-velocity`, `apply-impulse`, `raycast` |
| `input` | `key-down` (a letter or digit, `"space"`, `"shift"`, `"ctrl"`, `"up"`, `"down"`, `"left"`, `"right"`), `time` |

Entities are their stable IDs (chapter 4), the same numbers as in scene
files. Components that the game registers, such as a `game::Health`, are
open to scripts by the name they were registered under.

From 1.0, a script built against `tessaly:script@1.x` runs on every later
1.x release. New functions arrive in new versions of the interface, and
old scripts keep working (chapter 13).

## A script in Rust

A script is a library crate of its own, built for `wasm32-unknown-unknown`.
Keep scripts in a separate Cargo workspace, so that building the game
never needs the WebAssembly target. Beacons keeps them in
`apps/demo/scripts`:

```toml
# scripts/spinner/Cargo.toml
[package]
name = "spinner"
version = "0.1.0"
edition = "2024"

[lib]
crate-type = ["cdylib"]

[dependencies]
wit-bindgen = { version = "0.64", default-features = false, features = ["macros", "realloc"] }
```

Copy `tessaly.wit` into the scripts' folder, or point to it in the
engine's repository. Then implement the exports:

```rust ignore
// scripts/spinner/src/lib.rs
wit_bindgen::generate!({ path: "../wit", world: "script" });

use tessaly::script::types::Quat;
use tessaly::script::{input, scene};

struct Spinner;

impl Guest for Spinner {
    fn start(entity: u64) {
        let name = scene::name(entity).unwrap_or_default();
        scene::log(&format!("{name} starts spinning"));
    }

    fn update(entity: u64, _dt: f32) {
        // Turns around Y, faster while Shift is held.
        let speed = if input::key_down("shift") { 4.0 } else { 1.0 };
        let angle = (input::time() as f32 * speed) * 0.5;
        if let Some(mut transform) = scene::get_transform(entity) {
            transform.rotation = Quat { x: 0.0, y: angle.sin(), z: 0.0, w: angle.cos() };
            scene::set_transform(entity, transform);
        }
    }

    fn on_collision(_entity: u64, _other: u64) {}
}

export!(Spinner);
```

A script keeps its own state in its instance. Each entity has its own
instance, and a `thread_local!` holds the state between calls. See
`apps/demo/scripts/beacon/src/lib.rs`, which also changes models, starts
sounds and raises bridges.

Build the module, then turn it into a component:

```sh
rustup target add wasm32-unknown-unknown
cargo build --release --target wasm32-unknown-unknown
wasm-tools component new target/wasm32-unknown-unknown/release/spinner.wasm -o ../assets/scripts/spinner.wasm
```

[`wasm-tools`](https://github.com/bytecodealliance/wasm-tools) is installed
with `cargo install wasm-tools`. You can also do this step in Rust with the
`wit-component` crate, as Beacons' `apps/demo/tools/build_scripts.rs` does.
Any language that compiles to a WebAssembly component can implement the
same interface, for example C and C++ with `wit-bindgen`.

## Reloading, errors and limits

- `host.reload("scripts/spinner.wasm")` compiles the file again and
  restarts its instances. Call it when the file changes.
- A script that fails to compile is listed by `host.errors()`. A call that
  traps, such as a panic in the script, disables that instance and logs
  the error. The other scripts keep running.
- Every call has a budget of instructions, its *fuel* (200 million by
  default, `host.set_fuel`). A script with an endless loop runs out of fuel
  and is stopped instead of freezing the game.
- Floating-point results are the same on every machine: wasmtime is set up
  so that NaN values and relaxed SIMD behave the same everywhere.
- On iOS, which forbids generating machine code at run time, scripts run in
  wasmtime's Pulley interpreter. It is slower but behaves the same.

Next: [audio](08-audio.md).
