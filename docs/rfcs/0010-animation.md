# RFC 0010: Animation

- **Status:** Draft
- **Author(s):** Tessaly contributors
- **Pull request:** the M5 pull request that implements `tessaly_anim`

## Summary

Import the animations of glTF files, keep them in cooked scenes, and play
them on entities that show a model: an `AnimationPlayer` component picks
an animation, its speed and whether it loops, and fades from one animation
into the next. This first part moves nodes (rigid animation: doors, fans,
vehicles, machines, whole characters made of parts). Skinning, where the
vertices of a mesh follow a skeleton, is the second part and gets its own
RFC.

## Motivation

M5 is about gameplay, and most games move things in ways that were
authored, not simulated. glTF files carry those animations already; the
engine dropped them on import.

## Design

### Data (`tessaly_assets`)

```rust
pub struct AnimationData {
    pub name: String,
    pub duration: f32,              // the last keyframe of any channel
    pub channels: Vec<ChannelData>,
}
pub struct ChannelData {
    pub node: u32,                  // index into SceneData::nodes
    pub property: AnimatedProperty, // Translation, Rotation or Scale
    pub interpolation: Interpolation, // Step, Linear or CubicSpline
    pub times: Vec<f32>,
    pub values: Vec<[f32; 4]>,      // xyz_ or a quaternion; 3 per key for splines
}
```

`SceneData::animations` holds them. The importer maps glTF node indices to
the engine's node order and skips channels of nodes it did not import and
morph target weights, which are not supported. Cooked scenes store the
animations after the nodes, as format version 3; version 2 files must be
cooked again.

### Sampling and players (`tessaly_anim`)

- `sample_channel` follows the glTF rules: step, linear (spherical for
  rotations) and cubic Hermite splines with in- and out-tangents. Before
  the first key a channel holds its first value, after the last its last.
- `pose(nodes, animations, player)` gives every node's local transform:
  the rest pose, overwritten by the channels of the playing animation, and
  blended with the animation that fades out, if any. `node_matrices` turns
  a pose into model-space matrices.
- `AnimationPlayer { animation, time, speed, looping, playing, fade }` is a
  component, saved as `tessaly::AnimationPlayer`. An empty name plays the
  model's first animation. `play(name, seconds)` switches animations with
  a crossfade. `advance_animations(world, dt)` moves every player's clock;
  looping and clamping happen when sampling, so the player does not need to
  know the animation's length.

### Drawing

`Models` keeps each loaded file's node hierarchy and animations. For a
model entity with an `AnimationPlayer` it samples the pose and places the
meshes from it; entities without one keep the authored pose. Poses are not
stored in the world: the renderer computes them when it builds instances,
once per entity per frame. Animated models keep the bounds of their rest
pose for picking and framing.

Scripts drive animation by writing the `tessaly::AnimationPlayer`
component through `set-component`, the same way they change any other
component, so the WIT API does not change.

## Performance and safety

Posing a 64-node model with three channels per node takes a few
microseconds (see `cargo bench -p tessaly_anim`), so hundreds of animated
models fit in a frame. No new `unsafe` code.

## Alternatives

- **Writing poses into child entities**: one entity per node would let
  scripts and physics attach to parts, but would multiply entities by the
  node count of every model and make loading a model change the world.
  It can be added later for nodes a game asks for.
- **Sampling on the GPU**: worth it for thousands of skinned characters,
  not for rigid nodes.

## Migration

Cooked scenes must be cooked again (format version 3). `SceneData` has a
new field, so code that builds it with a struct literal adds
`animations: Vec::new()` or uses `..SceneData::default()`.

## Unresolved questions

- Skinning: joint indices and weights in vertices, inverse bind matrices,
  and skinning on the GPU.
- Blend trees and state machines on top of `AnimationPlayer`.
- Events at keyframes (footsteps), and root motion.
