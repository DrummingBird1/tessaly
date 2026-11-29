# ADR 0008: Early editor built with egui

- **Status:** Accepted
- **Date:** 2026-11-28

## Context

Artists and designers adopt an engine through its editor. Open-source engines without one stay niche, but an editor built on an unstable core is rewritten repeatedly.

## Decision

The editor (`apps/editor`) starts in M4, right after the world model (M3), and is built with egui on top of the engine itself: viewport, hierarchy, inspector, asset browser, undo/redo and play-in-editor. The in-game UI is a separate system (`tessaly_ui`, M5).

## Consequences

An editor early enough to shape the engine's APIs, in one language and one process. egui is immediate-mode and may need custom widgets for complex tools; that cost is accepted.

## Alternatives considered

- An editor after 1.0: less rework, but a much smaller audience until then.
- A web UI in Tauri: a modern look, but two technology stacks and a complex bridge to the engine.
