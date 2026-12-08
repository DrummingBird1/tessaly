# Development log

What changed in Tessaly, newest first. Each entry covers one merged pull
request or a group of related ones. The milestones are described in
[ROADMAP.md](ROADMAP.md); releases will also get a `CHANGELOG.md`.

## 2026-12-08: Web analytics without cookies, once there is a token

- The website build adds Cloudflare Web Analytics, which sets no cookies,
  to every page when the repository variable `CF_WEB_ANALYTICS_TOKEN`
  holds the site's token, and says so in the landing page's footer.
  Without the variable nothing changes. A token that is not 32 hex digits
  fails the build.
## 2026-12-08: Getting ready for code signing, and saying how Tessaly is made

- `docs/CODE_SIGNING.md` is the code signing policy the SignPath
  Foundation asks for: what is signed (the four Windows programs, built by
  the release workflow), the team roles, the privacy statement and how to
  remove the programs. The README, the website's footer and the release
  notes link to it. Nothing is signed yet; the application is the project
  lead's.
- The Windows programs get their file properties (product name, a
  description, the version) from one build script,
  `apps/build/windows_resource.rs`, with the `winresource` crate. SignPath
  requires them; Windows also shows them in Task Manager and the file's
  properties.
- The README and the website say in one line that Tessaly is built with
  the help of AI and reviewed by the developer. Their claims about Metal
  now match the platforms chapter of the guide: the Metal backend is built
  in CI and has not run on a Mac yet.

## 2026-12-08: Eight downloads a release

- A release no longer carries an archive for each program next to the
  bundle that already holds all three: the release workflow removes the
  editor, runtime and cooker archives once `bundle.sh` has combined them,
  so a release has the three bundles, Beacons for four platforms and
  `SHA256SUMS.txt`. The winget, Scoop, Homebrew and AUR templates install
  the editor from the bundle, and `fill-manifests.sh` takes its checksums.
  The **Trim a release** workflow, which replaces **Add bundles to a
  release** (both old releases have their bundles), removes the three
  archives from 1.0.0 and 1.0.1 and writes their checksums and Downloads
  notes again; the other files and their attestations are unchanged.

## 2026-12-08: Version 1.0.1, ready to release

- The workspace is at 1.0.1, a patch release with the bundles, the
  `serde_json` security update in the programs and the runtime README's
  fix; the changelog's section for it replaces "Unreleased". The iOS
  bundle's version is 1.0.1 (build 2).
- The format fixtures of 1.0.1 are written; they match 1.0.0's, as a
  patch release's should.
- The "API changes" job now compares every published crate with its last
  release on crates.io as a minor release and fails on a breaking change,
  the step RELEASING.md left for after 1.0.0 (RFC 0015).

## 2026-12-07: 1.0.0 released, and one download to start with

- 1.0.0 is released: the tag, the GitHub release with the downloads, and
  the 18 crates on crates.io. The Android signing secrets, set from
  PowerShell, carried a byte-order mark; the release workflow now keeps
  only the characters that belong in them, and dry runs that can read the
  secrets check that they open the key.
- Each release now has `tessaly-<version>-<platform>`, the editor, the
  runtime and the cooker in one folder with a README that shows how to
  make a game (`packaging/bundle.sh`), as the download to start with. The
  per-program archives stay. The bundles are made from those archives, so
  the **Add bundles to a release** workflow adds them to 1.0.0 with the
  programs that were already released.
- The runtime's README packaged a game without `--out`, which `package`
  needs. Packaging on Windows prefers PowerShell 7, whose zip files use `/`
  in their paths.

## 2026-12-06: Version 1.0.0, ready to release

- The workspace is at version 1.0.0, and the changelog's section for it
  replaces "Unreleased". 0.1.0 was never published, so 1.0.0 is the first
  release and the changelog says so; its date is written when the project
  lead tags it.
- The nine deprecated error aliases that RFC 0015 kept until 1.0 are
  removed (`AssetError`, `DecodeError`, `WatchError`, `HierarchyError`,
  `ReflectError`, `SceneError`, `PhysicsError`, `ScriptError` and
  `FontError`); the migration guide already named their replacements.
- The format fixtures of 1.0.0 are written to
  `crates/tessaly/tests/formats/1.0.0/`, so every later 1.x must load them.
- The guide depends on `tessaly = "1"` from crates.io instead of the
  repository, the README says where the downloads are, and `SECURITY.md`
  says which versions get fixes. The release notes no longer call the
  runtime unfinished.
- Not done here, because only the project lead does it: the tag, the
  crates.io upload, the GitHub release, the website and the package
  managers ([RELEASING.md](RELEASING.md)).

## 2026-12-06: Transform handles and multiple selection (M4, RFC 0007)

- The editor's two open M4 items. `transform-gizmo-egui` was the obvious
  crate, but its latest release needs egui 0.36 and the editor is on 0.38,
  so the handles are drawn with egui's painter over the viewport image, as
  the selection outline already was. No new dependency.
- `apps/editor/src/gizmo.rs` holds everything but the input: the handles'
  shapes on screen, which one the pointer is over, and the change a drag
  makes, from the pointer's ray when the drag started and the ray now. A
  drag always starts from the transforms captured when it began, so
  rounding errors do not pile up over a long drag and snapping is exact.
  Moving along an axis takes the point of the axis closest to the pointer's
  ray; planes, rings and the free handles intersect the ray with a plane
  through the pivot.
- Several entities move, turn and scale around the middle of their world
  positions. Only the selected entities without a selected ancestor are
  changed; their children follow. Scaling always uses the entity's own
  axes, as in other editors, because scaling a turned entity along the
  world's axes would shear it.
- A drag writes transforms straight into the world while it lasts and
  records one undo step when it ends, from the states captured at its
  start (`Change::between`). Esc puts everything back. Delete and
  Duplicate take the whole selection in one step, as do reparenting by
  dragging in the hierarchy and adding a script or sound.
- The selection keeps its order: the entity picked last is the primary
  one, which the inspector shows and whose axes the local handles follow.
  Showing the fields the selected entities share was left out: components
  are reflected values of any type, and merging them is a design of its
  own.
- Handles follow `Transform` up the parent chain instead of
  `GlobalTransform`, which is only propagated after the interface ran, so
  they stay on the entity in the frame it moved.
- A headless test drives a real drag through egui: pointer events on the X
  arrow's screen position move two entities by the same offset, in one undo
  step. `--select`, `--translate`, `--rotate`, `--scale` and `--save` script
  the same changes from the command line and check that undo and redo give
  back the scene text exactly; CI runs that and takes a screenshot with the
  handles showing.
- Not checked: dragging with a real mouse. The handles were looked at in
  screenshots, and the drag in the headless test.

## 2026-12-06: The runtime: projects run and ship without the editor

- `apps/runtime` printed "not implemented". It is now `tessaly_runtime`,
  with three commands. `run <project>` plays a project as the editor's
  Play mode does: physics, scripts, animation, audio and transforms in
  the same order, in a window or offscreen with `--screenshot`.
  `package <project> --out <folder>` checks that every scene loads and
  that the files they use are in the project, then writes the runtime,
  renamed after the game, with the project in `assets` next to it, and
  compares the number and size of the files that arrived with those
  sent. Started without arguments, the packaged executable plays its
  game. `new <folder> --template empty|3d-starter` writes a manifest and
  a start scene that the editor and `run` open.
- Projects get a manifest, `tessaly.toml`: name, version, start scene and
  window. A folder without one, such as `apps/editor/demo`, still plays.
- `tessaly_platform` was a placeholder that nothing depended on. ADR 0003
  puts platform-specific code there, so it was given content instead of
  removed: the manifest, opening a project folder with paths that cannot
  leave it, and finding a packaged game's files next to the executable or
  in a macOS bundle's resources. The facade re-exports it as
  `tessaly::platform`, and `tessaly::Error` gains `Platform`. Windowing
  and input stay with winit in the applications, so the crate builds for
  every target without choosing winit's Android backend.
- What Play mode does moved into the public API as
  `tessaly::play::ScenePlayer`, which the runtime uses; the editor keeps
  its own copy until it changes to it (its sources were left alone here).
- Scenes had no camera or lights: the editor draws through its orbit
  camera and the default daylight. `render::view` adds `SceneCamera` and
  `SceneLight`, saved as `tessaly::Camera` and `tessaly::Light` and
  registered with `Model`, so the editor opens and edits them; the
  runtime draws through the first camera, or the editor's starting view
  without one. Scenes have no UI, so the runtime draws none.
- Checked on Windows with Vulkan: `new` with the 3d-starter template,
  `run` on it for 300 frames, `package`, and the packaged executable for
  300 frames, all with no validation errors; `run` on the starter with
  `--backend d3d12`, and on `apps/editor/demo`, whose scripts ran. The
  editor opened the starter scene with its camera, sun, ground and crate.
  The runtime's tests create, package and run a project offscreen, and
  CI runs them on Lavapipe. Not checked: macOS and its app bundle, Linux
  outside CI, and packaged games on Android and iOS.

## 2026-12-06: Direct3D 12 catches up on Sponza (M6, RFC 0013)

- The scene pass was still about 12% slower on Direct3D 12 than on Vulkan
  in Sponza. The gap grew with the resolution and was in the opaque
  draws, so it was pixel shader work. Two causes, both in the shaders:
  - `sun_shadow` indexed `FrameData::cascades` and `cascade_texels` with
    the cascade chosen at run time. The compiler then copied all four
    matrices, 64 values, to local memory for every pixel, on both
    backends. The loop that picks the cascade is now unrolled, and
    `cascade_transform` reads only the chosen matrix from the buffer.
    In Sponza both backends got 35% to 38% faster, but the ratio stayed:
    0.144 ms on Vulkan against 0.170 ms on Direct3D 12.
  - The frame data and the material, which are the same for a whole
    draw, were read through the raw buffer views of `g_buffers`. NVIDIA's
    Direct3D 12 driver loads those for every pixel; its Vulkan driver
    reads them almost for free. A pixel shader that only loaded the
    material took 0.231 ms on Direct3D 12 against 0.055 ms on Vulkan.
    Each storage buffer now also gets a constant buffer view of its first
    64 KiB, in a fifth descriptor table (`g_uniform_buffers`, register
    space 5, DXIL only), and `frame_data` and `material` read through it
    when the data lies in that window, falling back to `g_buffers`
    otherwise. Buffers are rounded up to 256 bytes for those views. SPIR-V
    and Metal do not use them.
  - Data whose address differs between pixels stays on `g_buffers`: the
    lights, the clusters and the shadow cascade's matrix. Reading the
    matrix through the constant buffer view at the pixel's cascade was
    about 3% faster on Sponza, but lost the device on WARP within a few
    frames, with no message from the debug layer or GPU-based validation.
    Copying the matrix out of the frame data inside the unrolled loop
    instead made Direct3D 12 take 1.2 to 1.4 times as long as Vulkan.
- GPU time of the scene pass, release builds, RTX 4070 SUPER, headless
  1600x900 screenshot runs (median of frames 200 to 1500, then the median
  of 5 runs each; clocks vary by about 12% between runs, so the ratio is
  the median of the ratios within each run). These are not comparable
  with the previous entry's windowed numbers.

  | Scene | Vulkan before | Vulkan now | Direct3D 12 before | Direct3D 12 now | Direct3D 12 / Vulkan |
  |---|---|---|---|---|---|
  | Atrium | 0.256 ms | 0.160 ms | 0.254 ms | 0.149 ms | 0.94 to 0.94 |
  | `pbr` example | 0.170 ms | 0.098 ms | 0.156 ms | 0.094 ms | 0.92 to 0.96 |
  | Sponza | 0.234 ms | 0.145 ms | 0.263 ms | 0.137 ms | 1.12 to 0.94 |

  The shadow pass stayed the same on both (Sponza 0.168 and 0.166 ms)
  and served as a control for the clock speed.
- Tried without effect or worse: keeping the frame data in video memory
  (Sponza ratio 1.22); GPU upload heaps, which this machine lacks (no
  resizable BAR); an optimized depth clear value; loading the data as
  `float4` vectors (`Load4`), which made Direct3D 12 much slower (Sponza
  0.53 ms). Texture indices in push constants gained a little (Sponza
  0.170 to 0.161 ms) and are not needed with the constant buffer views.
- The Direct3D 12 images differ from those of the raw buffer path in 28
  of Sponza's pixels by more than 2%, from rounding.

## 2026-12-06: Release and distribution infrastructure

- `.github/workflows/release.yml`: a pushed tag `v*` builds release
  binaries of the editor, Beacons (with its assets and a launcher that
  passes `--assets`), the cooker and, once `apps/runtime` is no longer a
  placeholder, the runtime, for Windows x86_64, Linux x86_64 (built on
  Ubuntu 22.04 for an older glibc) and macOS arm64, and Beacons' APK for
  Android arm64. Each archive has a README, the licenses and the
  third-party notices that cargo-about writes. The workflow checks that the
  tag matches the workspace version, writes `SHA256SUMS.txt`, attests the
  build provenance and drafts the GitHub release with the changelog section
  as its notes. It never publishes crates or the release. Pull requests
  that change it or `packaging/` run it as a dry run.
- A website: `site/` is a one-page landing page in plain HTML and CSS
  (light and dark, no scripts, no tracking) with images rendered by the
  engine: the atrium, Beacons in English and in Hebrew, and the editor's
  sample project, all made by code in the repository. `book.toml` builds
  `docs/guide` into a book with mdBook; `docs/guide/SUMMARY.md` is its
  table of contents and a small preprocessor points links that leave the
  guide at GitHub. `.github/workflows/pages.yml` deploys both on release
  tags and on demand, and builds them on pull requests.
- `packaging/` has templates for winget, Scoop, Homebrew and the AUR and a
  script that fills them from a release's checksums. Issue forms replace
  the Markdown issue templates, questions go to Discussions, and the pull
  request template lists every check.
- `cargo package --workspace --locked` fails on `apps/demo`, which depends
  on `tessaly` by path alone; the applications are not published, so
  RELEASING.md now excludes them. The 18 library crates package and their
  packages build. Each crate gained `documentation`, `homepage`, `readme`,
  `keywords` and `categories` for crates.io and docs.rs.
- Checked on Windows: the packaged editor and Beacons run from their
  extracted archives (they took the website's screenshots), `mdbook build`
  and the landing page in a browser, and actionlint on both workflows.

## 2026-12-06: iOS builds with physics (M6, RFC 0014)

- `oxijolt-sys` 1.6 refuses every target it has not registered, and iOS
  is not registered, so nothing that depends on physics built for iOS.
  `tools/ios/oxijolt-sys.sh` copies the locked `oxijolt-sys` from Cargo's
  registry into `target/oxijolt-sys-ios/` and applies
  `tools/ios/oxijolt-sys-ios.patch`; `bundle.sh` builds with the copy as a
  path override (`--config paths=[...]`), which leaves `Cargo.lock`
  alone. Nothing of Jolt is vendored into this repository.
- The patch registers `aarch64-apple-ios` and `aarch64-apple-ios-sim` in
  the binding's `gnu` family: with bindgen 0.73.2 their bindings are
  byte-identical to `aarch64-apple-darwin`'s (checked with libclang 23.1
  on Windows). Clang does not accept Rust's `-sim` triple, so bindgen gets
  `aarch64-apple-ios-simulator`. The `cmake` crate sets the architecture
  for macOS but not for iOS, where joltc's cached `x86_64;arm64` would
  apply, so the patch sets the architecture, the SDK (`iphoneos` or
  `iphonesimulator`) and the deployment target. The patch's header is the
  issue and pull request text for the binding's authors, not submitted
  yet; once a release supports iOS, the script and the patch go away.
- CI requires the iOS build now, for the simulator and for devices, and
  runs `tessaly_physics`'s 17 tests in the simulator through
  `xcrun simctl spawn`; they pass. The app installs and launches in the
  simulator, but the simulator's GPU lacks Metal 3 or argument buffers
  tier 2, so it stops at creating the device and draws no frames. The step
  accepts that and fails on anything else.
- Still open: rendering with Metal on any Apple device, and the
  `AVAudioSession` category for the silent switch.

## 2026-12-05: M6 done

- The roadmap marks M6 done. What it could not finish is written there:
  iOS builds wait for `oxijolt-sys` to support iOS, and the Metal backend
  has not run on a Mac yet. Tagging and publishing 1.0 follow
  RELEASING.md and are the project lead's decision.
- The README's status now names the platforms and the guide.

## 2026-12-05: The guide (M6, RFC 0015)

- `docs/guide` is the guide that RFC 0015 asks for, in Markdown that reads
  on GitHub: getting started, a first game, the ECS, scenes and assets,
  rendering and materials, physics, scripting, audio, animation, UI and
  right-to-left text, each platform's build and packaging, profiling, and
  upgrading, with the migration guide from 0.1 that the changelog links.
- Chapter 2 walks through a new example, `crates/tessaly/examples/first_game.rs`:
  a ball rolled into crates, with built-in models, physics and the scene
  renderer, using only the `tessaly` crate. A test checks that the chapter
  quotes the example exactly, and that every link in the guide leads to a
  file.
- The other chapters' Rust examples run as doc tests of the `tessaly`
  crate, through `#[cfg(doctest)]` items that include the chapters. Those
  that need a GPU, a window or a sound card compile (`no_run`); the rest
  run, including their assertions on physics, events, change detection and
  crossfades. The script example, which is built for WebAssembly, was
  compiled separately for `wasm32-unknown-unknown`.
- Writing the guide found stale text in `RELEASING.md`, which called
  `tessaly_physics` a placeholder and listed half the crates in its publish
  order, and a missing release step: 1.0 removes the deprecated error
  aliases. Both are fixed. The README and CONTRIBUTING.md point to the
  guide.
- Checked: `first_game` runs 300 frames on Vulkan and on Direct3D 12 with no
  validation errors, and an offscreen run of it pushed a crate as intended.
  The offscreen rendering example of chapter 5 also ran on both. Not
  checked: the macOS, Android and iOS instructions of chapter 11 beyond
  what CI and the earlier Android work cover.

## 2026-12-05: Beacons on Android (M6, RFC 0016)

- `cargo apk run -p tessaly_demo --example android_app` packages the game
  as an Android app. The game's window code moved from `main.rs` to
  `app.rs`, which the desktop binary and the Android library both use;
  the Android example adds the entry point and copies the APK's assets to
  the app's storage on start, since the game reads them as files. The
  menus offer no Quit button there, and leaving the app pauses the game
  and drops the GPU objects until it returns.
- Found on the emulator: an app that uses physics failed to load on
  Android (`__cxa_pure_virtual` missing). `oxijolt-sys` links the C++
  standard library on Linux and Apple platforms only, so
  `tessaly_physics` gains a build script that names the NDK's static
  libc++ on Android.
- Checked on the x86_64 emulator (API 36, Vulkan through the host GPU):
  the title screen, Play by tap, walking with the stick, turning by
  dragging, the pause button, and going home and back. CI runs clippy on
  the demo for aarch64 Android. Not checked on a real phone.

 (M6, RFC 0015)

## 2026-12-05: Beacons' touch controls (M6, RFC 0016)

- `apps/demo/src/touch.rs`: a finger that goes down on the left half of
  the screen becomes a floating stick, one on the right half turns the
  camera as it drags, and round buttons at the bottom right jump and
  light beacons. A pause button at the top pauses when tapped and
  released on it. Several fingers work at once.
- The controls are drawn with the interface, from the atlas's white
  block, only once the screen has been touched, so desktops never see
  them. Out of the game, a finger works the menus like the mouse.
- Touch and keyboard input add up, so recordings and replays are
  unchanged. `--screenshot --screen touch` draws the controls with a
  thumb on the stick; unit tests cover the stick, looking and buttons.

## 2026-12-05: The script interface is `tessaly:script@1.0.0` (M6, RFC 0015)

- The WIT package was `tessaly:engine@0.1.0`; RFC 0015 names it
  `tessaly:script@1.0.0`. The interfaces are unchanged. The engine's test
  scripts and the demo's beacon script were rebuilt.
- `tests/interface/1.0.0/test_script.wasm` in `tessaly_script` keeps a
  script built against 1.0.0, and a test runs every folder there. Later
  releases that change the package add their own folder (RELEASING.md),
  so the promise that 1.x scripts run on later 1.x is tested.
- `*.wasm` files are binary in `.gitattributes`.
- The editor's demo project keeps copies of two of the test scripts,
  updated with them.
- Checked: the scripting tests and the demo's replay (5 of 5 beacons).

## 2026-12-05: The `unstable` feature (M6, RFC 0015)

- RFC 0015 left the exact list of unstable items to the audit. It is: the
  backend crates, the backend-specific variants of `AnyDevice` and
  `AnyCommandList`, and the render graph's pass API (`add_pass`,
  `PassBuilder`, `PassContext`). The editor's plugin points were the third
  candidate, but the editor is an application, which the promise does not
  cover anyway.
- `tessaly` re-exports `vulkan`, `d3d12` and `metal` only with the new
  `unstable` feature. Nothing in the workspace used them through the
  facade; games open devices through `AnyDevice`.
- The pass API stays available without the feature: games that draw
  through `SceneRenderer` still build a `RenderGraph`, and a custom pass is
  the documented way to add effects. Its docs and the facade's new
  "Stability" section say it may change in a minor release.
- CI runs clippy on `tessaly` with `unstable`.

## 2026-12-05: Direct3D 12 closes most of its gap (M6, RFC 0013)

- The forward scene pass was slower on Direct3D 12 than on Vulkan (on
  Sponza 0.79 ms against 0.32 ms). Two causes, both in the shaders:
  - Every bindless access was marked `NonUniformResourceIndex`, though
    every index comes from push constants and is the same for the whole
    draw. NVIDIA's Direct3D 12 driver then handles each index of a wave
    separately; its Vulkan driver did not care. The marker is now kept
    for indices that really vary within a draw, and none do yet.
    Sponza: 0.78 to 0.52 ms.
  - Slang's `-O2` reached DXC as a lower level than DXC's own default;
    DXIL is now built with `-O3`. Sponza: 0.52 to 0.37 ms. SPIR-V comes
    out the same at either level and stays at `-O2`.
- GPU time of the scene pass, release builds, RTX 4070 SUPER:

  | Scene | Vulkan | Direct3D 12 before | Direct3D 12 now |
  |---|---|---|---|
  | Atrium | 0.32 ms | 0.47 ms | 0.32 ms |
  | `pbr` example | 0.21 ms | 0.26 ms | 0.19 ms |
  | Sponza | 0.31-0.33 ms | 0.79 ms | 0.37 ms |

  Sponza is still about 15% slower, so by RFC 0013's rule
  `Backend::Auto` keeps choosing Vulkan. Tried without effect: setting
  root constants only for the bound pipeline's kind. Not tried: static
  descriptor data flags, since skinning writes buffers that later draws
  of the same command list read.
- The swapchain state mismatch that `pbr --backend d3d12` reported was
  not the engine's: the same build is clean on WARP, and the transitions
  follow the documented PRESENT to RENDER_TARGET pattern. It is the
  driver hook that CONTRIBUTING.md already describes.
- Checked: the image tests on Vulkan, on Direct3D 12 and on WARP; the
  examples on Vulkan and on WARP without validation errors; workspace
  clippy and tests.

 (M6, RFC 0015)

- The public items were checked against RFC 0015's fourth convention:
  `new` and `with_*` constructors, `try_*`, `as_`/`to_`/`into_`, and
  units in names that do not make them obvious.
- Two names changed. `RigidBody::as_sensor()` is a builder, so it is
  `with_sensor(bool)` like `with_friction` and the rest. `Sound::duration`
  is `duration_secs`, the RFC's own example.
- Kept: `get_mut` (as in the standard library), `SceneRegistry::get_value`
  and `get_ron`, which look a component up by name like `HashMap::get`
  and pair with `set_value`; `to_bits`, `to_matrix` and `to_wav`, which
  take a `Copy` value or produce a new one. Times in components and asset
  data are seconds everywhere and their docs say so (`Fade::time` now
  does); renaming those serialized fields would break saved scenes for no
  gain.

## 2026-12-05: Enums that will grow are non-exhaustive (M6, RFC 0015)

- The audit of public enums against RFC 0015's second convention. Those
  that will gain variants are `#[non_exhaustive]`: `TextureFormat` (more
  block formats), `AnimatedProperty` (morph weights), `Collider`
  (heightfields), `CookTarget`, `PathStep` (map keys), the shader `Stage`
  (mesh shaders), `UiKey` and `Anchor` (the middle edges), and in the RHI
  `AddressMode` (border), `VertexFormat`, `PrimitiveTopology` and
  `BlendMode`.
- Left open, because they are complete by definition or a new variant
  would change every user anyway: `AlphaMode` and `Interpolation` (glTF's
  own lists), `BodyKind`, `CollisionEvent`, `LoadOp`, `StoreOp`,
  `IndexFormat`, `CullMode`, `FrontFace`, `CompareOp`, `Filter`,
  `MemoryLocation`, `VertexStepMode`, `Align`, `Priority`, the reflection
  `Value` and `Fields` (serde's data model) and the handle marker types.
- The backends and the engine crates match them with an arm that names the
  unhandled value: `unimplemented!` in the backends' conversions, an error
  from the texture encoder, and no change to the transform for an
  unknown animated property.

## 2026-12-05: Settings structs are non-exhaustive (M6, RFC 0015)

- `PhysicsSettings`, `ShadowSettings`, `tessaly_shader::CompileOptions`,
  `tessaly_rhi_vulkan::ContextDesc` and the backends' `DeviceDesc` are
  `#[non_exhaustive]`, like `tessaly::gpu::DeviceOptions` already was.
  They all implement `Default`; code starts from it and sets fields.
  `ContextDesc::new(app_name)` is new, like `DeviceOptions::new`.
- The call sites in the facade, the cook tool, the `clear_screen` example
  and a doc test changed.

## 2026-12-05: `tessaly_rhi` descriptors are non-exhaustive (M6, RFC 0015)

- The descriptors that will gain fields are `#[non_exhaustive]`:
  `BufferDesc`, `TextureDesc`, `SamplerDesc`, `ComputePipelineDesc`,
  `GraphicsPipelineDesc`, `ColorTarget`, `DepthState`, `ColorAttachment`,
  `DepthAttachment`, `RenderingDesc` and `DeviceInfo`. Mip counts, stencil,
  write masks, resolve targets or anisotropy can then come in a minor
  release. Each has a constructor; `GraphicsPipelineDesc::new` starts
  from a triangle list without culling, outputs or depth, and `with_*`
  methods change the rest. The fields stay public, so code can still read
  and set them.
- Plain data that is complete by definition stays open: vertex
  attributes and layouts, barriers, timings.
- Every literal in the renderer, the backends, the examples and the tests
  became a constructor call, which removed about 60 lines.
- Verified on Windows (RTX 4070 SUPER): workspace clippy and tests with
  `TESSALY_REQUIRE_GPU=1` on Vulkan and the image tests on Direct3D 12,
  the examples on Vulkan without validation errors, and clippy of the
  Metal backend for `aarch64-apple-darwin`.
- Found on the way, not caused by this change: the `pbr` example on
  Direct3D 12 reports a swapchain barrier state mismatch on each swapchain
  image's first frame, on `main` too.



## 2026-12-04: Format fixtures (M6, RFC 0015)

- `crates/tessaly/tests/formats/<version>/` keeps a release's files: a
  RON scene with every component the engine saves, and a cooked scene
  (the editor demo's windmill) with its format version. The test loads
  every release's files. The RON scene must load and save as the same
  world built in code today; the cooked scene must either load and write
  back byte for byte, or be refused with `CookedVersion` naming the
  version it was written with. So the format promise is tested, not
  assumed.
- The 0.1.0 files are written now. RELEASING.md gains the step that
  writes each release's files, with the rule that earlier ones never
  change.
- `.tscene` files are marked binary in `.gitattributes`.

## 2026-12-05: wasmtime 51.0.1 (security)

- RustSec published eleven advisories against wasmtime and Cranelift
  51.0.0 (RUSTSEC-2026-0633 to -0643), among them memory corruption and
  guests that can crash the host. `cargo deny` failed on every pull
  request. `tessaly_script` now needs wasmtime 51.0.1, which fixes all of
  them; nothing else changed.

## 2026-12-04: Beacons' robot walks (M6, RFC 0016)

- The generator builds the robot as a rig of five joints: hips, spine,
  head and two legs. The body and the legs are skinned meshes, so the
  body bends between hips and spine; the head, eye, antenna and feet are
  rigid parts parented to joints. It has two clips, `idle` (2 s) and
  `walk` (0.7 s).
- The game plays `walk` while the robot moves faster than 0.5 m/s, at a
  speed that follows how fast it walks, and fades back to `idle` when it
  stops. Everything goes through the `tessaly` facade.
- **Engine fix:** `SceneRenderer` bound a new index buffer only when the
  vertex buffer changed. Skinned meshes share one vertex buffer, the
  skinning output, so the second skinned mesh was drawn with the first
  one's indices: the validation layers reported reads past the end of the
  buffer. The vertex and index buffers are now compared separately. The
  demo's runs in CI, which fail on validation errors, cover it, since the
  robot has two skinned meshes.

## 2026-12-04: Beacons plays itself in CI (M6, RFC 0016)

- `tessaly_demo --replay walkthrough.ron` plays recorded input with a
  fixed step of 1/60 s, without a window or a GPU, and exits with code 1
  unless it lit the beacons the recording expects. A walkthrough is RON:
  each step is one input held for some frames.
- `apps/demo/tests/walkthrough.ron` plays the whole game: it lights all
  five beacons in 46 seconds of play, pushing both crates against their
  ledges and jumping up, and replays in 0.4 s. A test plays it on every
  platform in the test matrix, and the GPU jobs run the binary too, so a
  change to physics, scripts, the scene or the robot that breaks the game
  breaks the build.
- The walkthrough is input, not a list of positions, but nobody played it
  by hand: an autopilot in the tests steers the robot through waypoints
  and records what it pressed (`cargo test -p tessaly_demo -- --ignored
  record`), so it can be written again after the island changes.
  `--record file.ron` records a person playing, from the start of a game.
- Crate 2 moved next to its ledge, so one push sets it against it.
- Whether physics gives the same result on every platform decides whether
  one recording passes everywhere; CI's three systems are the first check.

## 2026-12-04: Beacons' menus, HUD and three languages (M6, RFC 0016)

- The game has a title screen over the slowly turning island, a pause
  menu (Escape), settings for the volume, the camera's sensitivity and the
  language, a HUD with the beacons lit and the time, a hint next to an
  unlit beacon, and an end screen with the time and "play again". All of
  it is `tessaly::ui`, rebuilt each frame and drawn over the scene by
  `UiRenderer`.
- English, Hebrew and Arabic. In Hebrew and Arabic the interface mirrors:
  the HUD moves to the right, rows run from the right and text starts
  there; numbers inside the text keep their order. `--language en|he|ar`
  picks one at start.
- The RFC left the Hebrew and Arabic font open. Settled: the game uses
  `Fonts::with_system_fallbacks`, which finds them on Windows, the common
  Linux distributions, macOS and Android, instead of shipping an OFL font.
  Bundling one would mean downloading it into the repository, and the
  system's fonts already cover every platform the game targets; a game
  that must look the same everywhere should ship its own.
- A gap the game found: `Audio` had no overall volume. `Audio::volume`
  and `Audio::set_volume` now scale every voice, with a test.
- The generator writes its sounds with `Sound::to_wav`, which already
  existed, instead of its own WAV writer.
- `--screenshot` takes `--screen title|paused|settings` and the language,
  to look at the menus without a window.
- Verified: 11 tests, among them every screen built in every language;
  200 frames on Vulkan and on Direct3D 12 without validation errors; the
  HUD in all three languages and the title and Hebrew settings screens
  looked at. Touch controls come with the mobile builds.

## 2026-12-04: Beacons light up (M6, RFC 0016)

- A beacon is a WebAssembly script, `apps/demo/scripts/beacon`. When the
  robot stands next to it and the player presses E, the script swaps its
  model for the lit one, plays its chime, sets the game's own
  `beacons::Beacon` component to lit and raises the bridge with the same
  number over two and a half seconds. The game registers that component in
  the registry the scripts use, so a script and the game share state
  through a component, without a game-specific host function.
- The game turns a point light on at each lit beacon, brings the robot
  back to the last lit beacon after a fall, and notes the time when all
  five are lit; until the interface exists, the window's title keeps the
  score.
- The chime and a looping wind are synthesized by the generator, as
  16-bit WAV at 22.05 kHz. The RFC planned Ogg Vorbis; writing it would
  add an encoder to the generator, and WAV keeps the two sounds at 370 KB
  together. The levels are checked: the chime peaks at 0.64, the wind at
  0.60, and the wind's loop has no step at its seam.
- `cargo run -p tessaly_demo --bin build_scripts` builds the scripts into
  `assets/scripts` with a manifest of what they were built from, and a
  test fails when a script is older than its source, as for the engine's
  example scripts.
- Bridges are kinematic bodies, so a rising bridge carries what stands on
  it. `--screenshot` now walks to the first beacon, lights it and waits
  for the bridge.
- Verified: 8 tests drive the game without a GPU, among them lighting a
  beacon, the bridge rising while the others stay down, respawning there
  and lighting all five. 200 frames on Vulkan and on Direct3D 12 without
  validation errors with the sound card open, and the screenshot looked
  at. The sounds were not listened to.

## 2026-12-04: Beacons, the demo game, begins (M6, RFC 0016)

- `apps/demo` is the crate `tessaly_demo`, which depends on `tessaly`
  only. This first slice is the game's foundation: the island at dusk with
  five platforms, four bridges, five beacons (two on ledges that need a
  crate to climb), three crates to push and the robot. The robot is a
  dynamic capsule without friction whose velocity the game writes each
  frame, kept upright, with a model child that turns to face where it
  walks; it jumps, and comes back to its start after a fall. The camera
  follows behind it and moves in front of walls with a ray cast.
- `cargo run -p tessaly_demo --bin generate` writes every model as a
  cooked `.tscene` and the island as `scenes/island.scene.ron`, from
  code. The RFC planned glTF cooked by `tessaly_cook`; writing cooked
  scenes from `tessaly::assets::shapes` directly skips a step and a format
  without losing anything, since the editor opens the RON scene either
  way. The output is the same on every run.
- Gaps the game found in the public API, now filled:
  `tessaly::scene_registry()`, a registry of every engine crate's
  components (the editor and every game wrote the same five lines), and
  `Physics::cast_ray_excluding`, a ray cast that passes through one body,
  which a character looking for the ground under its own collider and a
  camera looking past its character both need.
- `--screenshot` plays two seconds offscreen and saves a PNG, and
  `--frames` closes the game for smoke tests; CI runs both on Lavapipe and
  on WARP. Five tests drive the game without a GPU: landing, walking where
  the camera looks, jumping, falling off and pushing a crate.
- Verified: 200 frames on Vulkan and on Direct3D 12 on an RTX 4070 SUPER
  without validation errors, and the screenshot looked at. Next: the
  beacons with a script, lights, bridges and sound.

## 2026-12-04: iOS (M6, RFC 0014)

- The scenes of the Android app moved to `examples/common/mobile.rs`, and
  a new example, `ios_app`, runs them on iOS through the same winit runner
  as the desktop examples, which already handles touch input and the
  surface going away in the background. RFC 0014 planned to rename
  `android_app` to one `mobile_app`, but Android needs the example as a
  `cdylib` and iOS as an executable, so the two stay separate examples
  that share their code.
- `tools/ios/bundle.sh` builds `ios_app`, writes the `Info.plist`, signs
  the bundle (ad hoc for the simulator, with the developer's identity and
  provisioning profile for devices) and can run it in the simulator.
- `tessaly_script` runs scripts in Pulley on iOS, with signal handlers and
  address-space reservations turned off. The script tests pass with these
  settings on Windows.
- **Blocked: the app does not build for iOS yet.** `oxijolt-sys` 1.6, the
  Jolt binding, accepts only targets whose generated bindings it has
  checked, and iOS is not among them; the examples, the `tessaly` facade
  and scripting all depend on physics. The Metal backend itself lints for
  `aarch64-apple-ios` and `aarch64-apple-ios-sim`. CI keeps trying to
  build and run the app without failing, so the step shows when the
  binding gains iOS. Setting the `AVAudioSession` category for the silent
  switch is also still open.
- The macOS runners' GPU (Apple Paravirtual) lacks Metal 3, so the image
  tests skip on Metal there: Metal rendering has not run anywhere yet.

## 2026-12-04: A Metal backend (M6, RFC 0014)

- New crate `tessaly_rhi_metal` implements the RHI on Metal 3 for macOS
  and iOS, with `objc2-metal`. `AnyDevice` holds it on Apple platforms,
  and `Backend::Auto` picks it there; `--backend metal` and
  `TESSALY_BACKEND=metal` name it. The crate is empty on other systems.
- The bindless arrays are one argument buffer (tier 2), laid out as Slang
  declared `bindless.slang`'s Metal branch: resource IDs for textures and
  samplers, GPU addresses for buffers. RFC 0014 planned three argument
  buffers; one matches what the shaders read.
- Resources use Metal's hazard tracking instead of untracked heaps, so
  the RHI's barriers record nothing, and each encoder declares the
  bindless resources with one `useResources` call. RFC 0014 chose untracked
  heaps for speed; tracking is the simpler first version, and heaps belong
  to the performance work once the backend runs on hardware.
- Push constants go through `setBytes`, at the buffer index read from the
  shader's MSL signature: 1 after the argument buffer, 0 in shaders without
  bindless resources. Vertex buffers use buffer indices from 16.
  `tessaly-shaderc` now records each compute entry point's threadgroup
  size in a `// tessaly:threads` comment, since Metal takes it from the API.
- GPU timings are empty on Metal for now, which the RHI allows. Debug
  labels become encoder debug groups.
- Checked on Windows by linting for `aarch64-apple-darwin`,
  `aarch64-apple-ios` and `aarch64-apple-ios-sim`. CI lints it for iOS and
  runs the image tests on the macOS runner, if its GPU has Metal 3.

## 2026-12-04: Shaders in Metal Shading Language (M6, RFC 0014)

- The first step towards the Metal backend. `tessaly-shaderc build` also
  writes each shader file as Metal Shading Language source, into
  `shaders/msl/<file>.metal`, and `ShaderModule` carries it next to the
  SPIR-V and DXIL. The Metal backend will compile it at run time with
  `newLibraryWithSource`, so the build needs no Apple tools.
- Metal has no unbounded arrays of bindings, so when Slang compiles for
  Metal `bindless.slang` puts the bindless arrays in one argument buffer
  (a `ParameterBlock`) at buffer index 0; push constants follow at index 1.
  `NonUniformResourceIndex` does not exist there, so shaders write
  `NONUNIFORM(i)`, which is a plain index on Metal. The SPIR-V and DXIL did
  not change.
- `--no-msl` skips the Metal output, as `--no-dxil` skips DXIL. A new CI
  job on macOS compiles every `.metal` file with Apple's `metal` compiler
  for macOS and iOS, and prints the runner's GPU. Nothing in this slice
  runs on Metal yet.

## 2026-12-04: `tessaly::Error` and the prelude (M6, RFC 0015)

- `tessaly::Error` wraps the error of every crate (`Assets`, `Audio`,
  `Core`, `Ecs`, `Physics`, `Rhi`, `Script`, `Ui`), and each crate's error
  converts into it, so a game function can use `?` on all of them. The
  Vulkan backend's error converts through `rhi::Error`.
- `tessaly::prelude` exports what almost every game uses: the ECS's
  `World`, `Query`, `Commands`, `Schedule` and filters, the math types,
  `Transform` and the hierarchy, and the common components (`RigidBody`,
  `Collider`, `AudioSource`, `AnimationPlayer`, `Model`, `Light`).
  Its `Result<T, E = Error>` has a default error type, so a glob import
  does not break code that writes `Result<T, E>`.
- `tessaly_core`'s front page gained its example.

## 2026-12-04: One error type per crate (M6, RFC 0015)

- The first step of RFC 0015's conventions. Every crate that had errors
  now has exactly one `Error` enum, `#[non_exhaustive]`, with a `Result<T>`
  alias and messages in one style (lower case, no full stop). Variants say
  what went wrong, so games can react: `NoSuchEntity(entity)`,
  `HierarchyCycle`, `SceneParse { line, column, .. }`,
  `CookedVersion { found, expected }`, `Read { path, .. }`.
- `tessaly_ecs` merges `NoSuchEntity`, `HierarchyError`, `ReflectError`
  and `SceneError`. No public function returns a `String` error any more:
  `Audio::load` was the last.
- Types of private dependencies left the error types: `gltf::Error`,
  `ron::Error` and `notify::Error` are now messages or boxed sources.
  `tessaly_rhi_vulkan::Error` still exposes `ash` and `gpu-allocator`;
  the backends' constructors are left for the decision about the
  `unstable` feature.
- The old names are deprecated aliases until 1.0. `tessaly::Error`, which
  every crate's error converts into, follows with the facade's prelude.

## 2026-12-04: API breaks reported in CI (M6, RFC 0015)

- A CI job runs `cargo-semver-checks` on every pull request against the
  base branch and writes the breaking changes it finds to the job summary.
  Nothing is published yet, so the base branch stands in for the last
  release. Until 1.0 the job reports without failing; it checks as for a
  patch release, because at 0.x a minor release may break and would hide
  every break.

## 2026-12-04: Vulkan stays the default on Windows (M6, RFC 0013)

- RFC 0013 lets Direct3D 12 become the default on Windows only if its GPU
  time per pass is within 10% of Vulkan's on the atrium and Sponza. It is
  not yet. Release builds on an RTX 4070 SUPER, GPU time per frame
  averaged over ten samples of 600 frames:

  | Scene | Pass | Vulkan | Direct3D 12 |
  |---|---|---|---|
  | Atrium | frame | 0.42 ms | 0.56 ms |
  | Atrium | scene | 0.35 ms | 0.49 ms |
  | `pbr` example | scene | 0.21 ms | 0.26 ms |
  | Sponza | frame | 0.66 ms | 0.99 ms |
  | Sponza | scene (last sample) | 0.52 ms | 0.79 ms |

  Shadows, light culling and tone mapping cost the same on both; the
  difference is in the forward scene pass. Both backends use the same
  sampler settings, block-compressed textures and `-O2` shaders, so the
  cause is still open; finding it is part of M6's performance work.
- `Backend::Auto` therefore keeps choosing Vulkan. The image tests already
  pass on both backends, on the GPU and on WARP in CI.

## 2026-12-04: An example on every crate's front page (M6, RFC 0015)

- RFC 0015 asks every crate's documentation to say what the crate is for
  and show a short example that compiles as a doc test. `tessaly`,
  `tessaly_math`, `tessaly_anim`, `tessaly_assets`, `tessaly_ui`,
  `tessaly_rhi`, `tessaly_render`, `tessaly_shader` and both RHI backends
  gained one; the facade's opens a device with `AnyDevice` and spawns an
  entity. Examples that need a GPU or `slangc` are compiled but not run.
- `tessaly_core` follows with its error type, and `tessaly_platform` is
  still a placeholder.

## 2026-12-04: Documentation and `Debug` lints denied (M6, RFC 0015)

- `missing_docs` and `missing_debug_implementations` move from warn to
  deny in the workspace lints, as RFC 0015 asks. CI already failed on
  warnings, so nothing needed fixing; a build without `-D warnings` now
  fails too.

## 2026-12-04: The editor on Direct3D 12 (M6, RFC 0013)

- The editor runs on `tessaly::gpu::AnyDevice` and takes `--backend`, or
  reads `TESSALY_BACKEND`, like the examples. On the RTX 4070 SUPER it runs
  300 frames on both backends without validation or debug-layer errors,
  and its offscreen screenshots from the two backends differ by at most 1
  in any channel.
- The Windows CI job that runs the image tests and examples on WARP also
  runs the editor.

## 2026-12-04: A Direct3D 12 backend (M6, RFC 0013)

- New crate `tessaly_rhi_d3d12` implements the RHI on Direct3D 12 with
  Shader Model 6.6 and resource binding tier 3. The bindless arrays are
  unbounded descriptor tables, push constants are 32 root constants, and
  the RHI's barriers become resource-state transitions, with the state of
  each resource tracked by the device. The swapchain is a flip-model DXGI
  swapchain. Debug builds turn on the debug layer, and its errors are
  counted as Vulkan's validation errors are.
- Resources are committed resources, one heap each, instead of using
  `gpu-allocator` as RFC 0013 planned. The engine creates few, large
  resources, and placed resources can come later if profiling asks for
  them.
- Direct3D 12 matches vertex attributes by semantic, not by location.
  The backend reads the input signature from the DXIL container: the
  `n`-th input is location `n`, and an input declared with
  `[[vk::location(n)]]` out of order must use the semantic `LOCATIONn`, as
  `shadow.slang` now does.
- `tessaly::gpu::AnyDevice` holds either backend behind the `Device`
  trait. The examples take `--backend auto|vulkan|d3d12`, and the image
  tests and examples read `TESSALY_BACKEND`. Vulkan stays the default.
- Checked on an RTX 4070 SUPER: the 17 image tests pass on Direct3D 12
  against the same reference images as Vulkan, with the debug layer on.
  The windowed examples run 300 frames on both backends. On that machine
  the NVIDIA driver's present hook records its own work on the swapchain,
  and the debug layer reports state errors in the first frames of
  `triangle` and `pbr`; on WARP they are clean. CONTRIBUTING.md explains
  how to tell the two apart. Shader hot reload stays Vulkan-only.

## 2026-12-04: Shaders for every backend (M6, RFC 0013)

- The first step towards the Direct3D 12 backend. `tessaly-shaderc build`
  now also compiles each entry point to DXIL for Shader Model 6.6, into
  `shaders/dxil/<file>.<entry point>.dxil`, through `slangc` and the DXC
  compiler in the Vulkan SDK. The 26 DXIL files of the engine's shaders
  take 224 KB, and DXC signs them, so Direct3D 12 accepts them without
  extra validation tools.
- `tessaly_rhi::ShaderCode` now names an entry point of a `ShaderModule`,
  which holds the SPIR-V, the DXIL of each entry point and, later, the MSL
  source. `tessaly_render::include_shader!` embeds a module's files. Hot
  reload still recompiles SPIR-V only.
- `bindless.slang` gives each bindless array an explicit register space,
  so Direct3D 12 can bind them as unbounded descriptor tables. The three
  full-screen shaders used `SV_VulkanVertexID`, which DXIL does not have;
  they now use `VERTEX_ID`, which `tessaly_shader` resolves per target
  with `TESSALY_TARGET_SPIRV` or `TESSALY_TARGET_DXIL`. The SPIR-V they
  compile to is byte for byte the same as before.

## 2026-12-04: M6 begins: four RFCs accepted

- RFCs 0013 to 0016 propose the work of M6: a Direct3D 12 backend with
  shaders compiled for every backend, a Metal 3 backend with macOS and
  iOS, one round of API conventions followed by semantic versioning from
  1.0, and a small original demo game, Beacons.
- The project lead accepted all four on the day they were proposed,
  waiving the 7-day comment period. ADRs 0017 to 0019 record the
  decisions; the demo game needs no ADR.

## 2026-12-04: Documentation brought up to date (polish)

- Some documents still described the engine as it was at earlier
  milestones. The README called the ECS minimal and said that most other
  crates were placeholders; only `tessaly_platform` and `apps/runtime`
  are. CONTRIBUTING.md said image tests would come once their harness
  existed, in M1. The changelog's Unreleased section said M5 had just
  started, and the roadmap said M2 still lacked a standard test scene,
  which Sponza now is.
- `tessaly_core` promised logging, handles and allocators; it holds the
  profiling hooks and file watching. `tessaly_render`'s crate
  documentation now lists its `camera` and `ui` modules.

## 2026-12-04: Fewer copies per frame in audio and scripts (polish)

- `update_audio` copied every `AudioSource`, its file name included, into
  a list each frame, and then looked each playing voice up in that list,
  which grew with the square of the number of sources. It now reads the
  sources in place and copies a name only when a sound starts.
- `ScriptHost` copied the set of held keys into every script instance
  before every call. It now copies it once per frame and the instances
  share it.
- Two places in the editor and one in `propagate_transforms` built values
  or lists they did not need.

## 2026-12-04: Debug everywhere, and must_use on builders (polish)

- About thirty public types had no `Debug`, so a struct holding an
  `Audio`, a `ScriptHost` or a `SceneRenderer` could not derive it. They
  now print a short summary, such as counts, rather than every field, and
  the workspace denies `missing_debug_implementations` in CI from now on.
- Builder methods that return `Self` are `#[must_use]`, with clippy's
  `return_self_not_must_use` to keep it so. `PassBuilder` is the
  exception: each call records into the graph at once, and the graph's
  own tests drop builders on purpose.
- `Audio::has_device` took `&mut self` only to reach a mutex; it now
  locks it and takes `&self`.

## 2026-12-04: Three small fixes from the pre-1.0 review (polish)

- A review of the whole engine before M6 found three small bugs.
- `HandlePool::drain` cleared its slots, so the generations that make
  stale handles fail were lost: after a drain, an old handle resolved to
  whatever was inserted next at its index. Only `VulkanDevice` calls it,
  while being dropped, so nothing used a stale handle, but the pool is
  public. It now keeps the slots with new generations, as `remove` does.
- `sample_channel` panicked on a channel without keyframes. Imported and
  cooked scenes never have one, but `ChannelData` is public, so a game
  can build one. `apply` now skips such channels.
- Every UI font was kept in memory twice, once for shaping with harfrust
  and once inside ab_glyph's rasterizer. With `with_system_fallbacks` on
  Windows that was Segoe UI and Arial twice over. Both now read the same
  buffer.

## 2026-12-04: Audio checked at the sound card, and validation restored locally (polish)

- Audio had only been tested by mixing in memory; nobody had listened to
  it. The `loopback_check` example now listens instead: it plays a 440 Hz
  tone on the left and a 660 Hz tone on the right through `Audio`, records
  the default output device with WASAPI loopback, and measures the
  recording. On the development machine both tones came out on their own
  side at the exact pitch, with the other side 90 dB below.
- The recorded tones were 1.6 times louder than the engine played them.
  The engine's own output, mixed headlessly, was exactly the level asked
  for, so the gain comes from processing after it in Windows or the
  driver. The check prints the level but does not fail on it.
- The development machine's Vulkan layer registry now points at the SDK
  where it is, so debug builds load the validation layer without
  `VK_ADD_LAYER_PATH`, and the loader no longer reports missing layer
  files.

## 2026-12-04: Tracy, connected for the first time (polish)

- The Tracy integration from M2 had never met a real viewer. With Tracy
  0.15's `tracy-capture`, a release build of the atrium with the `tracy`
  feature connected over localhost and recorded what PROFILING.md
  promises: 2,602 frames, a CPU zone for the render graph and for each
  pass, and plots of the GPU time of the frame and of each pass. Recording
  the graph took about 0.1 ms of CPU per frame, most of it the shadow
  cascades.
- PROFILING.md now shows how to capture and export a trace without
  opening the viewer.

## 2026-12-04: Scripting on Android, and two corrections (polish)

- CI's Android job now also builds `tessaly_script` and the `tessaly`
  crate with its `script` feature for arm64, so wasmtime and its
  Cranelift compiler are checked for Android on every pull request.
  Scripts still do not run in the Android examples app.
- A correction to the M2 entries: on the development machine, the
  Vulkan SDK's registered layer paths were stale, so the validation layer
  was not loaded when PRs #6, #7 and #8 were checked locally, and their
  descriptions' claims of no validation errors did not come from a
  validated run. CI ran the image tests with validation on Lavapipe for
  all three, which is how the problem in PR #8 was found. Local runs since
  then load the layer explicitly.
- The macOS CI job was noted as flaky. It has never failed; the runs that
  look like failures were cancelled because a newer push started CI again.
  It is the slowest job, about 20 minutes.

## 2026-12-04: Text fields, line breaking and system fonts (polish)

- RFC 0012 left text input, line breaking and scripts other than Latin
  open. `Ui::text_edit` is a one-line field. Typed text and keys reach it
  through `Ui::text` and `Ui::key`, queued until the focused field is
  built, so a game can pass winit's events as they arrive. The caret sits
  at the leading edge of the character after it, which in a right-to-left
  run is its right edge, so `PlacedGlyph` now records each glyph's
  advance and direction.
- The first image of the field was wrong: it was ten pixels tall and the
  caret had no height. The field took its height from laying out an empty
  string, which has no lines at all. It now lays out a space.
- Lines break by UAX #14 through `unicode-linebreak`, so "well-known"
  breaks after the hyphen and Chinese breaks between characters. A word
  wider than the line, such as a long name in a narrow panel, used to run
  past the edge; it is now split between characters, but never before a
  combining mark.
- Hack has no Hebrew. Bundling a font with Hebrew and Arabic would add
  megabytes and another license to every game, so
  `Fonts::with_system_fallbacks` uses the system's fonts instead: Segoe UI
  or Arial on Windows, DejaVu or Noto on Linux, Arial on macOS, Noto on
  Android. Latin text stays in Hack, so it looks the same everywhere.

## 2026-12-04: Skinned normals under non-uniform scale (polish)

- RFC 0011 left an open question: skinned normals used the blended joint
  matrix as it was, which tilts them when a joint scales more along one
  axis than another, as squash-and-stretch rigs do. The skinning shader
  now uses the cofactor matrix, like the PBR vertex shader already did for
  model matrices, with the sign of the determinant so that a mirroring
  joint does not turn normals inward.
- The test needs no reference image. It draws a sphere squashed by its
  node's transform and the same sphere squashed through a joint, and
  checks that the two images match. Before the fix, 22,638 pixels
  differed; after it, none beyond the tolerance.

## 2026-12-04: Sponza, the standard test scene (polish)

- The M2 plan called for Sponza or Bistro, and it waited for approval to
  download one. Sponza from the Khronos sample assets is now the standard
  scene. Its license (the Cryengine agreement) does not allow
  redistributing it, so it is downloaded into `assets/`, which git
  ignores, rather than checked in, and CI does not use it.
- It worked as it was: 262,000 triangles, 25 materials and 69 textures,
  with alpha-masked plants, imported from glTF in about a second in a
  release build. `tessaly_cook` compresses its textures to BC on the GPU
  in under five seconds, and the cooked file loads in under one. Drawing
  it takes 0.5 ms of GPU time on an RTX 4070 SUPER, shadows included,
  with no validation errors.
- To look at it without a window, every render example now takes
  `--screenshot out.png`, as the editor already did. The viewer's default
  camera looks at a scene from outside, which for Sponza shows a brick
  box, so `--eye` and `--look-at` place it in the nave.

## 2026-12-04: In-game UI, and M5 is done (M5, PR #28)

- RFC 0012 builds text layout from two small crates instead of one large
  one: `unicode-bidi` for the bidirectional algorithm and `harfrust`, the
  HarfBuzz project's Rust port, for shaping. `rustybuzz` was the first
  choice, but `cargo deny` flagged it as unmaintained. Lines are broken in logical order and
  only then reordered for display, which is the order the algorithm
  requires.
- The tests use Hack, the font the engine embeds, so they give the same
  result everywhere. It has no Hebrew glyphs, but the order of glyphs
  shows whether reordering is right, and the positions of the missing-glyph
  boxes are enough. A second test uses a system font with Hebrew and
  Arabic when there is one and checks that Arabic letters take their
  joined forms.
- The image test's line "abc אב 123" comes out as "abc 123 בא", as in a
  browser: the number follows the Hebrew word, so it joins its
  right-to-left run.
- Areas are laid out at the origin and moved once their height is known.
  Buttons hit-test against the previous frame's position, which is what
  the player sees, so the immediate API needs no second layout pass.
- With this, M5 (gameplay) is done: scripting, audio, animation, skinning
  and UI. M6 (platforms and 1.0) is next.

## 2026-12-04: Skinning (M5, PR #27)

- RFC 0011 skins on the GPU in a compute pass before anything is drawn.
  Skinning in the vertex shader would have repeated the work in each of
  the four shadow cascades and the scene pass, and needed a skinned
  variant of every vertex shader; with the compute pass the PBR and shadow
  shaders did not change at all.
- Skinned vertices go to one buffer per renderer with a region per frame
  slot, like the frame data, and draws find their region through the
  index draw's base vertex. The buffer grows to the next power of two.
- Culling a skinned mesh needs bounds that hold in every pose. Each vertex
  is a weighted blend of its joints' matrices applied to it, so it lies
  inside the union of the mesh's bounds moved by each joint: cheap, and
  never too small.
- The image test bends a tube at an elbow joint. Its shadow bends too,
  because the shadow pass draws the same skinned vertices.

## 2026-12-04: Animation (M5, PR #26)

- RFC 0010 splits animation in two: moving nodes now, skinning next.
  Moving nodes already covers doors, fans, vehicles and characters built
  from parts, and it needs no new shader.
- The importer used to forget which glTF node became which engine node;
  animations point at nodes by index, so it now keeps that map. Cooked
  scenes store the animations after the nodes, as format version 3.
- Poses are never stored in the world. `Models` samples each animated
  entity's pose while it builds the instances it draws anyway, so loading
  an animated model does not create an entity per node.
- The first test of a turning arm failed: it rotated the wrong way. The
  key turned exactly half a circle, and spherical interpolation takes the
  shorter way, which for half a circle is either way. glTF files avoid
  such keys; the test now turns a quarter.
- The player only knows its own clock. Looping and holding at the end are
  applied when sampling, so `advance_animations` does not need to look up
  the length of each animation.
- The editor's demo gained a windmill, a cooked model built from the
  built-in shapes, whose sails turn in Play.

## 2026-12-04: Sound (M5, PR #25)

- RFC 0009 plans audio in three layers: decoded `Sound`s, a `Mixer` that
  knows nothing about devices, and the `Audio` resource that owns the
  output stream. The mixer being plain code is what makes it testable
  sample by sample.
- The audio thread never waits, allocates or frees. Commands reach it
  through one ring buffer, and finished voices go back through another
  with their sounds, so the last reference to a sound is always dropped on
  the game thread. cpal's stream cannot move between threads on every
  platform, so it lives on a thread of its own that only waits to stop.
- Symphonia would decode more formats, but its MPL-2.0 license is not on
  the list `cargo deny` allows; `hound` reads WAV and `lewton` reads Ogg
  Vorbis instead. The Vorbis test file is a quarter second of sine tone
  generated with ffmpeg.
- The first mixer took 13 ns per voice per frame. Specializing the inner
  loop for mono and stereo and keeping the gains in registers brought it to
  5 ns: 256 voices at 48 kHz cost about 6% of a core.
- Without a device, sounds still play, silently, in step with the frame
  time, so one-shot sounds end and remove their source exactly as they
  would with speakers. Tests and the editor's tests use that mode.
- In the editor, Play hears through the viewport's camera unless the scene
  has an `AudioListener`, and the demo's spinning lamp hums.

## 2026-12-04: Scripts in WebAssembly (M5, PR #24)

- RFC 0008 designs scripting as ADR 0009 decided: WebAssembly components,
  an API in WIT, wasmtime as the host. Entities cross the boundary as their
  stable IDs, so a script never holds a pointer into the engine.
- Scripts build for `wasm32-unknown-unknown` and are turned into components
  with `wit-component`. The first attempt used `wasm32-wasip2`, which makes
  components directly, but Rust's standard library on WASI imports I/O
  interfaces the host would then have to provide. Without WASI the sandbox
  holds by construction: a script reaches only what the WIT API gives it.
- For each call the host moves the `World` into the script's store and back
  out (`std::mem::take`), so host functions get `&mut World` without
  `unsafe`. Each instance has its own store and memory, so a trap disables
  one script and the rest keep running.
- Fuel, not a time limit, stops scripts that loop: it stops them at the
  same instruction on every machine. The first test run failed everywhere
  because instantiating a module also burns fuel and new stores start with
  none.
- The compiled example scripts are committed with a manifest of source
  hashes, like the compiled shaders. CI rebuilds them on Linux, checks that
  they were built from the committed sources and runs the tests on the
  fresh build. Comparing the bytes failed: Linux and Windows builds of the
  same source differ.
- In the editor's demo the lamp now spins (`spinner`, faster while Space is
  held over the viewport) and the ball kicks itself up whenever it lands
  (`bouncer`).

## 2026-12-04: The editor, and M4 is done (M4, PR #23)

- `apps/editor` is the editor of RFC 0007. Panels are egui; the 3D viewport
  is a texture of the render graph shown as an egui image, so the editor
  needs nothing from the engine that a game could not use too.
- Undo and redo store the whole state of each touched entity before and
  after, as reflected component values keyed by stable ID. Applying a state
  spawns, edits or despawns entities to match it, so deleting a parent and
  undoing brings back its children and their links. Quick edits of the same
  field, such as dragging a number, merge into one step.
- Play saves the scene into memory, runs physics and transform
  propagation each frame, and Stop loads the saved copy into a fresh world.
- The `Model` component names what an entity shows: a glTF file, a cooked
  `.tscene` or a built-in shape. `Models` loads each file once, places the
  instances every frame, and answers bounds and ray picks for the viewport.
  The scene renderer now draws several loaded scenes in one frame.
- `--screenshot` renders the editor offscreen to a PNG. It was how the
  editor was first looked at, since the desktop was locked during this
  work, and it caught three problems: icons missing from egui's fonts, a
  hint that could not be read over the sky, and framing that ran before the
  models had loaded. CI now runs the editor on the demo project with
  validation and takes the screenshot.
- Not done yet: transform handles, multiple selection, and a check of the
  mouse and keyboard controls by hand.

## 2026-12-04: Components as values (M4, PR #22)

- `tessaly_ecs::reflect::Value` is a tree that any serde type converts to
  and from. Unlike `ron::Value`, it keeps the names of structs, fields and
  enum variants, so enums round-trip and the inspector can label them.
- `Value::Default` reads as the zero value of whatever type is expected, and
  a struct that lacks fields is completed with zeros. Switching an enum to
  another variant therefore needs no knowledge of that variant's fields.
- `enum_variants` lists every enum met while reading a value, with its path
  and all its variant names, taken from what serde asks the deserializer
  for.
- `SceneRegistry` gained `components_of`, `get_value`, `set_value`,
  `enum_variants`, `insert_default`, `remove` and `register_default`.
  Entity references appear as stable IDs, as in saved scenes.
- A `Name` component (`tessaly::Name`). `RigidBody` and `Collider` have
  defaults, so the editor can add them.

## 2026-12-04: egui in the engine (M4, PR #21)

- RFC 0007 plans the editor alpha: egui drawn by the engine, an inspector
  driven by the serde form of components, `Name` and `Model` components,
  and the editor's panels, undo and redo, and play-in-editor.
- `EguiRenderer` (feature `egui`) draws egui output as one pass of the
  render graph. Textures of the graph can be shown as egui images, which is
  how the editor's 3D viewport becomes an ordinary panel. Changed egui
  textures are recreated rather than written in place, so frames in flight
  never see them change.
- The RHI gained `set_scissor`, for egui's clip rectangles.
- An image test draws text, a button, a slider and a rendered triangle.
- egui's built-in fonts come under the SIL Open Font License and the Ubuntu
  Font Licence; `deny.toml` allows them for that one crate.
- CI now also checks the `hot-reload` and `egui` features.

## 2026-12-04: Hot-reload, and M3 is done (M3, PR #20)

- RFC 0006 adds hot-reload behind a `hot-reload` feature. `FileWatcher` in
  `tessaly_core` wraps `notify` and reports changed files once they have
  been quiet for 100 ms, so an editor that saves in several steps causes one
  reload. It is polled once per frame: no callbacks into engine code.
- `ShaderReloader` in `tessaly_shader` recompiles a changed shader, or every
  shader when a shared module changes. The checked-in SPIR-V is left alone.
- `SceneRenderer` now builds its six pipelines as one set from a
  `SceneShaders` value. `reload_shader` builds a whole new set and swaps it
  in only if every pipeline was created; the old set goes through deferred
  destruction, so frames in flight are unaffected.
- The `viewer` example shows a glTF or cooked scene with a camera fitted to
  its bounds. With `--watch` it reloads the scene and the shaders. Tried
  live: editing the glTF, a shader and then breaking a shader gave a scene
  reload, a shader reload, and a logged compile error with the old shader
  kept, over 61,000 frames with no validation errors.
- Examples that take no arguments now reject unknown ones.
- With the ECS, physics and hot-reload in, M3 is complete. Next: the editor
  (M4).

## 2026-12-03: Physics with Jolt (M3, PR #19)

- `tessaly_physics` implements RFC 0005. Entities with a `RigidBody`, a
  `Collider` and a `Transform` become Jolt bodies; `step_physics` builds,
  rebuilds and removes bodies as entities change, applies moved transforms
  and written velocities, runs fixed 1/60 s steps, writes poses back
  (relative to the parent, if any) and sends `CollisionEvent`s. `Physics`
  also casts rays and applies impulses.
- The binding is `oxijolt` 1.6 (Jolt 5.6), built from source with no
  downloads. `joltc-sys`, tried first, failed on current MSVC because Jolt
  treats a new Windows SDK warning as an error, and could not cross-compile
  to Android from Windows. Nothing of the binding shows in Tessaly's API.
- Jolt's jobs run on `tessaly_jobs`. A test steps the same pile of boxes on
  one thread, one and four workers and Jolt's own pool and gets
  bit-identical transforms.
- Jolt reports contacts as removed when both bodies fall asleep. Such pairs
  are kept as dormant, so a resting object does not report that it left the
  floor.
- `World::last_changed` and `World::increment_change_tick` let code outside
  a schedule track changes by tick.
- A `physics` example rains cubes onto a floor. Benchmarks: 1000 awake boxes
  take 0.72 ms per frame on one thread and 0.45 ms on four workers; asleep,
  71 µs. Keeping a set of awake bodies, instead of asking Jolt body by body,
  cut the sleeping case from 155 µs.
- Builds now need CMake 3.20 and a C++17 compiler; Android builds also need
  Ninja. iOS is not yet a target of the binding.

## 2026-12-03: Text scenes with stable IDs (M3, PR #18)

- `World::save_scene` writes every entity with a registered component as
  RON, and `World::load_scene` reads it back. Entities are sorted by
  `StableId` and components by name, so the same world always gives the same
  text and diffs stay small.
- `SceneRegistry` names component types (`"game::Health"`) independently of
  their Rust paths. The engine registers `tessaly::Transform` and
  `tessaly::Parent`; loading a parent rebuilds `Children` too. Components
  that refer to entities implement `MapEntities`, and their references are
  stored as stable IDs.
- Unknown component names, values of the wrong shape and duplicate IDs are
  load errors.
- `tessaly_math` has a `serde` feature for `Transform` and the glam types.
- This completes the ECS of RFC 0004.

## 2026-12-03: Hierarchies and transforms (M3, PR #18)

- `Parent` and `Children` components, kept in step by `World::set_parent`,
  `remove_parent` and `despawn_recursive` (and the matching commands).
  Setting a parent that would create a cycle is an error. Despawning an
  entity detaches it from its parent and turns its children into roots.
- `GlobalTransform` and `propagate_transforms`: world-space transforms from
  the roots down, recomputed only for subtrees whose `Transform` or `Parent`
  changed. `World::is_changed` and `is_added` check single entities.
- A fix to change detection: the schedule now advances the change tick after
  each system and stage too. Before, a write made between two runs of the
  schedule could carry the same tick as the last run of a system, which then
  never saw it.

## 2026-12-03: Parallel schedules and commands (M3, PR #18)

- `System`: a closure plus a declaration of the components and resources it
  reads and writes. `SystemContext` gives it queries, `get`/`get_mut`,
  resources, events and `Commands`, and panics on any undeclared access.
- `Schedule` groups consecutive systems that do not conflict into stages.
  `run_parallel` runs each stage's systems at the same time on the job
  system; whole-world systems (`add_system`) still run alone.
- Before a stage, the schedule splits the world's columns and resources
  among its systems (`&mut` for the writer, `&` for readers), so the
  parallel schedule needs neither locks nor `unsafe` code.
- `Commands` spawn, despawn, insert and remove after the stage. Spawned
  entities get their ID at once, reserved with an atomic counter.
- Each system runs in a Tracy zone with its name.

## 2026-12-03: Change detection, filters and events (M3, PR #18)

- [RFC 0004](rfcs/0004-full-ecs.md) plans the full ECS in four steps; this
  is the first.
- Every component value remembers the tick it was added at and the tick it
  last changed at. Mutable queries and `World::get_mut` yield `Mut<T>`,
  which records a change only when written through.
- Query filters: `With<T>`, `Without<T>`, `Added<T>` and `Changed<T>`, alone
  or in tuples, through `query_filtered` and `query_filtered_mut`. Schedules
  remember when each system last ran, so `Changed<T>` means "since this
  system last looked".
- `Events<E>`: double-buffered events that live for two schedule runs, read
  with an `EventCursor`.
- Iterating 10,000 entities with one thread takes 10 µs (7 µs before the
  tick columns). A first version took 39 µs; the benchmark caught it, and
  restructuring the query iterator fixed it.

## 2026-12-03: M2 closes, and v0.1 is ready to publish (PR #17)

- M2 is done except the standard test scene (Sponza or Bistro), which waits
  for approval to download it. M3 is the current milestone.
- `CHANGELOG.md` describes 0.1.0, and `docs/RELEASING.md` is the release
  checklist. All 19 crates package and build with `cargo package`.
- The `tessaly` facade crate also re-exports the ECS, the job system, assets
  and the Vulkan backend, and forwards the `tracy` feature.
- The README describes the current state and the atrium's controls.

## 2026-12-03: Benchmarks and Miri (M2, PR #16)

- Criterion benchmarks for the ECS (spawning, iterating with one thread and
  with jobs, adding components), the job system, frustum culling, and asset
  processing (mips, tangents, cooked scenes, KTX2).
- CI benchmarks the base branch and each pull request on the same runner and
  annotates every benchmark more than 10% slower, with a summary table.
- CI runs the `tessaly_jobs` tests under Miri, as ADR 0016 requires for
  crates with `unsafe` code that does not call the GPU.
- First numbers on the development machine: iterating 10,000 entities takes
  7 µs and culling 10,000 boxes 53 µs. The mip chain of a 512x512 sRGB
  texture took 18 ms; decoding sRGB through a 256-entry table instead of
  `powf` brought it to 5 ms, with identical output.

## 2026-12-03: GPU pass timings and Tracy (M2, PR #15)

- `Device::gpu_timings()`: the Vulkan backend writes timestamp queries
  around every frame and every debug label, so each render-graph pass is
  timed. The results are read when a frame slot is reused, so they never
  stall the CPU.
- The examples log the average frame time and the GPU time of every pass
  every 600 frames. The atrium takes 0.38 ms of GPU time on the development
  machine, most of it in the scene pass.
- `tessaly_core::profiling`: hooks for the Tracy profiler behind a `tracy`
  feature (localhost only, recording only while a viewer is connected),
  with zones for the render graph and its passes and plots of the GPU
  timings. See [PROFILING.md](PROFILING.md).
- CI checks the build with the feature on.

## 2026-12-03: An FPS camera in the atrium (M2, PR #14)

- `tessaly_render::camera`: `FpsCamera` turns per-frame input
  (`CameraInput`: movement, look and sprint, from any device) into a camera
  that walks in the horizontal plane and never rolls.
- The examples read the keyboard (WASD or arrows, Q and E, Shift), mouse
  drags and touch: on a touch screen the left half is a movement stick and
  the right half looks. A short tap or click still switches scenes.
- The atrium, a test scene built in code until a standard scene (Sponza or
  Bistro) can be downloaded: a courtyard with two floors of colonnades,
  alpha-masked banners, a fountain and eight flickering torches under a low
  sun, 107 instances in all. The `atrium` example walks a demo path until the
  first input; the Android app starts in it. Tested on the Android emulator,
  including walking and looking by touch.
- `tessaly_assets::shapes`: spheres, planes, boxes and cylinders with
  normals, tangents and texture coordinates, for scenes built in code.
- An image test for the atrium.

## 2026-12-03: Texture compression on the GPU (M2, PR #13)

- `tessaly_render::encode`: compute shaders compress RGBA8 textures to BC1,
  BC3, BC4 and BC5 for desktop GPUs and to ASTC 4x4 for mobile GPUs, one 4x4
  block per thread. Each texture's format follows from how materials use it
  (on desktop: normal maps BC5, occlusion BC4, base colors with alpha BC3,
  the rest BC1).
- ASTC blocks use one partition, 8-bit endpoints and one weight per texel:
  RGB endpoints with 3-bit weights for opaque blocks, RGBA endpoints with
  2-bit weights for blocks with alpha. This avoids the trit and quint packing
  of other modes.
- Measured on a test image (PSNR): BC1 about 35 dB, BC3 about 36 dB, BC4 and
  BC5 about 47 dB, ASTC about 37 dB opaque and 32 dB with alpha. GPU tests
  keep them above fixed limits, and check the ASTC blocks with an
  independent decoder (`astc-decode`).
- The cook tool moved to its own app, `tessaly_cook`, because it now uses the
  renderer: `cargo run -p tessaly_cook -- in.gltf out.tscene` compresses for
  desktop, `--target mobile` for phones, and `--target none` keeps textures
  uncompressed without a GPU. On a small test scene the cooked file shrank
  from 67 KB to 12 KB (BC) or 18 KB (ASTC).
- The PBR example compresses its textures at load for the GPU it runs on;
  the Android app uses ASTC, verified on the emulator, where the image tests
  also ran: its GPU decodes the encoder's ASTC within 1 of the CPU decoder.
- The Android emulator emulates ASTC on desktop GPUs and decompresses only
  at a Vulkan 1.0 barrier, so uploads of compressed textures end with one.
- The RHI can run commands outside the render graph (`Device::run_now`) and
  read buffers back (`Device::read_buffer`).

## 2026-12-03: Compressed textures in KTX2 (M2, PR #12)

- The RHI knows the block-compressed formats BC1, BC3, BC4, BC5 and ASTC
  4x4, sizes mip levels by whole blocks, and enables BC or ASTC sampling
  when the GPU has it (`DeviceInfo::supports_format`).
- Cooked scenes (format version 2) store each texture as a KTX2 file. The
  files and their data format descriptors match an independent KTX2
  implementation byte for byte.
- The scene renderer uploads compressed textures, reports a clear error when
  the GPU cannot sample a format, and rebuilds the z of normal maps from x
  and y, so two-channel (BC5) normal maps work.
- A GPU test decodes hand-made blocks of every format.

## 2026-12-03: Clustered point and spot lights (M2, PR #11)

- `tessaly_render::lights`: point and spot lights (`Light`, with glTF-style
  intensity, range and cone angles) in `Lighting::lights`, up to 1024 per
  frame.
- Clustered Forward+: the view is split into 16 x 9 screen tiles and 24
  exponential depth slices. A compute pass assigns lights to clusters each
  frame, and the scene shader only shades the lights of each pixel's
  cluster. Lights fade smoothly to zero at their range.
- Checked against shading every light for every pixel: the images are
  identical.
- The `pbr` example has six colored point lights circling the spheres and a
  spot light.

## 2026-12-03: Compute shaders (M2, PR #10)

- The RHI gains compute pipelines (`Device::create_compute_pipeline`) and
  `CommandList::dispatch`; the render graph orders compute and graphics
  passes with the same buffer and texture accesses as before.
- Shaders can write bindless storage buffers through `g_rw_buffers`, which
  aliases the read-only `g_buffers` array.
- A `compute` image test: a compute pass fills a buffer that a draw reads.

## 2026-12-03: Cascaded shadow maps (M2, PR #9)

- `tessaly_render::shadow`: the sun casts shadows from four cascades in one
  depth atlas. Cascades split the view range with the practical split scheme,
  cover their slice with a bounding sphere, and snap to whole texels, so
  shadow edges do not shimmer as the camera moves. Casters outside the view
  but between it and the sun still cast shadows.
- 3x3 bilinear percentage-closer filtering, normal-offset and depth bias,
  alpha-masked casters, and `ShadowSettings` to tune or turn them off.
- `CommandList::set_viewport` draws into part of an attachment.
- The scene shaders share their data layout in `scene_common.slang`.

## 2026-12-03: Physically based rendering (M2, PR #8)

- `tessaly_render::scene`: `GpuScene` uploads a cooked scene (meshes,
  textures with mips, materials in a bindless storage buffer), and
  `SceneRenderer` draws it each frame: frustum culling on the CPU, the glTF
  metallic-roughness model (GGX, height-correlated Smith, Schlick) with a sun
  and hemisphere ambient light, normal mapping, alpha masking, double-sided
  materials, an HDR target, and Khronos PBR Neutral tone mapping.
- New shaders `pbr.slang` and `tonemap.slang`.
- `tessaly_math` gains `Frustum`.
- A `pbr` example and image test with a scene built in code (spheres with
  varying metalness and roughness over a normal-mapped floor); the Android app
  shows it first.
- Examples render with mutable access to the device, so renderers can write
  per-frame data.
- Image tests print validation-layer messages, so a CI failure names the
  problem.

## 2026-12-03: glTF import and cooked scenes (M2, PR #7)

- `tessaly_assets` imports glTF 2.0: meshes with generated normals and
  tangents where the file has none, PBR materials, textures with full mip
  chains (sRGB-correct), and the node hierarchy.
- A versioned binary format for cooked scenes (`.tscene`), whose reader
  rejects truncated and corrupt data instead of panicking.
- `tessaly-cook` converts a glTF file into a cooked scene.
- `tessaly_math` gains `Aabb` for bounds.
- [RFC 0003](rfcs/0003-asset-import-and-cooked-scenes.md) describes the
  design (Draft).

## 2026-12-03: The ECS drives a scene (M2, PR #6)

- `tessaly_math`: `glam` re-exports, a `Transform` type (translation,
  rotation, scale) and a projection that keeps the field of view across the
  shorter side of the screen.
- A new `cube_field` scene and example: a grid of cubes stored as ECS
  entities. A spin system updates their transforms in parallel on the job
  system every frame, and the renderer draws one cube per entity.
- Examples get an `update` step before rendering. The Android app cycles
  through all three scenes on tap.
- An image test for the cube field.

## 2026-12-03: Job system and minimal ECS (M2, PR #5)

- `tessaly_jobs`: a work-stealing job system with three priorities, scoped
  jobs that borrow from the stack, and detached jobs. Waiting threads run
  jobs, so nested scopes do not deadlock.
- `tessaly_ecs`: generational entities, archetype storage without `unsafe`
  code, insert and remove, read-only and mutable queries with parallel
  iteration, resources and sequential schedules.
- [RFC 0002](rfcs/0002-jobs-and-minimal-ecs.md) describes both (Draft).
- M2 became the current milestone.

## 2026-12-03: The examples run on Android (M1, PR #4)

- One Android app (`android_app`) runs both examples; a tap switches between
  them. Built with `cargo apk`, tested on the x86_64 emulator with host-GPU
  Vulkan, including rotation and going to the background and back.
- Swapchains handle rotated Android surfaces and prefer RGBA sRGB formats when
  BGRA sRGB is missing.
- Portrait screens keep the scene framed.
- CI runs clippy for the Android target.

## 2026-12-02: RHI, Slang shaders and the render graph (M1, PR #3)

- `tessaly_rhi`: backend-neutral handles, bindless resources, explicit
  resource accesses, frames and command lists.
- `tessaly_rhi_vulkan`: Vulkan 1.3 with dynamic rendering, synchronization2,
  timeline semaphores, descriptor indexing and `gpu-allocator`.
- `tessaly_shader`: Slang compilation to SPIR-V with reflection and a cache;
  checked-in SPIR-V with a freshness test.
- `tessaly_render`: a render graph with pass culling, automatic barriers and
  transient textures.
- `triangle` and `textured_mesh` examples, and image-comparison tests that run
  in CI on Lavapipe.
- [RFC 0001](rfcs/0001-rhi-and-render-graph.md) describes the design (Draft).
- M0 was marked done.

## 2026-11-28 to 2026-11-29: Foundations (M0, PRs #1 and #2)

- The Cargo workspace with one crate per subsystem, shared lints and the
  toolchain.
- Architecture decision records 0001 to 0016.
- Licenses (MIT or Apache-2.0), contribution guide with DCO sign-off,
  governance, security policy and code of conduct.
- CI on Windows, Linux and macOS: formatting, clippy, tests, docs,
  `cargo deny`, DCO and secret scanning.
- `clear_screen`: a Vulkan window cleared with dynamic rendering.
- Instructions for coding agents (`AGENTS.md`).
