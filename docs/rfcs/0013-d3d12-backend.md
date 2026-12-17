# RFC 0013: The Direct3D 12 backend

- **Status:** Accepted (2026-12-04)
- **Author(s):** Tessaly contributors
- **Pull request:** [#39](https://github.com/solvaris-studio/tessaly/pull/39)

## Summary

Add `tessaly_rhi_d3d12`, a second implementation of `tessaly_rhi::Device`
and `CommandList` on Direct3D 12, for Windows. To make one renderer run on
several backends, shaders are compiled from Slang to every backend's format
(SPIR-V, DXIL and later MSL) and the RHI passes the right one to each
backend. Applications choose a backend at run time through one device type
that wraps them all. Vulkan stays the default on Windows until the D3D12
backend passes the same image tests and benchmarks.

## Motivation

ADR 0003 and ADR 0004 promise D3D12 and Metal backends for 1.0. On Windows,
D3D12 is the API that every GPU vendor tests first: drivers are more
uniform than Vulkan drivers, PIX is the best GPU debugger on the platform,
and Xbox, a later console plugin, uses a close relative of it. Writing the
second backend is also the test of the RHI itself: anything in it that only
makes sense for Vulkan shows up now, while the API can still change before
1.0, instead of after.

Doing nothing leaves Windows on Vulkan only, which works on this project's
development machines but fails where Vulkan drivers are missing or broken,
for example on some laptops with hybrid graphics and in virtual machines.

## Design

### Requirements

The backend asks for what the Vulkan backend already asks for, in D3D12
terms (ADR 0004):

- Feature level 12_0 and Shader Model 6.6.
- Resource binding tier 3, for unbounded descriptor arrays of every type.
- DXGI 1.6 for the flip-model swap chain with tearing support.

Every GPU that runs the Vulkan 1.3 backend on Windows meets them. Devices
that do not are refused at creation with an error that names the missing
feature, as the Vulkan backend refuses devices without Vulkan 1.3.

### Crate

`crates/tessaly_rhi_d3d12` builds on every target and is empty outside
Windows, so `cargo build --workspace` keeps working everywhere. Its
dependencies are Microsoft's `windows` crate (MIT or Apache-2.0) for the
API, and `gpu-allocator` with its `d3d12` feature, which the Vulkan backend
already uses for memory. Its public surface mirrors `tessaly_rhi_vulkan`:
`D3d12Device::new(window, width, height, &ContextDesc)`,
`D3d12Device::new_headless(&ContextDesc)`, and a count of debug layer errors
for examples and tests.

### Mapping the RHI

| RHI | D3D12 |
|---|---|
| Bindless arrays (`bindless.slang`) | One shader-visible CBV/SRV/UAV heap and one sampler heap. The root signature has descriptor tables with unbounded ranges: `g_textures` as SRVs, `g_buffers` as raw SRVs, `g_rw_buffers` as raw UAVs, `g_samplers`. A storage buffer gets an SRV and a UAV at the same index. |
| Push constants (128 bytes) | 32 root constants, the first root parameter. One root signature serves every pipeline. |
| `Access` and barriers | Legacy resource barriers. The backend remembers each resource's current state, because `Access::Undefined` means "discard" in the RHI but D3D12 needs the real state. |
| `begin_rendering` | `OMSetRenderTargets` with clears for `LoadOp::Clear`, and `DiscardResource` for `DontCare`. |
| Timeline of frames in flight | One `ID3D12Fence` with increasing values. |
| GPU timings | A timestamp query heap per frame, resolved into a read-back buffer. |
| Debug labels | `BeginEvent` and `EndEvent`, which PIX shows. |
| Window | A DXGI flip-discard swap chain with three buffers, from the window's `raw-window-handle`. |

Clip space is already y-up in the RHI (the Vulkan backend flips its
viewport), which is D3D12's convention, so viewports are not flipped.
Vertex inputs get the semantic `TEXCOORD` with the attribute's location as
its index; shader vertex inputs are annotated to match.

### Shaders for several backends

Today `ShaderCode` holds SPIR-V bytes and an entry point, and the renderer
embeds `.spv` files. This changes in `tessaly_shader`, `tessaly_rhi` and
`tessaly_render`:

1. `tessaly_shader::Compiler` takes a `ShaderTarget` (`Spirv`, `Dxil`,
   `Msl`). `slangc -target dxil -profile sm_6_6` compiles one DXIL blob per
   entry point; `slangc` finds the DXC compiler in the Vulkan SDK.
2. `tessaly-shaderc` writes every target next to the SPIR-V
   (`shaders/dxil/pbr.vs_main.dxil` and so on), listed in the existing
   manifest, so building the engine still needs no shader compiler and
   tests still check that compiled shaders match their sources.
3. `tessaly_rhi::ShaderCode` becomes a set of per-target code, and
   `DeviceInfo::shader_target` says which one the device reads. The
   renderer embeds all targets through one macro, `shader!("pbr")`.

### Choosing a backend

`Device` has a generic command list type, so it cannot be a trait object.
The `tessaly` crate gains `gpu::AnyDevice`, an enum over the backends built
for the target that implements `Device` by dispatching, and
`gpu::Backend::{Auto, Vulkan, D3d12, Metal}`. The editor and the examples
take `--backend` and read `TESSALY_BACKEND`. `Auto` picks Vulkan everywhere
except Apple platforms until this RFC's last step decides otherwise.

### Testing

The image tests run once per backend that the machine has, against the
same reference images with the same tolerance. The examples and the editor
exit with code 1 when the D3D12 debug layer reported errors, as they do for
the Vulkan validation layers. CI builds and lints the backend on Windows;
whether WARP, the software rasterizer that ships with Windows, is new
enough on GitHub's runners to run the image tests is checked in the first
slice.

## Performance and safety

D3D12 is called through raw COM pointers, so most of the backend is
`unsafe`, as the Vulkan backend is. Each block gets a `// SAFETY:` comment,
and the same rules apply: handles are checked against their pool, and
resources are destroyed only after the frames that used them finished.
Binary size grows by the DXIL copies of the shaders, under 1 MB today.
The backend should be within 10% of Vulkan's GPU time per pass on the
atrium and Sponza; a larger gap is a bug to explain before Vulkan stops
being the default.

## Alternatives

- **Enhanced barriers** instead of resource states: they match the RHI's
  synchronization2-style barriers better, but need Windows 11 24H2 or the
  Agility SDK redistributable. A later step can add them when the device
  supports them.
- **SM 6.6 dynamic resources** (`ResourceDescriptorHeap[i]`) instead of
  unbounded descriptor tables: simpler root signatures, but the shaders
  would differ per backend, while the tables keep one `bindless.slang`.
- **Vulkan only on Windows, D3D12 never**: less work, but ADR 0004 chose
  otherwise, and it leaves the RHI tested by one backend before 1.0.
- **Compiling shaders at run time with DXC**: ships a 20 MB compiler with
  every game. Offline compilation keeps games small, as for SPIR-V.

## Migration

`ShaderCode` changes shape, which breaks code that creates pipelines
directly; the RHI is not yet under semver (see RFC 0015). Code that uses
`VulkanDevice` keeps working; switching to `AnyDevice` is optional.

## Unresolved questions

- Whether GitHub's Windows runners can run the image tests on WARP.
- Whether D3D12 becomes the default on Windows, decided from the image
  tests and the benchmarks at the end of the work.
- Async compute and copy queues, which neither backend uses yet.

## Decision

Accepted by the project lead on 2026-12-04. The lead waived the 7-day
comment period for the M6 RFCs so that the milestone's work can start at
once; the RFC process otherwise applies unchanged. Questions left open
above are settled in the pull requests that implement this RFC and
recorded in the development log.
