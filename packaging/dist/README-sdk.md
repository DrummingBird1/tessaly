# Tessaly

The tools of [Tessaly](https://github.com/solvaris-studio/tessaly), an
open-source game and application engine written in Rust, in one folder:

| Program | What it does |
|---|---|
| `tessaly_editor` | Edits the scenes of a project, with a hierarchy, an inspector, an asset list, undo and redo, and Play, which runs physics and scripts without changing the saved scene |
| `tessaly_runtime` | Creates, runs and packages games |
| `tessaly-cook` | Turns a glTF scene into a cooked `.tscene` file that loads quickly |

## Make a game

```sh
tessaly_runtime new my_game --template 3d-starter   # a new game project
tessaly_editor my_game                              # edit it
tessaly_runtime run my_game                         # play it
tessaly_runtime package my_game --out my_game-dist  # package it for players
```

Or open the sample project that comes with the editor:

```sh
tessaly_editor demo --open scenes/demo.scene.ron
```

In the editor, right-drag in the viewport to orbit, middle-drag to pan,
scroll to zoom and press F to frame the selection.

Cook a model exported from a 3D program:

```sh
tessaly-cook scene.gltf scene.tscene                   # desktop GPUs: BC formats
tessaly-cook scene.gltf scene.tscene --target mobile   # phones: ASTC 4x4
tessaly-cook scene.gltf scene.tscene --target none     # uncompressed, no GPU needed
```

Every program prints its options with `--help`.

## Requirements

- Windows 10 or 11 with a GPU driver for Vulkan 1.3 or Direct3D 12 and the
  Microsoft Visual C++ Redistributable (most PCs have it already)
  (`--backend d3d12` or `TESSALY_BACKEND=d3d12` selects Direct3D 12). The
  programs are not signed yet: if SmartScreen warns, choose More info, then
  Run anyway.
- Linux with a Vulkan 1.3 driver (Mesa or the GPU vendor's) and ALSA
  (`libasound2`).
- macOS 13 or newer on Apple silicon (Metal 3). The programs are not
  notarized yet: if macOS refuses to open them, run
  `xattr -dr com.apple.quarantine .` in this folder.

## Learn more

- The guide: https://solvaris-studio.github.io/tessaly/guide/
- The API reference, for writing games in Rust: https://docs.rs/tessaly
- Questions and bugs: https://github.com/solvaris-studio/tessaly

Tessaly is licensed under either of the MIT license (`LICENSE-MIT`) or the
Apache License 2.0 (`LICENSE-APACHE`), at your option.
`THIRD-PARTY-LICENSES.html` lists the licenses of the libraries built into
the programs.
