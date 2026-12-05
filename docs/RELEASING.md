# Releasing

Only the project lead publishes releases. This is the checklist.

## Before the release

1. Every milestone exit criterion for the release passes in CI.
2. `CHANGELOG.md` describes the release, with the date instead of
   "unreleased".
3. The version in `[workspace.package]` in `Cargo.toml` and in
   `[workspace.dependencies]` matches the release.
4. Every crate packages and its package builds:

   ```sh
   cargo package --workspace --locked
   ```

5. The release's format fixtures are written and committed, so later
   releases test that they still load its files (RFC 0015):

   ```sh
   cargo test -p tessaly --test formats -- --ignored write
   ```

   This writes `crates/tessaly/tests/formats/<version>/`. Never edit or
   delete an earlier release's folder: a change that breaks one is a
   breaking change.

   If the release changes the version of the WIT package
   (`crates/tessaly_script/wit/tessaly.wit`), copy
   `crates/tessaly_script/scripts/compiled/test_script.wasm` into
   `crates/tessaly_script/tests/interface/<WIT version>/`, so later releases
   test that scripts built against it still run. Within 1.x the package
   only gains interfaces with new versions; it never changes or drops one.

## Publishing

1. Tag the merge commit on `main`: `git tag -s v0.1.0` and push the tag.
2. Publish the crates to crates.io in dependency order. With a recent Cargo,
   `cargo publish --workspace` orders them itself. Otherwise publish
   `tessaly_core`, `tessaly_math`, `tessaly_jobs`, `tessaly_assets`,
   `tessaly_ecs`, `tessaly_rhi`, `tessaly_rhi_vulkan`, `tessaly_rhi_d3d12`,
   `tessaly_rhi_metal`, `tessaly_shader`,
   `tessaly_render`, then `tessaly`, then the placeholder crates and the
   applications.
3. Create a GitHub release from the tag, with the changelog section as its
   notes.

Placeholder crates (such as `tessaly_physics`) contain only documentation.
Publishing them reserves their names; leave them out to publish only working
code.

## After the release

- Start a new "unreleased" section in `CHANGELOG.md`.
- Add a development log entry.
