# 13. Upgrading

## What the version number promises

From 1.0, Tessaly follows [semantic versioning](https://semver.org):
a release that breaks one of these needs a new major version
([RFC 0015](../rfcs/0015-api-stabilization.md)):

- **The Rust API** of the published crates, as `cargo-semver-checks` and
  the Rust API guidelines define a breaking change.
- **Cargo features.** None is removed, and features stay additive.
- **Scene files.** RON scenes written by 1.x load in every later 1.x.
- **Cooked files** (`.tscene` and cooked textures) carry a format version.
  A release may change the format, but the engine then refuses older files
  with an error that names both versions, and `tessaly_cook` writes the new
  format. It never misreads an old file.
- **The script interface.** Scripts built against `tessaly:script@1.x` run
  on every later 1.x. New functions arrive in new versions of the
  interface.
- **The command line of `tessaly_cook`**, which build scripts call.

Not covered:

- the `unstable` feature and what it enables: the backend crates
  `tessaly::vulkan`, `tessaly::d3d12` and `tessaly::metal`;
- the backend-specific variants of `AnyDevice` and `AnyCommandList`, and
  the render graph's pass API (`add_pass`, `PassBuilder` and
  `PassContext`);
- items hidden from the documentation (`#[doc(hidden)]`), and behaviour the
  documentation calls unspecified;
- the exact pixels of rendered images, and performance;
- the applications: the editor, the demo game and the runtime.

A minor release may need a newer Rust; the changelog says so. Every
published crate has the same version number, so `tessaly = "1"` in
`Cargo.toml` is all a game needs.

Before an item is removed in a major release, it is deprecated for at least
one minor release, and the deprecation note names its replacement. Build
with warnings visible before a major upgrade: each deprecation warning
tells you what to change.

## How to upgrade

1. Read the [changelog](../../CHANGELOG.md) entries between your version
   and the new one. Each one lists its breaking changes.
2. Update the version in `Cargo.toml` and run `cargo update -p tessaly`.
3. Build and fix what the compiler reports. Enums and structs that will
   grow are `#[non_exhaustive]`, so a `match` on them already has a `_` arm
   and new variants do not break it.
4. If the release changed the cooked format, cook your models again.
5. Rebuild scripts only if you want the functions of a newer interface.
   Old scripts keep running.

## From 0.1 to 1.0

Version 1.0 makes the API consistent once, so that it can stay stable
afterwards. If your code was written for 0.1, these are the changes to make.

### Errors

Each crate has one error type, `Error`, and a `Result<T>` alias. The old
names were deprecated aliases until 1.0: replace them.

| 0.1 | 1.0 |
|---|---|
| `tessaly_assets::AssetError` | `tessaly::assets::Error` |
| `tessaly_audio::DecodeError` | `tessaly::audio::Error` |
| `tessaly_core::watch::WatchError` | `tessaly::core::Error` |
| `HierarchyError`, `ReflectError`, `SceneError` (ECS) | `tessaly::ecs::Error` |
| `tessaly_physics::PhysicsError` | `tessaly::physics::Error` |
| `tessaly_script::ScriptError` | `tessaly::script::Error` |
| `tessaly_ui::FontError` | `tessaly::ui::Error` |

Some variants moved with them:

- `NoSuchEntity` is `ecs::Error::NoSuchEntity`.
- `HierarchyError::Cycle` is `ecs::Error::HierarchyCycle`.
- `SceneError::Parse` is `ecs::Error::SceneParse { message, line, column }`.
- `SceneError::Write` is `ecs::Error::SceneWrite`.
- An old cooked file is `assets::Error::CookedVersion`.

Functions that returned `String` errors return the crate's error:
`Audio::load` returns `Result<Sound>`, and `Audio::errors` and
`ScriptHost::errors` return `(path, &Error)` pairs.

`tessaly::Error` wraps every crate's error, so a game can use `?` across
crates in one function:

```rust
use tessaly::prelude::*;

fn start() -> tessaly::Result<World> {
    let mut world = World::new();
    world.insert_resource(Physics::new(Default::default())?); // physics::Error
    world.load_scene(&tessaly::scene_registry(), "(entities: [])")?; // ecs::Error
    Ok(world)
}

fn main() {
    assert!(start().is_ok());
}
```

### Growing types

Structs that will gain fields and enums that will gain variants are
`#[non_exhaustive]`.

**Structs.** Build them with their constructors, or start from `Default`
and set fields:

```rust
use tessaly::physics::PhysicsSettings;
use tessaly::rhi::{BufferDesc, BufferUsage, Format, MemoryLocation, TextureDesc, TextureUsage};

fn main() {
    // 0.1: PhysicsSettings { gravity, fixed_timestep, .. } as a literal.
    let mut settings = PhysicsSettings::default();
    settings.fixed_timestep = 1.0 / 120.0;

    // 0.1: TextureDesc { width, height, .. } as a literal.
    let texture = TextureDesc::new_2d(256, 256, Format::Rgba8Srgb, TextureUsage::SAMPLED)
        .with_mip_levels(9);
    let buffer = BufferDesc::new(1024, BufferUsage::STORAGE, MemoryLocation::GpuOnly);
    assert_eq!((texture.mip_levels, buffer.size), (9, 1024));
}
```

This applies to `PhysicsSettings`, `ShadowSettings`, `CompileOptions`
(shaders), and to the RHI's descriptors. The RHI's descriptors are
`BufferDesc`, `TextureDesc`, `SamplerDesc`, `ComputePipelineDesc`,
`GraphicsPipelineDesc`, `ColorTarget`, `DepthState`, `ColorAttachment`,
`DepthAttachment`, `RenderingDesc` and `DeviceInfo`. Their fields stay
public.

**Enums.** A `match` needs a `_` arm for `TextureFormat`,
`AnimatedProperty`, `Collider`, `CookTarget`, `PathStep`, the shader
`Stage`, `UiKey`, `Anchor`, `AddressMode`, `VertexFormat`,
`PrimitiveTopology` and `BlendMode`:

```rust
use tessaly::physics::Collider;

fn describe(collider: &Collider) -> &'static str {
    match collider {
        Collider::Box { .. } => "box",
        Collider::Sphere { .. } => "sphere",
        // New shapes in later releases land here.
        _ => "another shape",
    }
}

fn main() {
    assert_eq!(describe(&Collider::sphere(1.0)), "sphere");
}
```

### Renamed items

| 0.1 | 1.0 |
|---|---|
| `RigidBody::dynamic().as_sensor()` | `RigidBody::dynamic().with_sensor(true)` |
| `Sound::duration()` | `Sound::duration_secs()` |
| `tessaly::vulkan`, `tessaly::d3d12`, `tessaly::metal` | the same, with the `unstable` feature |

### Other changes

- **Queries.** Mutable queries yield `Mut<T>` instead of `&mut T`, to
  detect changes. Code that uses the value through `*` or method calls
  keeps working. Write `mut x` in patterns that change it.
- **Scripts.** The WIT package is `tessaly:script@1.0.0`; it was
  `tessaly:engine@0.1.0`. Rebuild your scripts against the new
  `tessaly.wit`. In Rust scripts, the generated modules are
  `tessaly::script::*` instead of `tessaly::engine::*`.
- **Cooked scenes** are format version 4, which adds animations and
  skins. Cook `.tscene` files from 0.1 again.
- **Shaders.** `ShaderCode` holds a `ShaderModule` (SPIR-V, DXIL and Metal
  source) and an entry point: `ShaderCode::new(ShaderModule::spirv(spv),
  "main")`. Embed compiled shaders with `render::include_shader!`. Shaders
  write `NONUNIFORM(i)` instead of `NonUniformResourceIndex(i)`.
- **Fonts.** `Font::from_bytes` takes `impl Into<Vec<u8>>`.
- **Your own RHI backends** must implement `CommandList::set_scissor`.
- **Building** needs CMake 3.20 and a C++17 compiler for Jolt Physics, and,
  on Linux, ALSA's development files.

The [changelog](../../CHANGELOG.md) lists every change since 0.1, and the
new features too.
