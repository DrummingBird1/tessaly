# The Tessaly guide

This guide explains how to make games and applications with Tessaly. It
starts from an empty folder and ends with a packaged game. The API
reference (`cargo doc --open -p tessaly`) has every type and function. This
guide shows how they fit together.

1. [Getting started](01-getting-started.md): what to install, and a new
   project that opens a window.
2. [A first game](02-first-game.md): a ball you roll into crates, in one
   file.
3. [The ECS](03-ecs.md): entities, components, queries, resources, events
   and systems.
4. [Scenes and assets](04-scenes-and-assets.md): RON scenes, editing them
   in the editor, glTF models and cooking them for the target platform.
5. [Rendering and materials](05-rendering.md): the scene renderer, the
   camera, lights, shadows, materials and your own passes.
6. [Physics](06-physics.md): rigid bodies, colliders, raycasts and
   collision events.
7. [Scripting](07-scripting.md): game logic in WebAssembly that you can
   change without rebuilding the game.
8. [Audio](08-audio.md): sounds on entities, 3D sound and the mixer.
9. [Animation](09-animation.md): playing and fading the animations of
   models, and skinning.
10. [UI and right-to-left text](10-ui.md): menus and HUDs, in any language.
11. [Platforms](11-platforms.md): building and packaging for Windows,
    Linux, macOS, Android and iOS.
12. [Profiling](12-profiling.md): finding where the time goes.
13. [Upgrading](13-upgrading.md): what the version numbers promise, and
    the move from 0.1 to 1.0.

Beacons, the demo game in [`apps/demo`](../../apps/demo), uses most of what
this guide covers. Read its code next to the guide.

The Rust examples in chapters 1 and 3 to 13 run as tests of the `tessaly`
crate (`cargo test -p tessaly --doc`). Chapter 2's code is the example
[`crates/tessaly/examples/first_game.rs`](../../crates/tessaly/examples/first_game.rs),
and a test checks that the chapter quotes it exactly. If an example here
does not work, that is a bug: please
[open an issue](https://github.com/solvaris-studio/tessaly/issues).
