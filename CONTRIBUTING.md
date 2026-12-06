# Contributing to Tessaly

Thank you for helping. This document explains how changes get into Tessaly.

## Before you start

- **Small changes** (bug fixes, documentation, tests, small features inside one
  crate): open a pull request directly. For anything that takes more than a day
  of work, open an issue first so nobody duplicates it.
- **Large changes** (new subsystems, public API changes across crates, new
  dependencies in core crates, changes to an accepted ADR): write an
  [RFC](docs/rfcs/README.md) first.
- Architecture decisions are recorded in [docs/adr](docs/adr/README.md). Read
  the ones that touch your area before you start.

## Developer Certificate of Origin (DCO)

Every commit must be signed off. By adding the line

```text
Signed-off-by: Your Name <your.email@example.com>
```

you certify the [Developer Certificate of Origin 1.1](https://developercertificate.org/):
that you wrote the change or otherwise have the right to submit it under the
project's licenses. `git commit -s` adds the line for you. There is no separate
contributor license agreement. CI rejects pull requests with commits that are
not signed off.

## The quality bar

A pull request is merged only when all of the following pass. CI runs them on
Windows, Linux and macOS.

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo doc --workspace --no-deps          # with RUSTDOCFLAGS="-D warnings"
cargo deny check
```

In addition:

- **`unsafe` is documented.** Every `unsafe` block has a `// SAFETY:` comment
  that explains why it is sound. Clippy enforces this
  (`undocumented_unsafe_blocks`).
- **Rendering is validation-clean.** Examples and tests that use the GPU must run
  without errors from the Vulkan validation layers (see below).
- **New behavior has tests.** Rendering features get image-comparison tests
  (`crates/tessaly_render/tests/image_compare.rs`).
- **Performance-sensitive code has benchmarks**, and a pull request must not
  regress them without a reason. The benchmarks use criterion and live in each
  crate's `benches` directory. On every pull request, CI runs them on the base
  branch and on the pull request, and annotates changes slower by more than
  10% (shared runners are noisy, so this warns rather than fails). To compare
  locally:

  ```sh
  cargo bench -p tessaly_ecs --bench '*' -- --save-baseline before
  # make the change
  cargo bench -p tessaly_ecs --bench '*' -- --baseline before
  ```
- **Unsafe code without the GPU runs under Miri.** CI runs
  `cargo +nightly miri test` for `tessaly_jobs`; add a crate there when it
  gains `unsafe`.
- **Breaking changes are listed.** CI runs `cargo-semver-checks` against the
  base branch and writes the API breaks it finds to the job summary. Until
  1.0 it only reports; note each break under "Breaking changes" in
  `CHANGELOG.md`.
- **Public items are documented.** `missing_docs` is on for every crate.
- **Every crate's front page shows an example.** The crate documentation in
  `lib.rs` says what the crate is for and has a short example that runs as
  a doc test (or compiles, with `no_run`, when it needs a GPU or a tool).
- **The guide stays true.** A change to something that
  [the guide](docs/guide/README.md) shows updates the guide too. Its Rust
  examples run as doc tests of the `tessaly` crate, and chapter 2 quotes
  `crates/tessaly/examples/first_game.rs`, which a test compares.

- **Public items are documented and debuggable.** The workspace denies
  `missing_docs` and `missing_debug_implementations` (RFC 0015), so every
  public item has rustdoc and every public type implements `Debug`.

## Running the Vulkan examples with validation

Install the [Vulkan SDK](https://vulkan.lunarg.com/). Debug builds enable the
`VK_LAYER_KHRONOS_validation` layer automatically when it is installed, and the
examples exit with an error code if it reported anything.

```sh
cargo run -p tessaly_rhi_vulkan --example clear_screen -- --frames 300
```

**Overlays can cause false errors.** Screen recorders and game overlays
(for example OBS, Steam, RivaTuner or Medal) install implicit Vulkan layers that
change the swapchain before the validation layer sees it. If you see validation
errors about usage flags your code never set, run without implicit layers:

```sh
VK_LOADER_LAYERS_DISABLE="~implicit~" cargo run -p tessaly_rhi_vulkan --example clear_screen -- --frames 300
```

## Running on Direct3D 12

On Windows the examples, the image tests and the editor can also run on
Direct3D 12. Choose the backend with `--backend d3d12` or with the
`TESSALY_BACKEND` environment variable (`auto`, `vulkan` or `d3d12`):

```sh
cargo run -p tessaly_render --example pbr -- --frames 300 --backend d3d12
TESSALY_BACKEND=d3d12 cargo test -p tessaly_render --test image_compare
```

Debug builds turn on the Direct3D 12 debug layer when it is installed (the
Windows optional feature "Graphics Tools"), and the examples exit with an
error code if it reported an error. `TESSALY_D3D12_WARP=1` runs on WARP, the
software adapter, which needs no GPU. Shader hot reload works on Vulkan only.

**Driver present hooks can cause false errors.** Some GPU drivers and capture
tools hook `Present` and record their own work on the swapchain images. The
debug layer then reports resource-state mismatches on the swapchain images in
the first frames, together with `ID3D12CommandQueue::Wait` and
`SetEventOnCompletion` warnings for fence value 0, which Tessaly never issues.
Run the same command with `TESSALY_D3D12_WARP=1`: if the errors go away there,
they come from the hook, not from the engine.

## Running on Metal

On macOS and iOS the engine renders with Metal 3, which `--backend auto`
picks there; `TESSALY_BACKEND=vulkan` still selects Vulkan for anyone who
installs MoltenVK. The device needs argument buffers tier 2: Apple silicon,
and Intel Macs whose GPU supports Metal 3. Shaders are compiled from the
checked-in Metal source when a pipeline is created, so building needs no
Xcode tools. `MTL_DEBUG_LAYER=1` turns on Metal's API validation.

The project lead develops on Windows, so Metal is checked in CI: the job
"Metal shaders and device (macOS)" compiles the shaders with Apple's
compiler, lints the backend for iOS and runs the image tests on the macOS
runner's GPU when it has Metal 3. With an Apple-silicon Mac:

```sh
cargo run -p tessaly_render --example pbr -- --frames 300
TESSALY_BACKEND=metal cargo test -p tessaly_render --test image_compare
```

## The standard test scene

Sponza, from the Khronos glTF sample assets, is the scene for checking the
renderer at scale. Its license does not allow redistributing it here, so
download it into `assets/`, which git ignores:

```sh
git clone --depth 1 --filter=blob:none --sparse   https://github.com/KhronosGroup/glTF-Sample-Assets.git assets/khronos-samples
git -C assets/khronos-samples sparse-checkout set Models/Sponza
```

Walk through it, cook it, or save an image of it without opening a window:

```sh
SPONZA=assets/khronos-samples/Models/Sponza/glTF/Sponza.gltf
cargo run --release -p tessaly_render --example viewer -- $SPONZA --eye -10,2,-0.5 --look-at 10,4,0
cargo run --release -p tessaly_cook -- $SPONZA assets/sponza.tscene
cargo run --release -p tessaly_render --example viewer -- assets/sponza.tscene --eye -10,2,-0.5 --look-at 10,4,0 --screenshot sponza.png
```

Every render example takes `--screenshot out.png`: it draws 60 frames
offscreen (or `--frames N`) at 1600×900 and saves the last one.

## Image tests and shaders

The tests in `crates/tessaly_render/tests/image_compare.rs` render scenes
offscreen and compare them with the PNG files in `tests/reference`. They are
skipped on machines without a Vulkan 1.3 GPU; CI runs them on Lavapipe. When a
rendering change is intended, regenerate the references, look at them, and
commit them with the change:

```sh
TESSALY_UPDATE_REFERENCES=1 cargo test -p tessaly_render --test image_compare
```

Shaders are written in Slang and checked in together with their compiled
SPIR-V (for Vulkan), DXIL (for Direct3D 12) and Metal Shading Language source
(for Metal), so building Tessaly does not need the Slang compiler. After editing a `.slang` file, recompile with
`slangc` from the Vulkan SDK (or set `TESSALY_SLANGC` to its path); a test
fails if you forget:

```sh
cargo run -p tessaly_shader -- build crates/tessaly_render/shaders
```

`slangc` compiles DXIL with the DXC compiler (`dxcompiler.dll`), which the
Vulkan SDK installs next to it. Without DXC, add `--no-dxil` and say in the
pull request that the DXIL still needs rebuilding. `--no-msl` skips the Metal
output the same way. CI compiles the Metal source with Apple's `metal`
compiler for macOS and iOS, so a shader that Slang accepts but Metal rejects
fails there.

## Android

The `android_app` example packages the example scenes as one Android app; a
tap switches between them. It starts in the atrium, where dragging on the
left half of the screen walks and dragging on the right half looks around.
The scenes compress their textures to ASTC where the GPU supports it. Building it needs the Android SDK
and NDK, the Rust targets, `cargo-apk`, and Ninja next to CMake (Jolt Physics is
built for Android with the NDK's CMake toolchain and the Ninja generator):

```sh
rustup target add aarch64-linux-android x86_64-linux-android
cargo install cargo-apk
# ANDROID_HOME points to the SDK, ANDROID_NDK_ROOT to the NDK inside it.
cargo apk run -p tessaly_render --example android_app --target aarch64-linux-android  # phone
cargo apk run -p tessaly_render --example android_app --target x86_64-linux-android   # emulator
adb logcat -s tessaly
```

The device needs Vulkan 1.3. The emulator provides it with `-gpu host`. The
log reports the GPU and, every 600 frames, the number of frames drawn. The
validation layers are not packaged into the app, so Android runs are not
validated.

A debug APK with debug info is over 100 MB, which can exceed the emulator's
free storage (`INSTALL_FAILED_INSUFFICIENT_STORAGE`). Building without debug
info gives an APK of a few megabytes:

```sh
CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_DEV_STRIP=debuginfo cargo apk run -p tessaly_render --example android_app --target x86_64-linux-android
```

The demo game, Beacons, is an Android app of its own, played with touch
controls. Its assets are packaged into the APK and copied to the app's
storage when it starts:

```sh
cargo apk run -p tessaly_demo --example android_app --target x86_64-linux-android   # emulator
adb logcat -s beacons
```

With a phone connected as well as the emulator, `cargo apk run` may pick
either; build with `cargo apk build` and install with `adb -s <serial>
install target/debug/apk/examples/beacons.apk` to choose.

The image tests also run on a device or the emulator, which is how ASTC
decoding is checked on a desktop machine (desktop GPUs have no ASTC; the
emulator emulates it). Build the test binary with the NDK's clang as linker,
copy it to the device and run it there:

```sh
# NDK_BIN is the NDK's toolchains/llvm/prebuilt/<host>/bin directory; on
# Windows the linker is the .cmd file.
CARGO_TARGET_X86_64_LINUX_ANDROID_LINKER=$NDK_BIN/x86_64-linux-android35-clang   cargo test -p tessaly_render --test image_compare --target x86_64-linux-android --no-run
adb push target/x86_64-linux-android/debug/deps/image_compare-<hash> /data/local/tmp/image_compare
adb shell "cd /data/local/tmp && chmod +x image_compare && TESSALY_REQUIRE_GPU=1 ./image_compare compressed astc --nocapture"
```

Tests that compare against reference images look for them at the path they
were built from, which the device does not have, so the command above filters
for the tests that need no references.


## iOS

The `ios_app` example is the same app for iPhone and iPad, rendering with
Metal. `tools/ios/bundle.sh` builds it and wraps it into an app bundle; it
runs on a Mac with Xcode's command-line tools:

```sh
rustup target add aarch64-apple-ios aarch64-apple-ios-sim
tools/ios/bundle.sh --simulator --run                # build, install and run in the simulator
tools/ios/bundle.sh --sign "Apple Development: ..." --profile app.mobileprovision   # for a device
```

Devices need an A13 chip or newer, iOS 16 or newer, and the developer's
own signing identity and provisioning profile; the script prints the app's
path and leaves installing it to `xcrun devicectl` or Xcode. Scripts run in
wasmtime's Pulley interpreter on iOS, because iOS does not let apps write
machine code at run time.

`oxijolt-sys` 1.6, the Jolt Physics binding, has no iOS targets, so the
script builds with a patched copy of it that `tools/ios/oxijolt-sys.sh`
makes in `target/` (see the header of `tools/ios/oxijolt-sys-ios.patch`).
Building for iOS without the script stops in that crate's build script.

The project's CI builds the app for the simulator and for devices, runs
the physics tests in the simulator and launches the app there. The
simulator's GPU lacks what the Metal backend needs, so the app draws
nothing in CI; nothing installs it on a phone.

## Commit and pull request style

- Keep pull requests focused on one change.
- Write commit messages in the imperative mood ("Add swapchain recreation"),
  with a short summary line and a body that explains why.
- Update documentation and the relevant ADR in the same pull request when your
  change affects them.

## Code of Conduct

Everyone taking part follows the [Code of Conduct](CODE_OF_CONDUCT.md).
