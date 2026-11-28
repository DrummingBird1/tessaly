# ADR 0009: Gameplay in Rust and WebAssembly

- **Status:** Accepted
- **Date:** 2026-11-28

## Context

Game logic is written by more people than engine code, iterates faster and, for mods, may be untrusted.

## Decision

Heavy gameplay systems are written in Rust, with hot-reload during development. Game logic and mods can also be WebAssembly components run by wasmtime (`tessaly_script`), against an API defined in WIT, so they can be written in any language that compiles to WebAssembly.

## Consequences

Sandboxed, portable scripting that works the same on every platform and is safe for user-made mods. The host API must be designed and versioned carefully. On platforms that forbid JIT compilation (iOS, consoles), modules are compiled ahead of time.

## Alternatives considered

- Lua or Luau: familiar, but weaker typing and performance.
- Rust only: simplest, but excludes non-Rust developers and safe mods.
- C# through .NET hosting: attracts Unity developers, but a heavy runtime that is difficult on iOS.
