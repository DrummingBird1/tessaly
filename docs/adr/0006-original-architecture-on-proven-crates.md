# ADR 0006: Original architecture on proven foundation crates

- **Status:** Accepted
- **Date:** 2026-11-28

## Context

An engine can extend an existing one (such as Bevy), sit on another project's hardware layer (wgpu-hal), or be written from scratch. The engine's identity and its AAA ambitions depend on controlling its core design.

## Decision

Tessaly's architecture (RHI, renderer, ECS, jobs, assets, editor) is original. Narrow, mature crates are used for foundations that do not set the engine apart: `ash` (Vulkan bindings), `winit` (windows and input), `glam` (math), `gpu-allocator` (GPU memory) and similar.

## Consequences

Tessaly controls its design and its pace, and does not reinvent well-solved problems. Each foundation crate is a dependency to track; replacing one later must stay possible, so engine APIs do not expose them without need.

## Alternatives considered

- Forking or extending Bevy: a fast start, but it would no longer be a distinct engine.
- wgpu-hal as the RHI: less backend work, but tied to another project's design and schedule.
- Writing everything, including windowing and math: maximum control, but years of work on solved problems.
