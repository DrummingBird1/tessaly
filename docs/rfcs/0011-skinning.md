# RFC 0011: Skinning

- **Status:** Draft
- **Author(s):** Tessaly contributors
- **Pull request:** the M5 pull request that adds skinned meshes

## Summary

Draw meshes that bend with a skeleton. The importer reads glTF skins and
the joints and weights of vertices; a compute pass blends up to four joint
matrices per vertex into a buffer that the scene and shadow passes draw
like any other vertex buffer. Skeletons are animated with the players of
[RFC 0010](0010-animation.md).

## Motivation

Characters and creatures are skinned. Moving rigid nodes (RFC 0010) is not
enough for them, and glTF's skins are the standard way to author them.

## Design

### Data (`tessaly_assets`)

- `SkinWeights { joints: [u16; 4], weights: [f32; 4] }`, one per vertex in
  `MeshData::skin` (empty for meshes that are not skinned). Weights are
  normalized on import. A primitive without weights in a skinned mesh
  follows its first joint.
- `SkinData { name, joints, inverse_bind }` in `SceneData::skins`: the
  joint nodes and their inverse bind matrices.
- `NodeData::skin` names the skin a node's mesh is drawn with. As in glTF,
  the node's own transform does not move a skinned mesh: the joints do.
- Cooked scenes store skin weights with each mesh and the skins before the
  nodes (format version 4).

### Posing

`tessaly_anim::skin_matrices(skin, node_matrices)` gives each joint's
skinning matrix: its model-space matrix in the pose times its inverse bind
matrix. In the bind pose these are identities.

### Drawing (`tessaly_render`)

- `GpuScene::skinned` lists `SkinnedInstance { mesh, transform, joints }`
  next to `instances`. Upload places skinned nodes there in the rest pose;
  `Models` fills it from each entity's `AnimationPlayer`.
- `SceneRenderer` owns two buffers with one region per frame slot: the
  joint matrices (written by the CPU) and the skinned vertices (written by
  the GPU). They grow to the next power of two when a frame needs more.
- A `skinning` compute pass runs one thread per vertex: it loads the
  vertex and its weights, blends the four joint matrices and stores the
  vertex in the scene's 48-byte layout. Draws of skinned instances bind the
  skinned vertex buffer and start at their region with `base_vertex`, so
  the PBR and shadow shaders are unchanged.
- Culling uses bounds that always contain the skinned mesh: the union of
  the mesh's bounds moved by every joint's matrix.

## Performance and safety

The compute pass reads 72 and writes 48 bytes per vertex, so a frame with
a million skinned vertices moves about 120 MB, well within a desktop GPU's
bandwidth in under a millisecond. Each skinned instance is one dispatch.
No new `unsafe` code.

## Alternatives

- **Skinning in the vertex shader**: no extra buffer, but every pass that
  draws the mesh (each shadow cascade, the scene) would skin it again, and
  every vertex shader would need a skinned variant.
- **Skinning on the CPU**: simplest, but costs milliseconds for detailed
  characters and uploads the result every frame.
- **Dual quaternion skinning** keeps volume at twisted joints; it can be a
  later option per skin.

## Migration

Cooked scenes must be cooked again (format version 4). `MeshData`,
`NodeData` and `SceneData` have new fields.

## Unresolved questions

- Normals use the blended matrix, which is correct for rotations and
  uniform scales; skeletons with non-uniform scale would need the inverse
  transpose.
- Morph targets (blend shapes).
- Instancing many copies of one skinned character.
