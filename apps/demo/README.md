# Beacons

A small game made with Tessaly's public API ([RFC 0016](../../docs/rfcs/0016-demo-game.md)).
A robot walks a floating island at dusk and lights five beacons; each lit
beacon raises the bridge to the next part of the island. The game is being
built in steps: touch controls, the animated robot and the mobile builds
are still to come.

```sh
cargo run -p tessaly_demo
```

| Key | Does |
|---|---|
| W, A, S, D or the arrows | walk |
| the mouse with a button held, or Q and R | turn the camera |
| Space | jump |
| E | light a beacon next to the robot |
| Escape | pause |

The menus, the HUD and the settings are in English, Hebrew and Arabic;
`--language en|he|ar` picks one at start. `--backend vulkan|d3d12`
chooses the graphics API, `--frames N` closes the game after N frames,
and `--screenshot out.png` walks to the first beacon without a window,
lights it and saves the last frame, with the HUD or the menu that
`--screen title|paused|settings` names.

## Playing as a test

`--replay tests/walkthrough.ron` plays recorded input without a window
and exits with code 1 unless the beacons the recording expects were lit;
the tests and CI play the whole game this way. `--record file.ron` records
your own game. After changing the island, write the walkthrough again:

```sh
cargo test -p tessaly_demo -- --ignored record
```

## Assets

Every model, sound and the island are written by code, in
[`tools/generate.rs`](tools/generate.rs), and licensed like the rest of
the repository. After changing it, write them again:

```sh
cargo run -p tessaly_demo --bin generate
```

## The beacon script

What a beacon does when the robot lights it is a WebAssembly script,
[`scripts/beacon`](scripts/beacon/src/lib.rs): it swaps the beacon's
model, plays its chime, marks its `beacons::Beacon` component lit and
raises the bridge with the same number. After changing it, build it again
(a test fails until you do):

```sh
rustup target add wasm32-unknown-unknown
cargo run -p tessaly_demo --bin build_scripts
```

The island is a RON scene, `assets/scenes/island.scene.ron`, which the
editor opens:

```sh
cargo run -p tessaly_editor -- apps/demo/assets --open scenes/island.scene.ron
```

The game uses only the `tessaly` crate. Anything it needs that `tessaly`
does not offer is a gap in the public API, and is fixed there.
