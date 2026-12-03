# Tessaly

**An open-source game and application engine, written in Rust.**

Tessaly is built for projects that grow: from small games and 3D apps to large
productions. The goal is AAA-class architecture (a modern renderer, data-oriented
world, real tooling), developed in the open, so that anyone can learn from it,
improve it and ship with it.

> **Status: pre-alpha (milestone M1).** The Render Hardware Interface, its
> Vulkan backend, Slang shader compilation and a first render graph exist, and
> the examples draw a triangle and a textured cube. There is no scene, asset
> or gameplay layer yet. See the [roadmap](docs/ROADMAP.md).

## Goals

- **Modern rendering.** Vulkan 1.3 first, behind an engine-owned Render Hardware
  Interface (RHI); D3D12 and Metal later. Render graph, bindless resources,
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

## Try it

Requirements: Rust (the version in `rust-toolchain.toml` is installed
automatically by `rustup`) and a GPU with a Vulkan 1.3 driver.

```sh
cargo run -p tessaly_render --example triangle
cargo run -p tessaly_render --example textured_mesh
cargo run -p tessaly_render --example cube_field
cargo run -p tessaly_render --example pbr
cargo run -p tessaly_rhi_vulkan --example clear_screen
```

`triangle` draws a rotating triangle and `textured_mesh` a rotating textured
cube, both through the RHI and the render graph. `cube_field` draws a grid of
cubes that are ECS entities, updated in parallel on the job system. `pbr`
shows physically based materials, normal mapping, cascaded sun shadows,
clustered point and spot lights, and tone mapping with the library's scene
renderer. `clear_screen` uses raw Vulkan. To check your setup against the Vulkan validation layers, install the
[Vulkan SDK](https://vulkan.lunarg.com/) and run an example in a debug build;
it reports the number of validation errors when it exits.

The same examples run on Android as one app (tap to switch scenes); see
[CONTRIBUTING.md](CONTRIBUTING.md#android) for the setup.

## Repository layout

| Path | Contents |
|---|---|
| `crates/tessaly` | The facade crate that re-exports the engine |
| `crates/tessaly_*` | Engine subsystems (core, math, jobs, ecs, rhi, render, assets, ...) |
| `crates/tessaly_render/shaders` | Slang shaders and their compiled SPIR-V |
| `apps/editor` | The editor |
| `apps/runtime` | The game launcher |
| `docs/adr` | Architecture decision records |
| `docs/rfcs` | Proposals for larger changes |

Implemented so far: `tessaly_rhi`, `tessaly_rhi_vulkan`, `tessaly_shader`, the
render graph and PBR scene renderer in `tessaly_render`, the job system in
`tessaly_jobs`, a minimal ECS in `tessaly_ecs`, the math types in
`tessaly_math` and glTF import in `tessaly_assets`. The other crates are still
placeholders; each one says in its documentation which milestone implements
it. The [development log](docs/DEVLOG.md) lists what changed.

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
