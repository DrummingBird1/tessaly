# 11. Platforms

One codebase runs on these platforms:

| Platform | Graphics API | Status |
|---|---|---|
| Windows 10 and 11 | Vulkan 1.3 (default) or Direct3D 12 | supported |
| Linux | Vulkan 1.3 | supported |
| macOS 13 and newer | Metal 3 | built in CI, not yet run on a Mac by the project |
| Android 11 (API 30) and newer | Vulkan 1.3 | supported, tested on the emulator |
| iOS 16 and newer | Metal 3 | built in CI, physics tested in the simulator; not yet rendered (see [iOS](#ios)) |

A game needs little code of its own for each platform. The `App` of
chapter 2 runs everywhere, because winit calls `resumed` when the platform
is ready for a window.

## Projects: games made in the editor

A game can also be made without Rust code of its own: scenes built in the
editor, with models, scripts and sounds. Such a folder is a *project*,
and `tessaly_runtime` creates, plays and packages projects:

```sh
cargo run --release -p tessaly_runtime -- new my_game --template 3d-starter
cargo run -p tessaly_editor -- my_game --open scenes/main.scene.ron
cargo run --release -p tessaly_runtime -- run my_game
cargo run --release -p tessaly_runtime -- package my_game --out dist/my_game
dist/my_game/my_game        # dist\my_game\my_game.exe on Windows
```

- `new <folder> [--template empty|3d-starter]` writes a manifest and
  `scenes/main.scene.ron` into a new or empty folder. The `3d-starter`
  scene has a camera, a sun, the ground and a crate that falls onto it;
  `empty` has no entities.
- `run <project> [--scene <scene>] [--frames N] [--backend <name>]
  [--screenshot out.png]` plays the project as the editor's Play mode
  does: physics, scripts, animation and audio. It looks through the
  scene's first camera (`tessaly::Camera`), or from the editor's starting
  view if the scene has none, and lights the scene with its
  `tessaly::Light`s and the default daylight. Scripts see the keyboard;
  Escape closes the game and F11 toggles full screen. `--screenshot`
  plays `--frames` frames (60 by default) offscreen and saves the last.
- `package <project> --out <folder>` checks that every scene loads and
  that the models, scripts and sounds they use are in the project, then
  writes a folder that runs on its own:

  ```text
  dist/my_game/
    my_game            the runtime, named after the game (my_game.exe on Windows)
    assets/            the project: tessaly.toml, scenes, models, scripts, sounds
  ```

  Started without arguments, the executable plays the game in `assets`;
  it takes the options of `run`. Files and folders whose names start with
  a dot, and the `target` folder, stay behind. The package's executable is
  a copy of the runtime that ran `package`, so package with a `--release`
  build. The output folder must be new or empty and outside the project.

A scene that uses a glTF model loads it more slowly than a cooked one
(chapter 4); `package` warns about each, so cook them with `tessaly_cook`
first.

### The manifest

Every project has a `tessaly.toml` at its root. A folder without one is
still played and packaged: its name is the folder's name and it starts
with `scenes/main.scene.ron`, or the first scene file found, and
`package` writes a manifest into the package.

```toml
name = "my_game"                       # required; names the executable
version = "0.1.0"                      # for players and stores; default 0.1.0
start_scene = "scenes/main.scene.ron"  # required; relative, forward slashes

[window]                               # optional
title = "My Game"                      # default: the name
width = 1280                           # inside of the window, logical pixels
height = 720
```

Unknown keys are an error, so a misspelled key is not silently ignored.
Paths are relative to the project, with forward slashes, and cannot leave
it. `tessaly::platform::Manifest` reads and writes the file, and
`tessaly::platform::Project` opens a project folder.

### Projects in your own code

`tessaly::play::ScenePlayer` is what `run` uses: it loads a scene and runs
the engine's systems on it each frame. A game written in Rust can start
from a project and add its own code around it:

```rust no_run
use tessaly::play::{PlayOptions, ScenePlayer};
use tessaly::platform::Project;

fn main() -> tessaly::Result<()> {
    let project = Project::open("my_game")?;
    let mut player = ScenePlayer::open(&project, None, &PlayOptions::default())?;
    loop {
        player.update(1.0 / 60.0);
        // Draw `player.world()` with `Models` and `SceneRenderer`
        // (chapter 5), from `player.camera()` with `player.lighting()`.
    }
}
```

### Packaged projects on each platform

- **Windows and Linux:** the package folder is the game. Zip it, or on
  Linux put it in a `.tar.gz`, an AppImage or a Flatpak. Players need what
  the sections below list.
- **macOS:** put the executable in an app bundle's `Contents/MacOS` and
  the `assets` folder in `Contents/Resources`, where the runtime also
  looks, then add an `Info.plist` and sign and notarize the bundle with
  Apple's tools.
- **Android and iOS:** the runtime does not package for phones. An app is
  built as in the sections below: Beacons' `examples/android_app.rs`
  shows the Android entry point, which can copy a project packed as its
  APK's assets to internal storage and play it with `ScenePlayer::open`.
  iOS is blocked, as its section says.

The executable contains Tessaly and the crates it is built from. Their
licenses (MIT, Apache-2.0 and similar) ask that their copyright notices
go with the game; ship them in a text file next to the executable.

## Where the files are

A game loads its scenes, models, sounds and scripts from its assets
directory. During development that is a folder in the project. Beacons
finds it with `env!("CARGO_MANIFEST_DIR")`. A shipped game is not run
from its source folder, so look next to the executable instead:

```rust no_run
use std::path::PathBuf;

/// `assets` next to the executable, or in the project folder during
/// development.
fn assets_dir() -> PathBuf {
    let shipped = std::env::current_exe()
        .ok()
        .and_then(|exe| Some(exe.parent()?.join("assets")))
        .filter(|dir| dir.is_dir());
    shipped.unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("assets"))
}

fn main() {
    println!("assets in {}", assets_dir().display());
}
```

For a packaged project, `tessaly::platform::packaged_project_dir()` finds
the `assets` folder in the same way, and in a macOS app bundle's
`Contents/Resources` too.

Cook models for the platform's GPUs (chapter 4): `--target desktop` for
Windows, Linux and macOS, and `--target mobile` for Android and iOS.

## Windows

```sh
cargo build --release
```

Ship `target/release/my_game.exe` with the `assets` folder next to it.
Players need a GPU driver with Vulkan 1.3 or Direct3D 12. Drivers from 2022
on have both. To open no console window, put this at the top
of `main.rs`:

```rust ignore
#![windows_subsystem = "windows"]
```

The game then logs nowhere unless it writes its log to a file.

`TESSALY_BACKEND=d3d12` or `Backend::D3d12` chooses Direct3D 12. A game can
offer the choice in its settings and pass it to `AnyDevice::new`. Debug
builds use the Direct3D 12 debug layer when the Windows optional feature
"Graphics Tools" is installed.

## Linux

```sh
cargo build --release
```

Building needs ALSA's development files (`libasound2-dev` on Debian and
Ubuntu). Players need the ALSA library (`libasound2`) and a Vulkan 1.3
driver, from Mesa or the GPU's vendor. Ship the executable with the
`assets` folder, for example in a `.tar.gz`, an AppImage or a Flatpak.

## macOS

```sh
cargo build --release
```

`Backend::Auto` renders with Metal there. Metal 3 needs Apple silicon, or
an Intel Mac whose GPU supports Metal 3. The engine's Metal shaders are
compiled from source when the game creates its pipelines, so building needs
only Xcode's command-line tools, for Jolt's C++.

To distribute a game, put the executable and the `assets` folder in an
`.app` bundle with an `Info.plist`, and sign and notarize it with Apple's
tools. Tessaly does not have a tool for macOS bundles yet. Note that the
project builds the Metal backend in CI, on GitHub's macOS runners, but has
not yet run it on a Mac of its own.

## Android

An Android game is a shared library that the system loads. Beacons shows
the whole setup:

- `apps/demo/examples/android_app.rs` holds the entry point,
  `android_main`. It starts logging, unpacks the assets and runs the same
  `App` as the desktop game.
- `apps/demo/Cargo.toml` declares the example as a `cdylib` and adds the
  Android settings for [cargo-apk](https://github.com/rust-mobile/cargo-apk):

```toml
[[example]]
name = "android_app"
crate-type = ["cdylib"]

[target.'cfg(target_os = "android")'.dependencies]
android_logger = "0.15"
winit = { version = "0.30", features = ["android-native-activity"] }

[package.metadata.android]
package = "org.tessaly.beacons"
apk_name = "beacons"
assets = "assets"
build_targets = ["aarch64-linux-android", "x86_64-linux-android"]

[package.metadata.android.sdk]
min_sdk_version = 30
target_sdk_version = 35

[[package.metadata.android.uses_feature]]
name = "android.hardware.vulkan.version"
required = true
version = 0x00403000
```

Build and run it on a phone or on the emulator:

```sh
rustup target add aarch64-linux-android x86_64-linux-android
cargo install cargo-apk
# ANDROID_HOME points to the SDK, ANDROID_NDK_ROOT to the NDK inside it.
cargo apk run -p tessaly_demo --example android_app --target aarch64-linux-android
adb logcat -s beacons
```

Building needs Ninja next to CMake, because Jolt Physics is built with the
NDK's CMake toolchain. With more than one device connected, pick one with
`adb -s <serial>`. [CONTRIBUTING.md](../../CONTRIBUTING.md#android) has the
details, and how to start the emulator with a GPU.

Things that differ on Android:

- **Assets.** cargo-apk packs the `assets` folder into the APK, where
  `std::fs` cannot read it. Beacons copies the files out to the app's
  internal storage when it starts (`AndroidApp::asset_manager()` and
  `internal_data_path()`) and loads them from there.
- **Pausing.** The system takes the window away when the player switches
  to another app. winit then calls `suspended`. Destroy the GPU device
  there, pause the game, and create everything again in `resumed`.
  Beacons' `app.rs` does this.
- **Touch.** Touches arrive as `WindowEvent::Touch`. Beacons draws a
  stick, a jump button and a pause button with the UI (chapter 10). Its
  `touch.rs` turns touches into the same input as the keyboard.
- **Validation.** The Vulkan validation layers are not packed into the
  app, so check rendering on the desktop.

## iOS

`tools/ios/bundle.sh` builds an app bundle for the simulator or for a
device, signed with your own identity. It builds `tessaly_render`'s
`ios_app` example, and the script shows how to package a game:

```sh
rustup target add aarch64-apple-ios aarch64-apple-ios-sim
tools/ios/bundle.sh --simulator --run
```

Scripts run in wasmtime's Pulley interpreter on iOS, because iOS forbids
generating code at run time.

CI builds the app for the simulator and for devices, runs the physics
tests in the simulator and launches the app there. The simulator's GPU
lacks Metal 3 or argument buffers tier 2, which the Metal backend needs,
so the app stops at creating the device there; it has not rendered on an
iPhone or iPad yet.

**Physics needs a patched binding for now.** The Rust binding of Jolt
Physics, `oxijolt-sys` 1.6, has no iOS targets, so a plain `cargo build
--target aarch64-apple-ios` of the `tessaly` crate, or of any game built on
it, stops in that crate's build script. `bundle.sh` builds with a patched
copy instead: `tools/ios/oxijolt-sys.sh` copies the locked version from
Cargo's registry into `target/oxijolt-sys-ios/`, applies
`tools/ios/oxijolt-sys-ios.patch` and prints the copy's path. Build a game
of your own the same way:

```sh
export IPHONEOS_DEPLOYMENT_TARGET=16.0
cargo build --target aarch64-apple-ios-sim \
    --config "paths=[\"$(tools/ios/oxijolt-sys.sh)\"]"
```

The copy replaces the registry's `oxijolt-sys` for that build only, and
`Cargo.lock` does not change. Jolt is compiled from source with CMake for
iOS, which takes a few minutes the first time. A game in a repository of
its own copies the script and the patch into its own `tools/ios/`. The
patch's header explains the change and has the text for proposing it to the
binding's authors; once a release of the binding supports iOS, the script
and the patch go away.

Next: [profiling](12-profiling.md).
