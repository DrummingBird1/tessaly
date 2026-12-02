# RFC 0001: The RHI, the shader pipeline and the first render graph

- **Status:** Draft
- **Author(s):** Tessaly contributors
- **Pull request:** the M1 pull request that adds `tessaly_rhi`, `tessaly_shader` and `tessaly_render::graph`

## Summary

This RFC describes the first real APIs of the engine, which milestone M1
needs: the backend-neutral Render Hardware Interface (`tessaly_rhi`), its
Vulkan implementation (`tessaly_rhi_vulkan`), Slang compilation with
reflection and a cache (`tessaly_shader`), and a render graph that culls
passes, inserts barriers and allocates transient textures
(`tessaly_render::graph`). A working implementation accompanies the RFC, so
reviewers can try the design rather than only read it.

## Motivation

ADRs 0004, 0010 and 0013 decide *what* the renderer is built on: an
engine-owned RHI with Vulkan first, a render graph with bindless resources,
and Slang shaders. Every later feature (PBR, Clustered Forward+, shadows, the
editor viewport) is written against these APIs, so their shape should be
agreed before much code depends on them.

## Design

### RHI (`tessaly_rhi`)

- **Handles.** Resources are `Handle<T>` values (`Buffer`, `Texture`,
  `Sampler`, `Pipeline`): a slot index plus a generation, so a stale handle
  never resolves to a new object. Backends store objects in a `HandlePool`.
- **Bindless only.** A sampled texture, sampler or storage buffer is reached
  in shaders through its index (`Device::texture_index`, `sampler_index`,
  `buffer_index`), which is the handle's slot index. There are no per-draw
  descriptor sets. Every pipeline shares one layout: set 0 with three
  unbounded arrays, plus 128 bytes of push constants (the Vulkan minimum).
- **Explicit accesses.** Each use of a resource is an `Access` (color
  attachment, shader read, transfer destination, present, ...).
  `CommandList::barriers` moves resources between accesses; the backend maps
  them to stages, access masks and layouts. The render graph emits these
  barriers, so feature code rarely does.
- **Frames.** `Device::begin_frame` returns a `Frame` with the window's
  backbuffer (or none for a headless device), `command_list` records into it,
  and `end_frame` submits and presents. Destroying a resource is deferred
  until the GPU finished every frame that may use it.
- **Loading helpers.** `upload_buffer`, `upload_texture` and `read_texture`
  are blocking and meant for loading and tests. Streaming uploads arrive with
  the asset pipeline (M2).
- **Object-safe command lists.** `CommandList` has no generic methods, so
  render-graph passes receive `&mut dyn CommandList` and do not depend on the
  backend type. `Device` uses a generic associated type for its command list
  and is used through generics.

### Vulkan backend (`tessaly_rhi_vulkan`)

Vulkan 1.3 with dynamic rendering and synchronization2, plus the 1.2
features timeline semaphores and descriptor indexing (update-after-bind,
partially bound, non-uniform indexing). Memory comes from `gpu-allocator`.
Two frames are in flight, paced by one timeline semaphore; swapchain
acquire and present use binary semaphores as Vulkan requires. The bindless
array sizes are clamped to the device limits (up to 16384 textures, 1024
samplers and 16384 storage buffers).

**Conventions** shared with shaders: clip space is y-up with depth in
`[0, 1]` (the viewport is flipped with a negative height), and front faces
are counter-clockwise. These match `glam`'s right-handed `perspective_rh`.

### Shaders (`tessaly_shader`)

`Compiler` finds `slangc` (`TESSALY_SLANGC`, the Vulkan SDK, or `PATH`) and
compiles one source file into one SPIR-V module containing all its entry
points, with reflection (entry points, bindings, push-constant size) and the
list of included files. Matrices use column-major layout to match `glam`.
`ShaderCache` stores results keyed by compiler version, options and contents,
and invalidates an entry when any included file changes.

Engine shaders are checked in as SPIR-V next to their sources, so building
and running Tessaly does not need `slangc`. `tessaly-shaderc build <dir>`
recompiles a directory and records source hashes in a manifest;
a test fails when a source changed without a rebuild.

### Render graph (`tessaly_render::graph`)

A `RenderGraph` is built every frame. Passes declare attachments
(`color`, `depth`, `depth_read`) and other uses (`read_texture`,
`texture_access`, `buffer_access`), then provide a closure that records
commands. Executing the graph:

1. culls passes whose results are not used (imported resources and
   `side_effect` passes are the roots);
2. allocates transient textures, sharing one texture between transients with
   equal descriptions and non-overlapping lifetimes, and reusing textures
   across frames through `TransientTextures`;
3. inserts a barrier wherever the access changes or a write follows a write,
   and moves imported resources to their final access;
4. records each pass inside dynamic rendering for its attachments, wrapped in
   a debug label.

The planning step needs no device and is unit-tested.

## Performance and safety

Per frame, the graph does a few small allocations and linear passes over the
pass list, which is negligible next to recording. Pass closures are called
through `dyn`, one indirect call per pass. Command-list methods are also
called through `dyn` inside passes; if that ever shows up in profiles, the
graph can become generic over the command list without changing pass code.

New `unsafe` code is confined to `tessaly_rhi_vulkan` (Vulkan calls, each
with a `SAFETY` comment) and one byte-cast helper in the examples. The RHI,
the shader crate and the render graph contain no `unsafe`.

## Alternatives

- **Descriptor sets per material** instead of bindless: familiar, but more
  API surface and CPU cost, and it contradicts ADR 0010.
- **A generic render graph over the device type**: avoids `dyn`, but makes
  every pass closure generic and the graph harder to store and pass around.
- **Compiling shaders in build scripts**: always fresh, but would make
  `slangc` a build dependency of every user. Checked-in SPIR-V plus a
  freshness test keeps builds dependency-free.

## Migration

`Context::surface()` now returns `Option<vk::SurfaceKHR>`, because a context
can be headless. Nothing else that existed before changes.

## Unresolved questions

- Compute pipelines and dispatch (needed for GPU culling in M2).
- Multiple queues (async compute, transfer) and how the graph schedules them.
- Texture arrays, cube maps and 3D textures.
- Whether reverse-Z should be the default before M2's lighting work.
