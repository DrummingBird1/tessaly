# Instructions for coding agents

This file is for AI coding agents working on Tessaly. Human contributors should
read [CONTRIBUTING.md](CONTRIBUTING.md); everything there applies to agents too.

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
cargo run -p tessaly_rhi_vulkan --example clear_screen -- --frames 300
```

The `clear_screen` example exits with code 1 if the Vulkan validation layers
reported errors. If overlays (OBS, Steam, RivaTuner and similar) cause false
errors, run it with `VK_LOADER_LAYERS_DISABLE="~implicit~"`. Report which commands
you ran and what you could not verify.
