# Instructions for coding agents

This file is for AI coding agents working on Tessaly. Human contributors should
read [CONTRIBUTING.md](CONTRIBUTING.md); everything there applies to agents too.

<!-- BEGIN core-rules v2 (generated from the shared core-rules.md; do not edit by hand) -->

## Core rules (apply to every agent)

- Read this file first. If `HANDOFF.local.md` or `NOTES.local.md` exist next to it, read them too (local only, not in git).
- Never push, force-push or create remotes unless the owner explicitly asks. Work on a branch named `agent/<tool>-<topic>`; merge to `main` only through a pull request.
- Never commit or print secrets (`.env`, keys, tokens). Keep personal paths, emails and private repo names out of tracked files.
- Package managers: JavaScript uses the one the repo's lockfile shows (`npm` for `package-lock.json`, otherwise `pnpm`), Python uses `uv`. Do not switch without being asked.
- Dev servers listen on `127.0.0.1` only, unless the owner asks otherwise.
- Do not delete or overwrite user data. Move it to an archive folder or ask first, and do a dry run before bulk changes.
- Make the smallest change that solves the task. Run this project's own check and test commands (see Run and Test in this file) and say what you ran and what you could not verify.
- If you have no access to the repository (a chat-only agent), return a unified diff or complete files, and list what the owner should verify.

<!-- END core-rules -->

## Project

Tessaly is an open-source game and application engine in Rust. Read
[docs/ROADMAP.md](docs/ROADMAP.md) for the current milestone and
[docs/adr](docs/adr/README.md) before changing anything architectural. Do not
contradict an accepted ADR; propose a new one instead.

## Rules

- This repository is public. Never commit local paths, personal data, email
  addresses, secrets or names of private repositories. Personal notes go in
  `*.local.md` files, which git ignores.
- Do not push, force-push or create remotes unless the project lead asks.
  Work on a branch named `agent/<tool>-<topic>` and merge through a pull request.
- Every commit is signed off (`git commit -s`).
- Make the smallest change that solves the task.
- Every `unsafe` block needs a `// SAFETY:` comment explaining why it is sound.

## Commands

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo doc --workspace --no-deps        # RUSTDOCFLAGS="-D warnings"
cargo deny check
cargo bench -p tessaly_ecs -p tessaly_jobs -p tessaly_math -p tessaly_assets -p tessaly_physics -p tessaly_audio -p tessaly_anim --bench '*'
cargo run -p tessaly_rhi_vulkan --example clear_screen -- --frames 300
cargo run -p tessaly_render --example triangle -- --frames 300
cargo run -p tessaly_render --example textured_mesh -- --frames 300
cargo run -p tessaly_render --example cube_field -- --frames 300
cargo run -p tessaly_render --example pbr -- --frames 300
cargo run -p tessaly_render --example atrium -- --frames 300
cargo run -p tessaly_render --example physics -- --frames 300
cargo run -p tessaly_render --example pbr -- --frames 300 --backend d3d12   # Windows; see CONTRIBUTING.md
cargo run -p tessaly_render --features hot-reload --example viewer -- scene.gltf --watch   # reloads scene and shaders
cargo run --release -p tessaly_render --example viewer -- assets/sponza.tscene --eye -10,2,-0.5 --look-at 10,4,0 --screenshot sponza.png   # Sponza; see CONTRIBUTING.md
cargo run --release -p tessaly_render --features tracy --example atrium   # Tracy; see docs/PROFILING.md
cargo clippy -p tessaly_render --all-targets --target aarch64-linux-android -- -D warnings
cargo apk run -p tessaly_render --example android_app --target x86_64-linux-android  # emulator; see CONTRIBUTING.md
tools/ios/bundle.sh --simulator --run   # macOS only; see CONTRIBUTING.md
cargo run -p tessaly_editor -- apps/editor/demo --open scenes/demo.scene.ron --frames 300
cargo run -p tessaly_editor -- apps/editor/demo --open scenes/demo.scene.ron --frames 300 --backend d3d12   # Windows
cargo run -p tessaly_editor -- apps/editor/demo --open scenes/demo.scene.ron --screenshot editor.png   # offscreen
cargo run -p tessaly_demo -- --frames 300   # the demo game; --screenshot demo.png draws offscreen
cargo run -p tessaly_demo --bin generate   # after editing apps/demo/tools/generate.rs
cargo run -p tessaly_demo -- --replay apps/demo/tests/walkthrough.ron   # plays the whole game; exit 1 if it fails
cargo run -p tessaly_audio --example loopback_check   # Windows: records the sound card and checks two test tones
cargo run -p tessaly_script --example build_scripts   # after editing scripts or the WIT; needs the wasm32-unknown-unknown target
cargo run -p tessaly_shader -- build crates/tessaly_render/shaders   # after editing .slang files
cargo run -p tessaly_cook -- in.gltf out.tscene   # cook a glTF scene; --target desktop|mobile|none
```

Image tests (`cargo test -p tessaly_render`) skip without a Vulkan 1.3 GPU; set
`TESSALY_REQUIRE_GPU=1` to make that an error. Set `TESSALY_BACKEND=d3d12` to run them on Direct3D 12 (Windows).
Regenerate references with
`TESSALY_UPDATE_REFERENCES=1` only for intended rendering changes, and look at
the new images before committing them.

The examples exit with code 1 if the Vulkan validation layers
reported errors. If overlays (OBS, Steam, RivaTuner and similar) cause false
errors, run it with `VK_LOADER_LAYERS_DISABLE="~implicit~"`. Report which commands
you ran and what you could not verify.
