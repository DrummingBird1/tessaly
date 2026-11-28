# ADR 0016: A strict quality bar for every merge

- **Status:** Accepted
- **Date:** 2026-11-28

## Context

An engine is infrastructure: regressions in correctness or performance reach every game built on it. A small team cannot rely on manual testing.

## Decision

Every pull request must pass CI on Windows, Linux and macOS: formatting, clippy with warnings as errors, tests, a documentation build, `cargo deny`, a DCO check and a secret scan. Every `unsafe` block carries a `SAFETY` comment. GPU code must be free of Vulkan validation errors. Rendering features get image-comparison tests (M1), and performance-sensitive code gets benchmarks with regression alerts (M2). Miri runs on crates without GPU code once they contain `unsafe`.

## Consequences

Higher confidence in every change, and a codebase that AI-assisted and community contributions can extend safely. CI time and the effort per pull request are higher; that cost is accepted.

## Alternatives considered

- A basic bar (build, clippy and tests on Linux only) that grows over time: faster at first, but regressions slip in while the foundations are laid.
