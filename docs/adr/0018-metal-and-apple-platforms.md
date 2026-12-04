# ADR 0018: Metal 3 backend for macOS and iOS

- **Status:** Accepted
- **Date:** 2026-12-04

## Context

ADR 0003 makes macOS and iOS 1.0 platforms, and ADR 0004 gives them a Metal
backend. [RFC 0014](../rfcs/0014-metal-macos-ios.md) has the details.

## Decision

`tessaly_rhi_metal` implements the RHI on Metal 3 through the `objc2`
crates, for macOS 13 and iOS 16 or newer with argument buffers tier 2.
Resources live in untracked heaps; the backend synchronizes with memory
barriers and fences. Shaders ship as MSL source compiled when pipelines are
created. On iOS, scripts run in wasmtime's Pulley interpreter, because iOS
forbids generating machine code. Apple platforms are verified in CI, since
the development machines run Windows.

## Consequences

Two more platforms for 1.0. Whatever GitHub's macOS runners cannot run is
verified only by building and compiling shaders, and the development log
says so.

## Alternatives considered

MoltenVK, the `metal` crate, tracked resources and precompiled scripts,
described in RFC 0014.
