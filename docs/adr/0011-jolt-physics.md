# ADR 0011: Jolt Physics behind a Rust interface

- **Status:** Accepted
- **Date:** 2026-11-28

## Context

Physics is a deep specialty. Matching a production physics engine would take years.

## Decision

Physics uses Jolt Physics (MIT licensed, used in shipped AAA titles and adopted by Godot) through a C API, wrapped by `tessaly_physics` in a safe Rust interface that the rest of the engine depends on.

## Consequences

Production-grade, multithreaded and deterministic physics from the start. The build needs a C++ compiler, and the FFI boundary must be kept small and well tested. Because the engine depends only on the Rust interface, another backend (such as Rapier) remains possible.

## Alternatives considered

- Rapier: pure Rust and easy to integrate, but less proven in large scenes.
- An original physics engine: full control, but years of work.
