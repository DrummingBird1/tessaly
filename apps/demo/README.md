# Beacons

A small game made with Tessaly's public API ([RFC 0016](../../docs/rfcs/0016-demo-game.md)).
A robot walks a floating island at dusk and lights five beacons. The game
is being built in steps; today the island, the robot, the crates and the
camera work.

```sh
cargo run -p tessaly_demo
```

| Key | Does |
|---|---|
| W, A, S, D or the arrows | walk |
| the mouse with a button held, or Q and E | turn the camera |
| Space | jump |
| Escape | quit |

`--backend vulkan|d3d12` chooses the graphics API, `--frames N` closes the
game after N frames, and `--screenshot out.png` plays two seconds without
a window and saves the last frame.

## Assets

Every model and the island are written by code, in
[`tools/generate.rs`](tools/generate.rs), and licensed like the rest of
the repository. After changing it, write them again:

```sh
cargo run -p tessaly_demo --bin generate
```

The island is a RON scene, `assets/scenes/island.scene.ron`, which the
editor opens:

```sh
cargo run -p tessaly_editor -- apps/demo/assets --open scenes/island.scene.ron
```

The game uses only the `tessaly` crate. Anything it needs that `tessaly`
does not offer is a gap in the public API, and is fixed there.
