# Releasing

Only the project lead publishes releases. This is the checklist.

Two workflows do the building. `.github/workflows/release.yml` builds the
downloads and drafts the GitHub release when a tag `v*` is pushed, and
`.github/workflows/pages.yml` publishes the website (the landing page in
`site/` and the guide, built with mdBook from `book.toml`). Neither
publishes crates or makes the release public: those steps stay manual.

## Once, before the first release

1. **Pages.** In the repository's Settings, under Pages, set the source to
   "GitHub Actions". Then, under Environments, `github-pages`, add a
   deployment rule for tags matching `v*`: by default the environment
   accepts only `main`, and the website deploys from release tags.
2. **The Android signing key.** Android updates an installed app only from
   an APK signed with the same key, so every release must use one key.
   Create it once, keep it and its password safe outside the repository,
   and store it in the repository's Actions secrets:

   ```sh
   keytool -genkeypair -keystore beacons-release.keystore -alias beacons \
     -keyalg RSA -keysize 4096 -validity 10000 -dname "CN=Tessaly"
   base64 -w0 beacons-release.keystore | gh secret set ANDROID_RELEASE_KEYSTORE
   gh secret set ANDROID_RELEASE_KEYSTORE_PASSWORD
   ```

   Without these secrets the release workflow signs the APK with a
   throwaway key and warns.
3. **Discussions.** Enable GitHub Discussions: the issue chooser sends
   questions there (`.github/ISSUE_TEMPLATE/config.yml`).

## Before the release

1. Every milestone exit criterion for the release passes in CI.
2. `CHANGELOG.md` describes the release, under a heading `## <version>`
   followed by the date, for example `## 1.0.0 (2026-12-20)`. The release
   workflow takes the release notes from this section and stops if it is
   missing.
3. The version in `[workspace.package]` in `Cargo.toml` and in
   `[workspace.dependencies]` matches the release. The release workflow
   stops if the tag does not match it.
4. Every library crate packages and its package builds. The applications
   in `apps/` set `publish = false` and are left out; two of them depend
   on `tessaly` by path alone, which packaging refuses:

   ```sh
   cargo package --workspace --locked --exclude tessaly_cook --exclude tessaly_demo \
     --exclude tessaly_editor --exclude tessaly_runtime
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
7. Run the release workflow as a dry run on `main` (Actions, "Release",
   "Run workflow"). It builds everything the tag will build and uploads it
   as workflow artifacts, without drafting a release. Try the editor and
   Beacons from them on each platform you have.

## Publishing

1. Tag the merge commit on `main` and push the tag:

   ```sh
   git tag -s v1.0.0 -m "Tessaly 1.0.0"
   git push origin v1.0.0
   ```

2. The release workflow builds the editor, Beacons, the cooker and the
   runtime (once `apps/runtime` is implemented) for Windows x86_64, Linux
   x86_64 and macOS arm64, and Beacons' APK for Android arm64. It writes
   `SHA256SUMS.txt`, attests the build provenance of every file and drafts
   a GitHub release titled "Tessaly <version>" with the changelog section
   as its notes. A version with a hyphen (`1.1.0-rc.1`) is marked as a
   pre-release. Rerunning the workflow updates the draft; it never changes
   a published release.
3. Check the draft: the notes, the files, and that the programs start.
   `gh attestation verify <file> --repo DrummingBird1/tessaly` checks a
   file's provenance.
4. Publish the crates to crates.io from the tagged commit. `cargo publish`
   publishes them in dependency order, ending with `tessaly`:

   ```sh
   cargo publish --workspace --locked --exclude tessaly_cook --exclude tessaly_demo \
     --exclude tessaly_editor --exclude tessaly_runtime
   ```

   `tessaly_platform` is still a placeholder that contains only
   documentation. Publishing it reserves its name; add `--exclude
   tessaly_platform` to publish only working code.
5. Publish the GitHub release (the "Publish release" button of the draft).
6. The website workflow deploys the landing page and the guide to GitHub
   Pages when the tag is pushed. If Pages was not ready then, run it again
   from Actions ("Website", "Run workflow") on the tag.
7. Submit the package-manager manifests: the release workflow's artifact
   `release-notes-and-manifests` has them filled in, and
   `packaging/README.md` explains each.

## After the release

- Start a new "Unreleased" section in `CHANGELOG.md`.
- Add a development log entry.
