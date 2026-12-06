# Roadmap

Milestones are ordered, not dated. Tessaly is developed by a small team, and an
honest roadmap says what comes next, not when. A milestone is done when its
exit criteria pass in CI.

## M0: Foundations

- Cargo workspace with one crate per subsystem, shared lints and toolchain.
- Architecture decision records for every foundational choice.
- Licenses, contribution guide (DCO), governance, security policy, code of conduct.
- CI: formatting, clippy, tests, docs, `cargo deny`, DCO check, secret scan.
- `clear_screen`: a Vulkan 1.3 window cleared with dynamic rendering.

**Exit:** CI green on Windows, Linux and macOS; `clear_screen` runs without
validation errors on Windows and Linux.

Status: done. CI is green on all three systems, and `clear_screen` runs
without validation errors on Windows (NVIDIA) and on Linux (Lavapipe, in the
GPU CI job added in M1).

## M1: RHI and the first triangle

Status: the RHI, the Vulkan backend, Slang compilation, the render graph, both
examples and the Lavapipe image tests exist (see
[RFC 0001](rfcs/0001-rhi-and-render-graph.md)). The examples run on Android
as one app (`android_app`), tested on the x86_64 emulator with host-GPU Vulkan,
including rotation and going to the background and back. Still open: a run on
an arm64 phone.

- `tessaly_rhi`: backend-neutral traits for devices, queues, buffers, textures,
  pipelines, command recording and synchronization.
- `tessaly_rhi_vulkan`: the Vulkan implementation, with `gpu-allocator`,
  descriptor indexing for bindless resources, timeline semaphores and
  synchronization2.
- `tessaly_shader`: Slang compilation to SPIR-V with reflection and a cache.
- `tessaly_render`: a first render graph with automatic barriers and transient
  resources.
- Examples: triangle, then an indexed and textured mesh.
- Android: build and run the examples on a device (`android-activity`).
- CI: image-comparison tests on a software Vulkan driver (Lavapipe), and an
  Android build.

## M2: Vertical slice, the first public release (v0.1)

Status: done. v0.1 was never published; 1.0.0 is the first release and
includes it. `tessaly_jobs`, the minimal
`tessaly_ecs` (see [RFC 0002](rfcs/0002-jobs-and-minimal-ecs.md)) and
`tessaly_math` drive the `cube_field` example. `tessaly_assets` imports glTF
and cooks it into a binary scene format (see
[RFC 0003](rfcs/0003-asset-import-and-cooked-scenes.md)). `tessaly_render`
draws cooked scenes with physically based shading, a sun with cascaded shadow
maps, clustered point and spot lights (Clustered Forward+), sky light, and
tone mapping. Cooked textures are KTX2, compressed on the GPU by `tessaly_cook`
(BC for desktop, ASTC for mobile). An FPS camera walks through the atrium, a
test scene built in code, on Windows, Linux and Android. Each render pass is
timed on the GPU, and Tracy profiling is available behind a feature
([PROFILING.md](PROFILING.md)). Benchmarks run on every pull request and
annotate regressions, and Miri checks the job system. Sponza is the standard scene; it is downloaded, not
checked in, because its license does not allow redistributing it
([CONTRIBUTING.md](../CONTRIBUTING.md)). The
[development log](DEVLOG.md) lists what changed.

- Minimal ECS and job system, enough to drive a scene.
- `tessaly_assets`: glTF import and a cooker to a binary runtime format
  (KTX2 textures with BCn/ASTC).
- Physically based shading, Clustered Forward+ lighting, cascaded shadow maps,
  tone mapping.
- An FPS camera walking through a standard test scene (Sponza or Bistro) on
  Windows, Linux and Android from one codebase.
- Benchmarks with regression alerts. Tracy profiling.

## M3: The world

Status: done. The full ECS of [RFC 0004](rfcs/0004-full-ecs.md) is
done: change detection, query filters, events, schedules that run systems in
parallel when their declared access allows, deferred commands, parent and
child hierarchies with transform propagation, and RON text scenes with stable
entity IDs. Physics with Jolt ([RFC 0005](rfcs/0005-physics.md)) is done:
rigid bodies, colliders, collision events and ray casts, kept in step with
the ECS and run on the job system. Hot-reload
([RFC 0006](rfcs/0006-hot-reload.md)) recompiles shaders and reloads scenes
in a running application; the `viewer` example shows it.

- Full ECS: parallel schedules, events, hierarchies, change detection,
  serialization with stable entity IDs (designed for networking later).
- `tessaly_physics`: Jolt Physics behind a Rust interface.
- Scenes as text (RON) for clean diffs in version control.
- Hot-reload for assets and shaders.

## M4: Editor alpha (done)

Status: done, following [RFC 0007](rfcs/0007-editor.md). The engine draws
egui interfaces (`EguiRenderer`, feature `egui`), registered components can
be read and edited generically (`tessaly_ecs::reflect`), and `apps/editor`
edits scenes: viewport, hierarchy, inspector, asset list, undo and redo,
and play-in-editor. Transform handles in the viewport (move, rotate and
scale, on axes and planes, in world or local space, with snapping) and
multiple selection followed after M5. Not yet: checking the mouse and
keyboard controls by hand.

- Editor built with egui on top of the engine: viewport, scene hierarchy,
  inspector driven by component reflection, asset browser, undo/redo,
  play-in-editor.
- Transform handles and multiple selection: Ctrl/Shift-click and box
  selection, handles that move a selection around its middle, one undo step
  per drag.

## M5: Gameplay (done)

Status: done. Scripting is done ([RFC 0008](rfcs/0008-scripting.md)):
WebAssembly components with a WIT API, run by wasmtime, in games and in the
editor's Play mode. Audio is done ([RFC 0009](rfcs/0009-audio.md)): a
real-time mixer, WAV and Ogg Vorbis, and 3D sound for entities. Animation
of nodes is done ([RFC 0010](rfcs/0010-animation.md)): glTF animations are
imported, cooked and played with crossfades. Skinning is done
([RFC 0011](rfcs/0011-skinning.md)): meshes bend with animated skeletons,
skinned on the GPU. In-game UI is done ([RFC 0012](rfcs/0012-ui.md)):
bidirectional text shaped with harfrust, and widgets that mirror for
right-to-left languages.

- `tessaly_script`: WebAssembly scripting with wasmtime and a WIT-defined API.
- `tessaly_audio`: mixer and spatial audio.
- `tessaly_anim`: animation players and crossfades, skinning (done); blend
  trees and animation state machines after 1.0.
- `tessaly_ui`: in-game UI with bidirectional text (right-to-left languages)
  (done).

## M6: Platforms and 1.0 (done)

Status: done, with the exceptions below. The repository is at version
1.0.0, ready to release: the deprecated names are gone, the format
fixtures of 1.0.0 are written, and the release workflow builds and drafts
the downloads. Tagging and publishing are the project lead's steps
([RELEASING.md](RELEASING.md)). The project lead accepted the M6 RFCs on
2026-12-04.

- Direct3D 12 is a second backend on Windows
  ([RFC 0013](rfcs/0013-d3d12-backend.md)), and `AnyDevice` picks the
  graphics API at run time. Vulkan stays the default there.
- Metal renders on macOS and iOS ([RFC 0014](rfcs/0014-metal-macos-ios.md)):
  shaders in Metal Shading Language, a Metal backend and an iOS app
  bundle. iOS builds with a patched copy of `oxijolt-sys`, the physics
  binding, which has no iOS targets (`tools/ios/oxijolt-sys.sh`, until
  the binding supports iOS); CI builds the app and runs the physics tests
  in the simulator. **Not done:** the Metal backend has been built and
  linted in CI but not yet run on a Mac or an iPhone (GitHub's macOS
  runners and the iOS simulator lack Metal 3 or argument buffers tier 2).
- Performance: the Direct3D 12 scene pass, which took up to 2.5 times as
  long as Vulkan's, is now about 4% to 6% faster than Vulkan's in the
  test scenes and in Sponza (Sponza at 1600x900 on an RTX 4070 SUPER:
  0.137 ms against 0.145 ms). Both backends' scene passes are also 38% to
  48% faster than before: the PBR shader no longer copies every shadow
  cascade to local memory for each pixel, and Direct3D 12 reads per-draw
  data through constant buffer views. Whether Direct3D 12 becomes the
  default on Windows is RFC 0013's open question.
- The public API follows [RFC 0015](rfcs/0015-api-stabilization.md): one
  error type per crate and `tessaly::Error`, a prelude, `#[non_exhaustive]` types that
  will grow, the API guidelines' names, an `unstable` feature for what
  stays outside the promise, the script interface `tessaly:script@1.0.0`,
  and format fixtures that later releases must load. The documentation is
  complete: every public item, an example on every crate's front page, and
  [the guide](guide/README.md).
- Beacons, the demo game ([RFC 0016](rfcs/0016-demo-game.md)), is made
  with the public API only. CI plays it through from recorded input on
  Windows, Linux and macOS, and its Android build with touch controls ran
  on the emulator.
- Games made in the editor ship without it: `tessaly_runtime` creates
  projects, plays them as Play mode does, and packages them as a folder
  with the game's executable and its files, for Windows, Linux and macOS
  ([the guide](guide/11-platforms.md#projects-games-made-in-the-editor)).
  `tessaly_platform` holds the project manifest and finds a packaged
  game's files. Packaging for Android and iOS stays with their own tools.

The milestone's goals:

- D3D12 and Metal backends; macOS and iOS.
- Performance work across the engine.
- Stable public API under semantic versioning, complete documentation and a
  small demo game.

## After 1.0

- Multiplayer networking (replication, prediction, rollback).
- Visibility-buffer rendering with meshlets and mesh shaders.
- Ray-traced global illumination.
- Console support as separately distributed platform plugins (console SDKs
  cannot be open source).
