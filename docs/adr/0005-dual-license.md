# ADR 0005: Dual MIT / Apache-2.0 license

- **Status:** Accepted
- **Date:** 2026-11-28

## Context

The license decides who can use the engine and how. Studios need a permissive license with clear patent terms; the Rust ecosystem expects compatibility with its own licensing.

## Decision

Tessaly is licensed under MIT OR Apache-2.0, at the user's option. Contributions come in under the same terms, certified with the Developer Certificate of Origin (ADR 0015).

## Consequences

Commercial and closed-source games can ship on Tessaly without obligations beyond attribution. Apache-2.0 adds an explicit patent grant. Code can move freely between Tessaly and most Rust crates. Changes to the engine do not have to be shared back.

## Alternatives considered

- MIT alone: simplest, but no patent grant.
- Apache-2.0 alone: patent grant, but incompatible with GPLv2 projects.
- MPL-2.0: engine changes must be shared back, but the license is less familiar to studios.
