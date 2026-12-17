# 1. Getting started

## What you need

- **Rust**, through [rustup](https://rustup.rs). Tessaly needs the version
  in the repository's `rust-toolchain.toml`. rustup installs it on its own
  when you build inside the repository. Your own project needs the same
  version or a newer one.
- **A GPU and its driver.** You need one of these: Vulkan 1.3 (Windows,
  Linux, Android), Direct3D 12 (Windows) or Metal 3 (Apple silicon Macs,
  and Intel Macs whose GPU supports Metal 3).
- **CMake 3.20 or newer and a C++17 compiler.** The first build uses them
  to compile Jolt Physics. On Windows, use Visual Studio with the "Desktop
  development with C++" workload. On macOS, use Xcode's command-line tools.
- **On Linux, ALSA's development files** for sound: `libasound2-dev` on
  Debian and Ubuntu, `alsa-lib-devel` on Fedora.
- **Optional: the [Vulkan SDK](https://vulkan.lunarg.com/).** Install it if
  you want the validation layers, which check every Vulkan call in debug
  builds. It also has `slangc`, which you need only if you write your own
  shaders.

Check your setup with an example from the repository:

```sh
git clone https://github.com/solvaris-studio/tessaly
cd tessaly
cargo run --release -p tessaly_render --example atrium
```

The first build takes a few minutes, because it compiles Jolt Physics and
wasmtime. Later builds are fast. In `atrium`, move with W, A, S and D and
drag the mouse to look around.

## A new project

Create a project and add Tessaly from crates.io:

```sh
cargo new my_game
cd my_game
```

```toml
# Cargo.toml
[dependencies]
tessaly = "1"
# The window and its events.
winit = "0.30"
# Log output, which Tessaly writes through the `log` crate.
log = "0.4"
env_logger = "0.11"
```

To follow the newest changes instead of a release, depend on the
repository: `tessaly = { git = "https://github.com/solvaris-studio/tessaly" }`.

Most games need only the `tessaly` crate. It re-exports the engine's crates
as modules: `tessaly::ecs`, `tessaly::render`, `tessaly::physics` and the
others. `tessaly::prelude` has the types that almost every game uses.

Its Cargo features:

| Feature | What it adds |
|---|---|
| `script` | WebAssembly scripting, `tessaly::script` (chapter 7). It adds wasmtime, which makes the build longer. |
| `tracy` | Profiling with Tracy (chapter 12). |
| `unstable` | The backend crates `tessaly::vulkan`, `tessaly::d3d12` and `tessaly::metal`. These are outside the semver promise (chapter 13). |

This program opens a GPU device without a window and builds a world with
one entity:

```rust no_run
use tessaly::gpu::{AnyDevice, Backend, DeviceOptions};
use tessaly::prelude::*;
use tessaly::rhi::Device;

fn main() -> tessaly::Result<()> {
    env_logger::init();
    let device = AnyDevice::new_headless(Backend::from_env(), &DeviceOptions::new("my game"))?;
    println!("rendering on {} with {}", device.info().name, device.info().backend);

    let mut world = World::new();
    world.spawn((Name::new("Player"), Transform::from_translation(Vec3::Y)));
    println!("{} entity in the world", world.len());
    Ok(())
}
```

`cargo run` prints your GPU's name. Chapter 2 opens a window and draws in
it.

## Choosing the graphics API

`Backend::Auto` uses Metal on macOS and iOS, and Vulkan everywhere else.
`Backend::from_env()` reads the `TESSALY_BACKEND` environment variable, so
you can try another API without changing the code:

```sh
TESSALY_BACKEND=d3d12 cargo run    # Windows: Direct3D 12
TESSALY_BACKEND=vulkan cargo run
```

On Windows, Vulkan is the default because it is faster in Tessaly's
largest test scene. Direct3D 12 is useful on machines whose Vulkan driver is
missing or broken.

## Debug builds and validation

In debug builds, `DeviceOptions` turns on the graphics API's validation
when it is installed. That means the Vulkan validation layers (from the
Vulkan SDK), the Direct3D 12 debug layer (the Windows optional feature
"Graphics Tools"), or Metal's API validation when `MTL_DEBUG_LAYER=1` is set.
`tessaly::gpu::validation_error_count()` returns how many errors they
reported. The engine's examples exit with an error when it is not zero.

Overlays from tools such as Steam, OBS or RivaTuner hook into Vulkan and
can cause false errors. Run without them:

```sh
VK_LOADER_LAYERS_DISABLE="~implicit~" cargo run
```

Next: [a first game](02-first-game.md).
