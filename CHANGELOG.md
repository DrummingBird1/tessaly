# Changelog

Notable changes to Tessaly, by release. The [development log](docs/DEVLOG.md)
has the details of each pull request. Tessaly follows
[Semantic Versioning](https://semver.org/); before 1.0, minor versions may
break the API.

## 0.1.0 (unreleased)

The first vertical slice (milestone M2): a renderer, an asset pipeline and a
minimal world, on Windows, Linux and Android.

### Rendering

- `tessaly_rhi`: a backend-neutral Render Hardware Interface with bindless
  resources, explicit resource accesses, frames, command lists and GPU pass
  timings. `tessaly_rhi_vulkan` implements it on Vulkan 1.3 (dynamic
  rendering, synchronization2, timeline semaphores, descriptor indexing).
- `tessaly_shader`: Slang compilation to SPIR-V with reflection and a cache.
- `tessaly_render`: a render graph with pass culling, automatic barriers and
  transient textures, and a scene renderer with physically based shading,
  normal mapping, a sun with cascaded shadow maps, clustered point and spot
  lights (Clustered Forward+), sky light and tone mapping.
- Texture compression on the GPU: BC1, BC3, BC4 and BC5 for desktop GPUs and
  ASTC 4x4 for mobile GPUs.
- `FpsCamera`, a first-person camera driven by device-independent input.

### Assets

- `tessaly_assets`: glTF import (meshes, materials, textures, node
  hierarchies), tangent and mip generation, a binary cooked scene format and
  KTX2 textures. Simple shapes built in code.
- `tessaly_cook`: cooks a glTF file into a scene for desktop or mobile GPUs.

### World

- `tessaly_jobs`: a work-stealing job system with priorities, scopes and
  parallel loops.
- `tessaly_ecs`: a minimal archetype ECS with queries, parallel iteration,
  resources and sequential schedules.
- `tessaly_math`: transforms, bounding boxes and frustums on top of `glam`.

### Tools and quality

- Tracy profiling behind the `tracy` feature, listening on localhost only.
- CI on Windows, Linux and macOS: formatting, clippy, tests, documentation,
  `cargo deny`, DCO and secret scanning; image-comparison tests on Lavapipe;
  an Android build; Miri for the job system; and benchmarks compared against
  the base branch on every pull request.

### Known limitations

- Vulkan only: no macOS or iOS rendering yet (MoltenVK and Metal come later).
- Tested on the Android x86_64 emulator; not yet on an arm64 phone.
- No physics, editor, audio, animation or scripting yet.
- The standard test scene (Sponza or Bistro) is not included; the atrium, a
  scene built in code, stands in for it.
