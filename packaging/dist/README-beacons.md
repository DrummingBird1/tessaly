# Beacons

A small game made with [Tessaly](https://github.com/solvaris-studio/tessaly),
an open-source game and application engine written in Rust. A robot walks
a floating island at dusk and lights five beacons; each lit beacon raises
the bridge to the next part of the island.

Start it with `beacons` (Linux and macOS) or `beacons.cmd` (Windows), which
runs the game with the `assets` folder next to it. Every model, sound and
the island itself were made by code and are licensed like the engine.

| Key | Does |
|---|---|
| W, A, S, D or the arrows | walk |
| the mouse with a button held, or Q and R | turn the camera |
| Space | jump |
| E | light a beacon next to the robot |
| Escape | pause |

The menus are in English, Hebrew and Arabic: `beacons --language he` or
`--language ar` starts in another language, and the settings menu switches
it while playing.

## Requirements

- Windows 10 or 11 with a GPU driver for Vulkan 1.3 or Direct3D 12 and the
  Microsoft Visual C++ Redistributable (most PCs have it already)
  (`--backend d3d12` selects Direct3D 12).
- Linux with a Vulkan 1.3 driver (Mesa or the GPU vendor's) and ALSA
  (`libasound2`).
- macOS 13 or newer on Apple silicon (Metal 3). The binary is not
  notarized yet: if macOS refuses to open it, run
  `xattr -d com.apple.quarantine tessaly_demo` in this folder.
- Android 11 or newer with Vulkan 1.3: install the APK from the same
  release.

The source code of the game is in `apps/demo` of the repository, and the
guide that explains it is at https://solvaris-studio.github.io/tessaly/guide/.

Tessaly and Beacons are licensed under either of the MIT license
(`LICENSE-MIT`) or the Apache License 2.0 (`LICENSE-APACHE`), at your
option. `THIRD-PARTY-LICENSES.html` lists the licenses of the libraries
built into the game.
