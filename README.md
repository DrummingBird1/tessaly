# Tessaly

**An open-source game and application engine, written in Rust.**

Tessaly is built for projects that grow: from small games and 3D apps to large
productions. The goal is AAA-class architecture (a modern renderer, data-oriented
world, real tooling), developed in the open, so that anyone can learn from it,
improve it and ship with it.

> **Status: 1.0.1, milestones M0 to M6 done.** Tessaly
> renders cooked glTF scenes with physically based shading, cascaded
> shadows, clustered lights and GPU-compressed textures on Vulkan and
> Direct3D 12, on Windows, Linux and Android (its Metal backend for macOS
> is built in CI but has not run on a Mac yet), driven by a
> job system and an ECS, with Jolt physics, hot-reload, an editor,
> WebAssembly scripting, 3D audio, animation with skinning, in-game UI
> with right-to-left text, and a runtime that packages games made in the
> editor. From 1.0 the public API follows semantic versioning. iOS
> builds with a patched physics binding and runs its physics in the
> simulator, but has not rendered anywhere yet. See the
> [roadmap](docs/ROADMAP.md), the [guide](docs/guide/README.md) and the
> [changelog](CHANGELOG.md).

## Goals

- **Modern rendering.** Vulkan 1.3 first, behind an engine-owned Render Hardware
  Interface (RHI), with Direct3D 12 and Metal backends. Render graph, bindless resources,
  GPU-driven culling, Clustered Forward+ and physically based shading.
- **Data-oriented world.** An archetype entity-component-system that is designed
  together with a work-stealing job system.
- **Real tools.** An editor (built on the engine itself) from early on, an asset
  pipeline that cooks glTF into fast platform formats, and hot-reload.
- **Gameplay in Rust and WebAssembly.** Native Rust for heavy systems; sandboxed
  WASM modules for game logic and mods, in any language that compiles to WASM.
- **One codebase, many platforms.** Windows, Linux, macOS, Android and iOS for
  version 1.0.
- **Quality you can rely on.** Strict CI, documented `unsafe`, validation-clean
  rendering and image-comparison tests.

Why each of these was chosen is recorded in the
[architecture decision records](docs/adr/README.md).

**How it is made:** Tessaly is built with the help of AI and reviewed by
the developer. CI builds and tests every change before it is merged.

## Get it

- **Use the engine:** add `tessaly = "1"` to your `Cargo.toml` and follow
  [the guide](docs/guide/README.md).
- **Download the tools:** each [release](https://github.com/solvaris-studio/tessaly/releases)
  has `tessaly-<version>-<platform>`, the editor, the runtime and the asset
  cooker in one folder, for Windows x86_64, Linux x86_64 and macOS arm64,
  and Beacons, the demo game, also for Android.
  Every file has a SHA-256 checksum and build provenance
  (`gh attestation verify <file> --repo solvaris-studio/tessaly`). The
  programs are not code-signed yet; see the
  [code signing policy](docs/CODE_SIGNING.md).

## Try it

Requirements: Rust (the version in `rust-toolchain.toml` is installed
automatically by `rustup`), a GPU with a Vulkan 1.3 driver, and CMake 3.20 or
newer with a C++17 compiler (Visual Studio on Windows), which build Jolt
Physics on the first build. On Linux, audio output also needs ALSA's
development files (`libasound2-dev` on Debian and Ubuntu).

```sh
cargo run --release -p tessaly_render --example atrium
cargo run -p tessaly_render --example pbr
cargo run -p tessaly_render --example cube_field
cargo run -p tessaly_render --example physics
cargo run -p tessaly_render --example viewer -- scene.gltf      # any glTF or cooked .tscene
cargo run -p tessaly_render --example textured_mesh
cargo run -p tessaly_render --example triangle
cargo run -p tessaly_rhi_vulkan --example clear_screen
cargo run -p tessaly_cook -- scene.gltf scene.tscene   # cook a glTF scene
cargo run -p tessaly_editor -- apps/editor/demo --open scenes/demo.scene.ron
cargo run -p tessaly_runtime -- run apps/editor/demo   # play a project without the editor
```

The editor opens a project folder: its hierarchy, inspector and asset list
edit scenes saved as `.scene.ron` files next to the project's glTF and
`.tscene` models, with undo and redo, and Play runs the physics without
changing the saved scene. Right-drag in the viewport to orbit, middle-drag to
pan, scroll to zoom and press F to frame the selection. Ctrl- and
Shift-click select several entities, and the handles in the viewport move
(W), rotate (E) and scale (R) them, with Ctrl to snap.

`tessaly_runtime` makes a project into a game you can hand out: it creates
a project, plays it as Play mode does, and packages it as a folder with the
game's executable and its files (see
[the guide](docs/guide/11-platforms.md#projects-games-made-in-the-editor)):

```sh
cargo run --release -p tessaly_runtime -- new my_game --template 3d-starter
cargo run --release -p tessaly_runtime -- run my_game
cargo run --release -p tessaly_runtime -- package my_game --out dist/my_game
```

Game logic can be written as WebAssembly scripts (see
[RFC 0008](docs/rfcs/0008-scripting.md)): a `Script` component names a
`.wasm` component built against `crates/tessaly_script/wit/tessaly.wit`, and
the engine calls its `start`, `update` and `on-collision` functions. The
example scripts in `crates/tessaly_script/scripts` rebuild with
`cargo run -p tessaly_script --example build_scripts` (this needs
`rustup target add wasm32-unknown-unknown`).

`atrium` is a walkable test scene: move with WASD (or the arrow keys), E or
Space to rise, Q or Ctrl to sink, Shift to run, and drag the mouse to look.
`pbr` shows physically based materials, normal mapping, cascaded sun shadows,
clustered point and spot lights, and tone mapping. `cube_field` draws a grid
of cubes that are ECS entities, updated in parallel on the job system.
`physics` rains cubes onto a floor, simulated by Jolt Physics. `viewer` shows
a glTF file or a cooked scene; built with `--features hot-reload` and run with
`--watch`, it reloads the scene when its files change and recompiles the
renderer's shaders when their sources change (this needs `slangc`, from the
Vulkan SDK).
`textured_mesh` and `triangle` are the smallest uses of the RHI and the render
graph, and `clear_screen` uses raw Vulkan. A short click switches scenes in
examples that have several. To check your setup against the Vulkan validation
layers, install the [Vulkan SDK](https://vulkan.lunarg.com/) and run an
example in a debug build; it reports the number of validation errors when it
exits. To see where time goes, read [docs/PROFILING.md](docs/PROFILING.md).

The same examples run on Android as one app (tap to switch scenes); see
[CONTRIBUTING.md](CONTRIBUTING.md#android) for the setup.

## Learn

[The guide](docs/guide/README.md) starts from an empty folder and ends with
a packaged game: a first game in one file, the ECS, scenes and assets,
rendering, physics, scripting, audio, animation, UI with right-to-left
text, each platform, profiling, and upgrading between versions. The API
reference is `cargo doc --open -p tessaly`.

## Repository layout

| Path | Contents |
|---|---|
| `crates/tessaly` | The facade crate that re-exports the engine |
| `crates/tessaly_*` | Engine subsystems (core, math, jobs, ecs, rhi, render, assets, ...) |
| `crates/tessaly_render/shaders` | Slang shaders and their compiled SPIR-V and DXIL |
| `apps/editor` | The editor |
| `apps/runtime` | `tessaly_runtime`: runs, packages and creates projects |
| `apps/demo` | Beacons, the demo game |
| `docs/adr` | Architecture decision records |
| `docs/rfcs` | Proposals for larger changes |

Implemented so far: `tessaly_rhi` and its Vulkan, Direct3D 12 and Metal
backends `tessaly_rhi_vulkan`, `tessaly_rhi_d3d12` and `tessaly_rhi_metal`,
`tessaly_shader`, the render graph and scene renderer
in `tessaly_render`, the job system in `tessaly_jobs`, the ECS in
`tessaly_ecs`, the math types in `tessaly_math`, glTF import and cooked
scenes in `tessaly_assets`, physics in `tessaly_physics`, scripting in
`tessaly_script`, audio in `tessaly_audio`, animation in `tessaly_anim`, in-game UI in
`tessaly_ui`, projects and the files of packaged games in
`tessaly_platform`, the editor in `apps/editor`, the runtime in
`apps/runtime`, profiling hooks in `tessaly_core`, and the
`tessaly_cook` tool. The
[development log](docs/DEVLOG.md) lists what changed.

## Contributing

Contributions are welcome. Please read [CONTRIBUTING.md](CONTRIBUTING.md) first:
every commit needs a `Signed-off-by` line (the Developer Certificate of Origin),
and larger changes start as an RFC. How decisions are made is described in
[GOVERNANCE.md](GOVERNANCE.md). Everyone taking part follows the
[Code of Conduct](CODE_OF_CONDUCT.md).

## License

Tessaly is dual-licensed under either of

- [MIT license](LICENSE-MIT)
- [Apache License, Version 2.0](LICENSE-APACHE)

at your option. Unless you explicitly state otherwise, any contribution
intentionally submitted for inclusion in Tessaly by you, as defined in the
Apache-2.0 license, shall be dual licensed as above, without any additional
terms or conditions.

## Privacy

The programs send nothing over the network and ask for no permissions. The
[privacy notice](PRIVACY.md) ([עברית](PRIVACY.md#פרטיות)) has the details,
including how the website counts visits.

Made by Solvaris · [More games, extensions and tools](https://solvaris-website.pages.dev)
