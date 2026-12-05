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

6. For 1.0 only: remove the deprecated error aliases that RFC 0015 kept
   until 1.0 (`AssetError`, `DecodeError`, `WatchError`, `HierarchyError`,
   `ReflectError`, `SceneError`, `PhysicsError`, `ScriptError` and
   `FontError`), as the migration guide in `docs/guide/13-upgrading.md`
   says.

## Publishing

1. Tag the merge commit on `main`: `git tag -s v0.1.0` and push the tag.
2. Publish the crates to crates.io with `cargo publish --workspace`, which
   publishes them in dependency order, ending with `tessaly`. The
   applications in `apps/` set `publish = false` and are not published.
3. Create a GitHub release from the tag, with the changelog section as its
   notes.

`tessaly_platform` is still a placeholder that contains only
documentation. Publishing it reserves its name; leave it out (`--exclude
tessaly_platform`) to publish only working code.

## After the release

- Start a new "unreleased" section in `CHANGELOG.md`.
- Add a development log entry.
