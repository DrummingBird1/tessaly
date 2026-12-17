# RFC 0015: A stable public API under semantic versioning

- **Status:** Accepted (2026-12-04)
- **Author(s):** Tessaly contributors
- **Pull request:** [#41](https://github.com/solvaris-studio/tessaly/pull/41)

## Summary

Before 1.0, make the public API consistent in one round of breaking
changes, then promise semantic versioning from 1.0 on. This RFC says what
the promise covers (Rust APIs, file formats, the script interface), which
conventions every crate follows before 1.0, starting with one error type per
crate, how CI checks the promise, and what "complete documentation" means
for 1.0.

## Motivation

A game engine is a dependency that games keep for years. Its users need to
know which updates are safe. Today the crates are at 0.1 and follow no
shared conventions: errors are named `Error`, `AssetError`, `PhysicsError`
or `ScriptError`; some are enums, some wrap a `String`, and `Audio::load`
returns `Result<_, String>`. Descriptor structs can gain no field without
breaking every user. Fixing this after 1.0 would need 2.0; fixing it now
costs one migration for the few users of 0.x.

## Design

### What the promise covers

From 1.0, a release that breaks any of these needs a new major version:

1. **Rust APIs** of the published crates, as `cargo-semver-checks` and the
   Rust API guidelines define breaking changes. Raising the minimum Rust
   version is allowed in a minor release, with a note in the changelog.
2. **Cargo features**: removing one, or making one no longer additive.
3. **File formats**: RON scenes and prefabs written by 1.x load in every
   later 1.x. Cooked files (`.tscene`, cooked KTX2) carry a version and are
   rebuilt by `tessaly_cook` when it changes; the engine reports an old
   cooked file as an error naming the version, and never misreads it.
4. **The script interface**: the WIT package becomes
   `tessaly:script@1.0.0`. Scripts built against 1.x run on every later 1.x;
   new functions arrive in new interface versions.

Not covered: behaviour that the documentation calls unspecified, exact
pixels of rendered images, performance, `#[doc(hidden)]` items, and items
marked unstable (below).

### Which crates

All published crates move to 1.0 together and keep one version number, as
they do now. One number is simpler for users than a matrix of versions,
and the `tessaly` crate re-exports the others, so a break in any of them
is a break in it. The applications (`apps/editor`, `apps/cook`,
`apps/runtime`, the demo game) are not libraries and are not covered,
except the command line of `tessaly_cook`, which build scripts call.

Parts that are expected to change after 1.0 are kept behind an `unstable`
Cargo feature and documented as outside the promise. Candidates: the
render graph's low-level pass API, the editor's plugin points, and the
backends' constructors beyond `AnyDevice`.

### Conventions applied before 1.0

1. **Errors.** Each crate has one error enum named `Error`, with a
   `Result<T>` alias, marked `#[non_exhaustive]`, implementing
   `std::error::Error` with `source()` for wrapped errors. No public
   function returns `String` as an error. Variants say what went wrong
   (`NotFound { path }`, `Decode(..)`), so games can react to them, and
   their messages follow one style: lower case, no full stop. The
   `tessaly` crate gains `tessaly::Error`, which every crate's error
   converts into, for games that just want `?`.
2. **Growth without breaking.** Public enums that will gain variants and
   descriptor structs that will gain fields are `#[non_exhaustive]` and get
   constructors or `Default`. Plain data that is complete by definition,
   such as a color or a vector, stays open.
3. **Public dependencies.** A crate whose types appear in Tessaly's API is
   part of the promise: its major update forces Tessaly's. The list is kept
   short and written down: `glam` (through `tessaly::math`, re-exported),
   `winit` and `raw-window-handle` (windows), `egui` (the editor renderer,
   behind the `egui` feature) and `serde`. Others, such as `wasmtime`,
   `cpal` and `gpu-allocator`, must not appear in public signatures.
4. **Names.** The Rust API guidelines' names: `new` and `with_*`
   constructors, `try_*` for fallible variants, `as_`/`to_`/`into_`
   conversions, units in names where they are not obvious
   (`duration_secs`).
5. **A prelude.** `tessaly::prelude` exports what almost every game uses:
   the ECS's `World`, `Query`, `Commands` and `Schedule`, the math types
   and the common components.
6. **Deprecation.** An item is deprecated for at least one minor release
   before a major release removes it; the deprecation note names the
   replacement.

An audit of every crate's public items against these conventions is the
first step; its list becomes the work, one pull request per crate or
group of crates.

### Checks in CI

- `cargo-semver-checks` against the last published release, once one
  exists, on every pull request. Until 1.0 it reports; after 1.0 it fails
  the check for breaks in a minor release.
- The workspace lints `missing_docs` and `missing_debug_implementations`
  move from warn to deny.
- A test loads RON scenes and cooked files written by the previous
  release, kept as fixtures, so format promises are tested, not assumed.

### Complete documentation for 1.0

- Every public item has rustdoc, enforced by `deny(missing_docs)`, and
  every crate's front page says what it is for and shows a short example
  that compiles as a doc test.
- A guide in `docs/guide/` in Markdown, readable on GitHub without tools:
  getting started, a first game, the ECS, scenes and assets, rendering and
  materials, physics, scripting, audio, animation, UI and right-to-left
  text, each platform's build and packaging, profiling, and upgrading
  between versions.
- `CHANGELOG.md` lists every user-visible change, and the 1.0 entry links
  to a migration guide from 0.1.

Publishing to crates.io and tagging 1.0 follow RELEASING.md and need the
project lead's decision; this RFC does not make it.

## Performance and safety

No run-time cost. `#[non_exhaustive]` on structs means users build them
through constructors, which compile to the same code.

## Alternatives

- **Each crate versioned on its own**: lets stable crates reach 1.0 early,
  but users must match versions, and the facade crate couples them anyway.
- **Stay at 0.x longer**: avoids a promise, but games cannot plan
  upgrades, and ADR 0003's 1.0 platforms would ship without one.
- **One error type for the whole engine**: simple to use, but every crate
  would depend on every other crate's error kinds. One error per crate,
  with conversions into `tessaly::Error`, gives both.

## Migration

The changes are breaking for every 0.1 user, once. Each pull request lists
its renames in the changelog, and the migration guide collects them. Error
renames keep a deprecated type alias (`pub type AssetError = Error;`)
until 1.0.

## Unresolved questions

- The exact list of items behind `unstable`, settled by the audit.
- Whether the editor exposes a plugin API at 1.0 at all.
- The minimum supported Rust version at 1.0; today it is 1.99.

## Decision

Accepted by the project lead on 2026-12-04. The lead waived the 7-day
comment period for the M6 RFCs so that the milestone's work can start at
once; the RFC process otherwise applies unchanged. Questions left open
above are settled in the pull requests that implement this RFC and
recorded in the development log.
