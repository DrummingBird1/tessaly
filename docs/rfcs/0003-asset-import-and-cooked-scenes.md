# RFC 0003: glTF import and the cooked scene format

- **Status:** Draft
- **Author(s):** Tessaly contributors
- **Pull request:** the M2 pull request that implements `tessaly_assets`

## Summary

The first version of `tessaly_assets` (ADR 0012): import glTF 2.0 into
engine-side data types, process it (normals, tangents, mip chains), and store
it in a versioned binary format that the runtime can load without parsing
glTF. A `tessaly-cook` command does both steps. Texture compression (KTX2
with BCn and ASTC, encoded on the GPU) was added later in M2 and is described
below; asynchronous loading is a follow-up step.

## Motivation

The M2 vertical slice renders a standard test scene (Sponza or Bistro) on
desktop and Android. That needs meshes with tangents for normal mapping,
PBR materials, and textures with mip chains, loaded quickly on every
platform. ADR 0012 rejects loading glTF at runtime.

## Design

### Data types

- `SceneData` holds `meshes`, `materials`, `textures` and `nodes`, all
  referenced by `u32` index.
- `MeshData`: 48-byte vertices (position, normal, tangent with bitangent
  sign, one UV set), `u32` triangle-list indices, submeshes (an index range
  and a material each), and object-space bounds. All primitives of a glTF
  mesh become one mesh, so one vertex and index buffer serves every
  submesh.
- `MaterialData`: the glTF metallic-roughness model (factors, five optional
  textures, normal scale, occlusion strength, alpha mode, double-sided).
  `KHR_materials_emissive_strength` is folded into the emissive color.
  Primitives without a material get the glTF default material.
- `TextureData`: RGBA8, sRGB or linear, with a full mip chain. The color
  space follows the use in the material (base color and emissive are sRGB,
  the rest linear); an image used both ways becomes two textures.
- `NodeData`: name, parent, local `Transform` and optional mesh, with
  parents stored before children so world matrices are one forward pass.
  Meshes used by several nodes are stored once.

### Processing

- Missing normals: area-weighted smooth normals.
- Missing tangents, or tangents without normals: Lengyel's method from the
  UVs, orthogonalized against the normal, with the bitangent sign in `w`.
- Mips: a 2x2 box filter down to 1x1, averaging sRGB colors in linear space.
- Images: 8- and 16-bit grayscale, gray-alpha, RGB and RGBA become RGBA8.
  Floating-point images are rejected for now.
- Non-triangle primitives (points, lines, strips) are skipped with a
  warning.

### Cooked format (`.tscene`)

A little-endian binary file: the magic `TSCN`, a `u32` format version, then
textures, materials, meshes and nodes. The reader validates every count
against the remaining data (so corrupt counts cannot cause huge
allocations), every index against its target, every mip size, and rejects
trailing bytes. A version mismatch asks for re-cooking. Tests check that
every truncation and every single-byte corruption is rejected or parsed
without a panic.

Since format version 2, each texture is stored as its name and a KTX 2.0
file: one 2D image with a full mip chain, no supercompression, and a Basic
Data Format Descriptor. The formats are RGBA8 and the 4x4 block formats BC1,
BC3, BC4, BC5 (desktop) and ASTC (mobile). Tests check the files and
descriptors against an independent KTX2 implementation.

### Tool

`tessaly-cook <input.gltf|input.glb> <output.tscene> [--target desktop|mobile|none]`
(the `tessaly_cook` app) imports, cooks and prints a summary. It lives in its
own app crate because compression runs on the GPU through `tessaly_render`,
and `tessaly_assets` must not depend on the renderer.

### GPU texture compression

`tessaly_render::encode` chooses each texture's format from how materials use
it: normal maps become BC5, occlusion-only textures BC4, base colors with
alpha BC3, and other color and data textures BC1. A texture used in
conflicting ways (a normal map that is also a base color) stays uncompressed.
A compute shader encodes one 4x4 block per thread (BC1 endpoints along the
principal axis of the block's colors, refined by least squares; BC4 endpoints
at the block's range), and the blocks are read back into the cooked file.
Values are compressed as stored, so sRGB textures are compressed in sRGB
space, as the GPU decodes them. A GPU test measures the quality on a test
image (PSNR in dB: BC1 about 35, BC3 about 36, BC4 and BC5 about 47).

For mobile every texture becomes ASTC 4x4. Each block uses one partition,
8-bit endpoints and one weight per texel: RGB endpoints with 3-bit weights
when the block is opaque, RGBA endpoints with 2-bit weights when it has
alpha. These modes need no trit or quint packing, which keeps the shader
small; the cost is quality on blocks with several distinct colors, where
partitions would help (about 37 dB opaque and 32 dB with alpha on the test
image). Endpoints are stored so that the decoder never applies blue
contraction. A test decodes the blocks with an independent CPU decoder.

## Performance and safety

Import is offline, so it favours simplicity: single-threaded, whole files in
memory. Loading a cooked scene is a linear parse with one copy per array.
There is no `unsafe` code. The dependency is the `gltf` crate (with `image`
for PNG and JPEG decoding), both MIT or Apache-2.0.

## Alternatives

- **Loading glTF at runtime:** rejected by ADR 0012.
- **A generic serializer (`bincode`, `rkyv`):** less code, but ties the file
  format to a crate's encoding and versioning, and `rkyv`'s zero-copy access
  needs validation and alignment care. The hand-written format is short and
  stable.
- **Separate files per mesh and texture:** better for streaming and sharing
  between scenes; planned together with the asset database and streaming.

## Migration

`tessaly_assets` was a placeholder, so nothing breaks.

## Unresolved questions

- The encoders for BCn (desktop) and ASTC (mobile), and whether encoding
  runs on the GPU. (KTX2 containers exist since format version 2.)
- Samplers from glTF (wrap and filter modes); the runtime uses repeat and
  linear filtering for now.
- Splitting meshes larger than one index buffer, and meshlet generation for
  the post-1.0 visibility buffer.
- The asset database: stable IDs, dependency tracking and hot-reload (M3).
