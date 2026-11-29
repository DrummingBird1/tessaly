# ADR 0013: Slang as the shading language

- **Status:** Accepted
- **Date:** 2026-11-28

## Context

Shaders must reach SPIR-V (Vulkan), DXIL (D3D12) and MSL (Metal) from one source, with reflection data to build bindless layouts.

## Decision

Shaders are written in Slang and compiled by `tessaly_shader` to SPIR-V, DXIL and MSL, with reflection used to generate resource layouts. Compiled shaders are cached.

## Consequences

One shader source for every backend, with modules and generics that suit a large shader library. The Slang compiler is a native dependency of the tools; shipped games contain only compiled shaders.

## Alternatives considered

- HLSL through DXC: the industry standard, but MSL output needs SPIRV-Cross.
- WGSL: WebGPU-oriented, with fewer features.
- rust-gpu: shaders in Rust, but still experimental.
