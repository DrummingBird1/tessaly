# ADR 0012: Asset pipeline: import, cook, stream

- **Status:** Accepted
- **Date:** 2026-11-28

## Context

Loading source formats such as glTF directly is slow and memory-hungry for large projects. Teams also need assets and scenes that merge cleanly in version control.

## Decision

Source assets are imported from glTF (OpenUSD later) and cooked into binary, platform-specific runtime formats: KTX2 textures with BCn on desktop and ASTC on mobile, and engine-native mesh and material data. The runtime loads cooked data asynchronously and supports streaming and hot-reload. Scenes and prefabs are stored as text (RON).

## Consequences

Fast loading and small memory use at runtime, and readable diffs for scenes. A cooker and an asset database must be built and kept in sync with the runtime formats.

## Alternatives considered

- Loading glTF directly at runtime: simple, but slow and heavy at scale.
- A proprietary source format with plugins for content tools: full control, but another format to maintain.
- OpenUSD as the core scene format: powerful, but a heavy C++ dependency.
