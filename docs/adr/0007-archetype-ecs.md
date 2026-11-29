# ADR 0007: Original archetype ECS

- **Status:** Accepted
- **Date:** 2026-11-28

## Context

Large worlds need cache-friendly data, parallel systems and serialization that also serves the editor and, later, networking.

## Decision

The world is an archetype-based entity-component-system written for Tessaly (`tessaly_ecs`) and designed together with the job system (ADR 0014). Entities have stable IDs suitable for serialization and replication. Components are plain Rust types with reflection for the editor.

## Consequences

Data-oriented storage and parallel scheduling by design, and full control over serialization and editor integration. It is a large component to build and optimize; a minimal version arrives in M2 and the full one in M3.

## Alternatives considered

- `bevy_ecs` as a crate: mature and fast, but with frequent breaking changes and a tie to Bevy's release schedule.
- A scene graph of objects: intuitive, but poor cache behavior with many objects and awkward with the borrow checker.
