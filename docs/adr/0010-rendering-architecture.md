# ADR 0010: Render graph, bindless resources and Clustered Forward+

- **Status:** Accepted
- **Date:** 2026-11-28

## Context

The renderer must scale from mobile GPUs to high-end desktop GPUs and stay maintainable as features are added.

## Decision

Rendering is organized as a render graph that schedules passes and inserts barriers and transient allocations automatically. Resources are accessed bindlessly through descriptor indexing. Culling is GPU-driven. Lighting is Clustered Forward+ with physically based shading. A visibility-buffer and meshlet path is a post-1.0 extension of the same graph.

## Consequences

One pipeline serves mobile (low bandwidth, works with MSAA) and desktop. The graph makes passes composable and keeps synchronization correct. Bindless rendering requires Vulkan 1.3 descriptor indexing on every supported device.

## Alternatives considered

- A visibility buffer from the start: the most advanced option, but it excludes most mobile GPUs and carries high risk.
- Classic deferred shading: familiar, but bandwidth-heavy on mobile and awkward with transparency.
- Separate mobile and desktop pipelines: the best quality per target, but double the work and testing.
