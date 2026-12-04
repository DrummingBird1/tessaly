# ADR 0019: Semantic versioning from 1.0

- **Status:** Accepted
- **Date:** 2026-12-04

## Context

Games depend on an engine for years and need to know which updates are
safe. [RFC 0015](../rfcs/0015-api-stabilization.md) has the details.

## Decision

From 1.0, all published crates share one version and follow semantic
versioning. The promise covers the Rust APIs, Cargo features, RON scenes,
the versioning of cooked files and the WIT script interface. Parts expected
to change sit behind an `unstable` feature outside the promise. Before 1.0,
every crate adopts the same conventions: one `#[non_exhaustive]` error enum
named `Error`, non-exhaustive descriptors with constructors, a short written
list of public dependencies, and deprecation for at least one minor release
before removal. CI runs `cargo-semver-checks` and denies missing
documentation.

## Consequences

One round of breaking changes before 1.0, and a slower, more careful way of
changing the API after it.

## Alternatives considered

Versioning each crate on its own, staying at 0.x, and one error type for
the whole engine, described in RFC 0015.
