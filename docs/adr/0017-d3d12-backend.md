# ADR 0017: Direct3D 12 backend and shaders for every backend

- **Status:** Accepted
- **Date:** 2026-12-04

## Context

ADR 0004 promises D3D12 and Metal backends after Vulkan. A second backend
needs shaders in its own format and a way for applications to choose a
backend at run time. [RFC 0013](../rfcs/0013-d3d12-backend.md) has the
details.

## Decision

`tessaly_rhi_d3d12` implements the RHI on Direct3D 12 with feature level
12_0, Shader Model 6.6, resource binding tier 3 and DXGI 1.6. Bindless
arrays are unbounded descriptor tables, push constants are 32 root
constants, and barriers are legacy resource barriers. Shaders are compiled
offline from Slang to SPIR-V, DXIL and MSL and checked in; the RHI's shader
code holds every target, and each device reads its own. The `tessaly`
crate's `AnyDevice` chooses a backend at run time. Vulkan stays the default
on Windows until D3D12 matches it in the image tests and benchmarks.

## Consequences

The RHI is tested by a second API before 1.0. Shader binaries are kept in
several formats, and every shader change is compiled for all of them.

## Alternatives considered

Enhanced barriers, SM 6.6 dynamic resources and run-time DXC, described in
RFC 0013.
