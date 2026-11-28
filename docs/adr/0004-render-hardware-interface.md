# ADR 0004: Engine-owned RHI, Vulkan first

- **Status:** Accepted
- **Date:** 2026-11-28

## Context

The renderer must reach several graphics APIs and use modern features: bindless resources, explicit synchronization and, later, ray tracing and mesh shaders.

## Decision

The renderer is written against Tessaly's own Render Hardware Interface (`tessaly_rhi`). The first backend is Vulkan 1.3 through `ash` (`tessaly_rhi_vulkan`), which covers Windows, Linux and Android. D3D12 and Metal backends follow. The RHI requires the Vulkan 1.3 core features dynamic rendering, synchronization2 and descriptor indexing.

## Consequences

Full control over every feature and its cost, and one renderer for all platforms. Writing and testing several backends is substantial work; macOS can run the Vulkan backend through MoltenVK until the Metal backend exists. Devices without Vulkan 1.3 are not supported.

## Alternatives considered

- WebGPU through wgpu: one API everywhere, but no ray tracing and limited bindless support today.
- Vulkan only: less work, but weaker on Apple platforms and Xbox.
- OpenGL ES: the API of the earlier prototype, but obsolete for modern rendering.
