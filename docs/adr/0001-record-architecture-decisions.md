# ADR 0001: Record architecture decisions

- **Status:** Accepted
- **Date:** 2026-11-28

## Context

Tessaly makes many long-lived decisions early, and contributors arrive later without the original discussion. Decisions that live only in chat or in one person's memory get re-argued or silently broken.

## Decision

Every significant architecture decision is written down as an ADR in `docs/adr/`, numbered in order, with context, decision, consequences and alternatives. An accepted ADR is never edited in substance; it is superseded by a new ADR that links to it.

## Consequences

Newcomers can learn why the engine looks the way it does. Changing a foundational choice takes a deliberate, visible step (an RFC and a new ADR).

## Alternatives considered

- Keeping decisions in a wiki or in issue threads: harder to find, and not versioned with the code.
