# Changelog

Notable changes to Tessaly, by release. The [development log](docs/DEVLOG.md)
has the details of each pull request. Tessaly follows
[Semantic Versioning](https://semver.org/); before 1.0, minor versions may
break the API.

## Unreleased

### Downloads

- A release has eight files: the editor, the runtime and the cooker in one
  download for each platform, Beacons for each platform and for Android,
  and the checksums. The programs no longer have archives of their own,
  and the package-manager templates install the editor from the combined
  download. 1.0.0 and 1.0.1 lose those archives too; their combined
  downloads have the same programs.
- The Windows programs carry their product name (Tessaly), a description
  and their version in their file properties.
- A [code signing policy](docs/CODE_SIGNING.md) says how the Windows
  programs will be signed, through the SignPath Foundation. They are not
  signed yet.

### Documentation

- A [privacy notice](PRIVACY.md), in English and Hebrew, says what the
  programs and the website store and send, and which permissions they ask
  for.
- The README and the website say that Tessaly is built with the help of AI
  and reviewed by the developer. They no longer say that it renders with
  Metal on macOS: that backend is built in CI but has not run on a Mac.

## 1.0.1 (2026-12-08)

A patch release: one download to start with, a security update of a
dependency in the programs, and a fix to a README. The API is the same as
1.0.0's.

### Downloads

- Each release has `tessaly-<version>-<platform>`, the editor, the runtime
  and the cooker in one folder with a README that shows how to make a game,
  as the download to start with (`packaging/bundle.sh`). The 1.0.0 release
  has them too.
- The runtime's README packages a game with `--out`, which `package` needs.

### Security

- The programs are built with `serde_json` 1.0.157, which fixes
  RUSTSEC-2026-0649 and RUSTSEC-2026-0650. The crates already allowed it:
  projects that use them get it with `cargo update -p serde_json`.

### Compatibility

- CI now compares the public API of every crate with its last release on
  crates.io and fails on a breaking change, so every 1.x release can be
  taken with `cargo update` (RFC 0015).

## 1.0.0 (2026-12-07)

The first published release, with milestones M0 to M6. This section
lists what changed after 0.1.0, the vertical slice of milestones M0 to
M2, which was never published (its section is at the end of
`CHANGELOG.md`): M3, the world, M4, the editor alpha, M5, gameplay, the
polish rounds, and M6, platforms and 1.0.

Upgrading from a 0.1 build of the repository: see the migration guide,
[docs/guide/13-upgrading.md](https://github.com/solvaris-studio/tessaly/blob/main/docs/guide/13-upgrading.md#from-01-to-10).

### Projects and the runtime

- `tessaly_runtime` runs, packages and creates projects, the games made
  in the editor: `run <project>` plays one as the editor's Play mode does,
  `package <project> --out <folder>` writes a folder with the game's
  executable and its files, and `new <folder> --template 3d-starter`
  starts a project that the editor and `run` open.
- `tessaly.toml`, the project manifest: name, version, start scene and
  window. A folder without one is still a project.
- `tessaly::platform` (`tessaly_platform`, until now a placeholder):
  `Manifest`, `Project` and `packaged_project_dir`, and
  `tessaly::Error::Platform`.
- `tessaly::play::ScenePlayer`: a saved scene played with physics,
  scripts, animation and audio, as the runtime does.
- Cameras and lights on entities, saved in scenes as `tessaly::Camera`
  and `tessaly::Light`: `render::view::SceneCamera`, `SceneLight`,
  `scene_camera` and `scene_lighting`.

### Documentation

- The guide, `docs/guide`: thirteen chapters from getting started to
  packaging for each platform, profiling and upgrading. Its Rust examples
  run as doc tests of the `tessaly` crate (RFC 0015).
- `cargo run -p tessaly --example first_game`: the guide's first game, a
  ball rolled into crates, in one file.

### API

- `tessaly::Error`, which every crate's error converts into, and
  `tessaly::prelude` (RFC 0015).
- Scene and cooked files of each release are kept as test fixtures: later
  releases must load them, or refuse an old cooked file by its version.
- `tessaly::scene_registry()`, a scene registry with the components of
  every engine crate, and `Physics::cast_ray_excluding`.
- `Audio::volume` and `Audio::set_volume`: an overall volume.

### Demo

- Beacons, a small game made with the public API (RFC 0016), begins in
  `apps/demo`: the island, the robot, crates and the follow camera.
- The beacons light up through a WebAssembly script, with a light, a
  chime and a rising bridge; wind blows.
- Menus, a HUD and settings in English, Hebrew and Arabic.
- `--replay` and `--record`: recorded input played back as a test; CI
  plays the whole game.
- The robot is a skinned rig that idles and walks.
- Beacons runs on Android: `cargo apk run -p tessaly_demo --example android_app`.
- Touch controls: a stick, camera dragging, and jump, action and pause
  buttons, drawn once the screen is touched.

### Platforms

- Shaders are compiled for Direct3D 12 as well: `tessaly-shaderc build`
  writes DXIL next to the SPIR-V (RFC 0013).
- A Direct3D 12 backend, `tessaly_rhi_d3d12` (RFC 0013), and
  `tessaly::gpu::AnyDevice`, which picks Vulkan or Direct3D 12 at run time.
  The examples take `--backend`, and `TESSALY_BACKEND` selects the backend
  for the examples and image tests.
- Shaders are also written as Metal Shading Language source,
  `shaders/msl/*.metal`, for the coming Metal backend (RFC 0014).
  `tessaly-shaderc build --no-msl` skips them. Shaders now write
  `NONUNIFORM(i)` instead of `NonUniformResourceIndex(i)`.
- A Metal backend, `tessaly_rhi_metal` (RFC 0014), for macOS and iOS.
  `AnyDevice` picks it by default on Apple platforms; `--backend metal` and
  `TESSALY_BACKEND=metal` select it.
- iOS: the `ios_app` example and `tools/ios/bundle.sh`, which builds it into
  an app bundle for the simulator or, with your own signing identity, for
  devices. Scripts run in wasmtime's Pulley interpreter on iOS.
- iOS builds include physics: `tools/ios/oxijolt-sys.sh` patches a copy of
  `oxijolt-sys` 1.6, which has no iOS targets, and `bundle.sh` builds with
  it. CI builds the app for the simulator and runs the physics tests there.

  The examples and the editor take `--backend`, and `TESSALY_BACKEND`
  selects the backend for the examples, the editor and the image tests.

### Distribution

- Release downloads: a tag `v*` builds the editor, Beacons, the cooker and
  the runtime for Windows, Linux and macOS, and Beacons for Android, with
  checksums, build provenance and third-party license notices, into a draft
  GitHub release (`.github/workflows/release.yml`, `packaging/`).
- A website: a landing page (`site/`) and the guide as a book, built with
  mdBook (`book.toml`), deployed to GitHub Pages
  (`.github/workflows/pages.yml`).
- Templates for winget, Scoop, Homebrew and the AUR, issue forms, and
  crates.io metadata (keywords, categories, documentation and homepage)
  for every crate.

### World

- The full ECS of RFC 0004: change detection (`Mut<T>`, `Added`,
  `Changed`), query filters (`With`, `Without`), double-buffered events,
  schedules that run systems in parallel when their declared access allows,
  deferred commands, parent and child hierarchies with `GlobalTransform`
  propagation, and RON text scenes with stable entity IDs.
- `tessaly_physics` (RFC 0005): Jolt Physics 5.6 behind a Rust interface.
  `RigidBody`, `Collider` and `Velocity` components, `step_physics` with
  fixed steps on the engine's job system, collision events, ray casts and
  impulses. Deterministic on any number of threads.
- `tessaly_ecs::reflect`: a `Value` tree that any serde type converts to
  and from, keeping struct and variant names. `SceneRegistry` reads,
  writes, adds and removes components by name through it.
- A `Name` component, saved as `tessaly::Name`. `RigidBody` and `Collider`
  implement `Default`.

### Tools

- Hot-reload (RFC 0006, feature `hot-reload`): `tessaly_core::watch::FileWatcher`,
  `tessaly_shader::ShaderReloader`, and `SceneRenderer::reload_shader`,
  which swaps in recompiled shaders and keeps the old ones if anything
  fails. `SceneShaders` and `SceneRenderer::with_shaders` start a renderer
  from other shaders.
- A `viewer` example shows a glTF or `.tscene` file and, with `--watch`,
  reloads it and the renderer's shaders as they change.
- The editor alpha (RFC 0007, `apps/editor`): a viewport with orbit and fly
  controls and click selection, a hierarchy with drag-and-drop parenting,
  an inspector that edits any registered component, an asset list, undo and
  redo, `.scene.ron` files, and Play, which runs physics on a copy of the
  scene. `--screenshot` draws it offscreen into a PNG. A demo project is in
  `apps/editor/demo`.
- Editor: transform handles in the viewport that move (W), rotate (E) and
  scale (R) the selection along an axis, in a plane or freely, in world or
  local axes (X), snapping with Ctrl or the Snap button; Esc cancels a drag.
  Multiple selection with Ctrl- and Shift-click, box selection and Ctrl+A;
  the handles, Duplicate and Delete act on the whole selection, and each
  drag is one undo step. `--select`, `--translate`, `--rotate`, `--scale`
  and `--save` script an edit and check its undo and redo without a window.
- `tessaly_render::model`: a `Model` component (`tessaly::Model`) that
  names a glTF file, a cooked scene or a built-in shape, and `Models`,
  which loads them for the entities that use them, with bounds and picking.
- `SceneRenderer::add_scenes_to_graph` draws several scenes in one frame.

### Gameplay

- `tessaly_script` (RFC 0008): game logic as WebAssembly components run by
  wasmtime, against the WIT API in `crates/tessaly_script/wit`. A `Script`
  component (`tessaly::Script`) names a `.wasm` file; its `start`, `update`
  and `on-collision` exports run each frame, and its imports read and change
  entities, components (as RON), physics and input by stable ID. Scripts
  have no WASI access, run deterministically, are stopped by fuel when they
  loop, and are disabled alone when they trap. Example scripts and their
  compiled components are in `crates/tessaly_script/scripts`.
- The editor runs scripts in Play, reloads them when their file changes,
  and adds a `.wasm` from the asset list to the selected entity. In the
  demo the lamp spins and the ball bounces.
- `SceneRegistry::get_ron` and `set_ron` read and write a component as RON
  text.
- The `tessaly` crate re-exports scripting with the `script` feature.
- `tessaly_audio` (RFC 0009): a mixer that runs on the audio device's
  thread without locks or allocations, WAV and Ogg Vorbis decoding, and
  3D sound: `AudioSource` (`tessaly::AudioSource`) plays a file from an
  entity, `AudioListener` hears, and `update_audio` keeps voices in step
  with distance attenuation and equal-power panning. Without a device,
  sounds play silently. The editor plays sound in Play, hearing from its
  camera; the demo's lamp hums.
- Animation (RFC 0010): glTF animations of node translation, rotation and
  scale are imported into `SceneData::animations` with step, linear and
  cubic-spline keys. `tessaly_anim` samples them, and an `AnimationPlayer`
  component (`tessaly::AnimationPlayer`) plays one on a model entity, with
  speed, looping and crossfades; `advance_animations` moves the players and
  `Models` draws each animated entity in its pose. The `tessaly` crate
  re-exports it as `anim`. The editor plays animations in Play; the demo
  has a windmill.
- Skinning (RFC 0011): glTF skins and vertex joints and weights are
  imported and cooked, `tessaly_anim::skin_matrices` poses them, and a
  compute pass skins `GpuScene::skinned` instances on the GPU before the
  shadow and scene passes draw them. `Models` animates skinned models.
- `tessaly_ui` (RFC 0012): in-game UI. Text is laid out with the Unicode
  bidirectional algorithm, shaped with harfrust and wrapped by the Unicode
  line breaking algorithm, with font fallback; glyphs go into an atlas;
  areas, rows, labels, buttons, text fields and progress bars build one mesh per frame, mirrored for
  right-to-left UIs. `tessaly_render::UiRenderer` draws it. The built-in
  font is Hack. The `tessaly` crate re-exports it as `ui`.

### Rendering

- Fixed: two skinned meshes drawn one after the other used the first
  one's index buffer, which drew the wrong triangles or read past it.
- Sponza is the standard test scene. It is downloaded into the ignored
  `assets/` directory; CONTRIBUTING.md has the commands. It cooks in five
  seconds and draws in 0.5 ms on a desktop GPU.
- `tessaly_ui`: `Ui::text_edit` is a one-line text field with keyboard
  focus, fed by `Ui::text` and `Ui::key`. Words wider than a line are
  split. `Fonts::with_system_fallbacks` adds the operating system's fonts
  for Hebrew, Arabic and other scripts after the built-in one.
  `PlacedGlyph` has `advance` and `rtl`; `Style` has `field` and
  `field_focused`.
- Skinned normals stay correct when a joint scales non-uniformly: the
  skinning pass transforms them with the inverse transpose of the blended
  matrix, as the PBR shader does for model matrices.
- Every render example takes `--screenshot out.png`, which draws offscreen
  and saves an image. The viewer takes `--eye x,y,z` and `--look-at x,y,z`.
- `EguiRenderer` (feature `egui`) draws egui user interfaces with the
  render graph, including render-graph textures shown as egui images.
- `CommandList::set_scissor` clips draws to a rectangle.

### API consistency

- Every public type implements `Debug`, among them `Audio`, `ScriptHost`,
  `Ui`, `GlyphAtlas`, `RenderGraph`, `SceneRenderer`, `GpuScene`,
  `VulkanDevice` and `HandlePool`. The workspace lints keep it so.
- Builder methods that return `Self` are `#[must_use]`, such as
  `RigidBody::with_friction` and `System::reads`, as `Transform` and
  `AudioSource` already were.
- `Audio::has_device` takes `&self`.

### Fixes

- Apps that use physics load on Android: `tessaly_physics` links the
  NDK's C++ standard library, which `oxijolt-sys` names only on Linux and
  Apple platforms.

- The scene pass on Direct3D 12 is about twice as fast on Sponza: shaders
  no longer mark uniform bindless indices as non-uniform, and DXIL is
  built with `-O3`.
- The scene pass is about 38% faster on Vulkan and 48% faster on
  Direct3D 12 in Sponza, and Direct3D 12 is no longer slower there: the
  PBR shader no longer copies every shadow cascade's matrix for each
  pixel, and on Direct3D 12 it reads per-draw data through constant
  buffer views.
- `tessaly_script` needs wasmtime 51.0.1, for eleven security advisories
  against 51.0.0 (RUSTSEC-2026-0633 to -0643).
- `HandlePool::drain` keeps its slots with new generations, so handles
  from before it no longer resolve to values inserted afterwards.
- `tessaly_anim::apply` skips animation channels without keyframes instead
  of panicking.
- A `tessaly_ui::Font` keeps its file in memory once instead of twice.

### Breaking changes

- `tessaly_rhi`'s descriptors are `#[non_exhaustive]`, so later fields
  are not breaking changes (RFC 0015). Build them with constructors:
  `BufferDesc::new`, `TextureDesc::new_2d` and `with_mip_levels`,
  `SamplerDesc::new`, `ComputePipelineDesc::new`,
  `GraphicsPipelineDesc::new` and its `with_*` methods, `ColorTarget::new`,
  `DepthState::new`, `ColorAttachment::new`, `DepthAttachment::new`,
  `RenderingDesc::new` and `DeviceInfo::new`. Their fields stay public.
- `PhysicsSettings`, `ShadowSettings`, `CompileOptions`, Vulkan's
  `ContextDesc` and the `DeviceDesc` of Direct3D 12 and Metal are
  `#[non_exhaustive]`: start from `Default` (or `ContextDesc::new`, which
  is new) and set fields.
- Enums that will gain variants are `#[non_exhaustive]`; a `match` on them
  needs a `_` arm: `TextureFormat`, `AnimatedProperty`, `Collider`,
  `CookTarget`, `PathStep`, `tessaly_shader::Stage`, `UiKey`, `Anchor`, and
  in `tessaly_rhi` `AddressMode`, `VertexFormat`, `PrimitiveTopology` and
  `BlendMode`.
- Names follow RFC 0015: `RigidBody::as_sensor()` is
  `with_sensor(true)`, and `Sound::duration` is `duration_secs`.
- The script interface is the WIT package `tessaly:script@1.0.0` (it was
  `tessaly:engine@0.1.0`), and scripts built against 1.x will run on every
  later 1.x. Rebuild scripts against the new WIT; in Rust guests, the
  generated modules are `tessaly::script::*` instead of
  `tessaly::engine::*`.

- The backend crates are re-exported from `tessaly` (as `vulkan`, `d3d12`
  and `metal`) only with the new `unstable` feature. They, the backend
  variants of `AnyDevice` and the render graph's pass API are outside the
  semver promise; the crate's front page lists them.
- Building on Linux needs ALSA's development files (`libasound2-dev`).
- Cooked scenes are format version 4, with animations and skins; cook
  older `.tscene` files again. `SceneData` has `animations` and `skins`,
  `MeshData` has `skin` and `NodeData` has `skin`.
- Mutable queries yield `Mut<T>` instead of `&mut T`.
- Building the engine needs CMake 3.20 and a C++17 compiler, for Jolt.
- RHI backends must implement `CommandList::set_scissor`.
- `Font::from_bytes` takes `impl Into<Vec<u8>>` instead of
  `impl Into<Arc<[u8]>>`, so a `Vec<u8>` is kept without a copy.
- `ShaderCode` holds a `ShaderModule` (SPIR-V, DXIL and MSL) and an entry
  point instead of bytes: write `ShaderCode::new(ShaderModule::spirv(spv),
  "main")`, or embed compiled shaders with `include_shader!`.
  `manifest::build` takes the targets to write.
- Each crate has one error type named `Error`, `#[non_exhaustive]`, with a
  `Result<T>` alias (RFC 0015). The old names, kept as deprecated aliases
  during development, are removed in 1.0: `AssetError`, `DecodeError`
  (audio), `WatchError`, `HierarchyError`, `ReflectError`, `SceneError`,
  `PhysicsError`, `ScriptError` and `FontError`. Variants changed with them:
  - `tessaly_ecs`: `NoSuchEntity` is now `Error::NoSuchEntity`,
    `HierarchyError::Cycle` is `Error::HierarchyCycle`,
    `SceneError::Parse` is `Error::SceneParse { message, line, column }`
    and `SceneError::Write` is `Error::SceneWrite`.
  - `tessaly_assets`: `Error::Gltf` holds a boxed error instead of
    `gltf::Error`, and an old cooked file is `Error::CookedVersion`.
  - `tessaly_audio::Audio::load` returns `Result<Sound>` instead of
    `Result<Sound, String>`, and `Audio::errors` and `ScriptHost::errors`
    return the errors instead of strings.
  - `tessaly_shader::ShaderReloader::new` returns the shader crate's
    `Result`; watch failures are `Error::Watch`.
  - `tessaly_rhi_vulkan::Error` is `#[non_exhaustive]`.

### Known limitations

- Metal has been built and linted in CI but has not rendered on a real Mac,
  iPhone or iPad yet: GitHub's runners and the iOS simulator lack Metal 3
  or argument buffers tier 2. iOS builds and runs its physics tests in the
  simulator. Reports from Apple hardware are very welcome.
- Android has run on the x86_64 emulator only, not on an arm64 phone.
- Rendering has been checked on NVIDIA GPUs (and on Lavapipe and WARP in
  CI), not on AMD or Intel GPUs.
- iOS needs a patched copy of `oxijolt-sys`, the physics binding, until it
  supports iOS (`tools/ios/oxijolt-sys.sh`).
- The downloads are not code-signed: Windows SmartScreen and macOS
  Gatekeeper warn before the first start. The Windows programs need the
  Microsoft Visual C++ Redistributable.

## 0.1.0 (not published)

Never published; 1.0.0 includes it. The first vertical slice (milestone
M2): a renderer, an asset pipeline and a minimal world, on Windows, Linux
and Android.

### Rendering

- `tessaly_rhi`: a backend-neutral Render Hardware Interface with bindless
  resources, explicit resource accesses, frames, command lists and GPU pass
  timings. `tessaly_rhi_vulkan` implements it on Vulkan 1.3 (dynamic
  rendering, synchronization2, timeline semaphores, descriptor indexing).
- `tessaly_shader`: Slang compilation to SPIR-V with reflection and a cache.
- `tessaly_render`: a render graph with pass culling, automatic barriers and
  transient textures, and a scene renderer with physically based shading,
  normal mapping, a sun with cascaded shadow maps, clustered point and spot
  lights (Clustered Forward+), sky light and tone mapping.
- Texture compression on the GPU: BC1, BC3, BC4 and BC5 for desktop GPUs and
  ASTC 4x4 for mobile GPUs.
- `FpsCamera`, a first-person camera driven by device-independent input.

### Assets

- `tessaly_assets`: glTF import (meshes, materials, textures, node
  hierarchies), tangent and mip generation, a binary cooked scene format and
  KTX2 textures. Simple shapes built in code.
- `tessaly_cook`: cooks a glTF file into a scene for desktop or mobile GPUs.

### World

- `tessaly_jobs`: a work-stealing job system with priorities, scopes and
  parallel loops.
- `tessaly_ecs`: a minimal archetype ECS with queries, parallel iteration,
  resources and sequential schedules.
- `tessaly_math`: transforms, bounding boxes and frustums on top of `glam`.

### Tools and quality

- Tracy profiling behind the `tracy` feature, listening on localhost only.
- CI on Windows, Linux and macOS: formatting, clippy, tests, documentation,
  `cargo deny`, DCO and secret scanning; image-comparison tests on Lavapipe;
  an Android build; Miri for the job system; and benchmarks compared against
  the base branch on every pull request.

### Known limitations

- Vulkan only: no macOS or iOS rendering yet (MoltenVK and Metal come later).
- Tested on the Android x86_64 emulator; not yet on an arm64 phone.
- No physics, editor, audio, animation or scripting yet.
- The standard test scene (Sponza or Bistro) is not included; the atrium, a
  scene built in code, stands in for it.
