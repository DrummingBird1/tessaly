# Tessaly editor

The editor of [Tessaly](https://github.com/solvaris-studio/tessaly), an
open-source game and application engine written in Rust. It opens a
project folder and edits the scenes in it, with a hierarchy, an inspector,
an asset list, undo and redo, and Play, which runs physics and scripts
without changing the saved scene.

Open the sample project that comes with it:

```sh
tessaly_editor demo --open scenes/demo.scene.ron
```

Right-drag in the viewport to orbit, middle-drag to pan, scroll to zoom
and press F to frame the selection.

## Requirements

- Windows 10 or 11 with a GPU driver for Vulkan 1.3 or Direct3D 12 and the
  Microsoft Visual C++ Redistributable (most PCs have it already)
  (`--backend d3d12` or `TESSALY_BACKEND=d3d12` selects Direct3D 12).
- Linux with a Vulkan 1.3 driver (Mesa or the GPU vendor's) and ALSA
  (`libasound2`).
- macOS 13 or newer on Apple silicon (Metal 3). The binary is not
  notarized yet: if macOS refuses to open it, run
  `xattr -d com.apple.quarantine tessaly_editor` in this folder.

## Learn more

- The guide: https://solvaris-studio.github.io/tessaly/guide/
- The API reference: https://docs.rs/tessaly
- Questions and bugs: https://github.com/solvaris-studio/tessaly

Tessaly is licensed under either of the MIT license (`LICENSE-MIT`) or the
Apache License 2.0 (`LICENSE-APACHE`), at your option.
`THIRD-PARTY-LICENSES.html` lists the licenses of the libraries built into
the program.
