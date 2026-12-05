# 9. Animation

Models made in Blender or another tool can carry animations: a character
walks, a door swings, a flag waves. `tessaly::anim` plays them.

## What a model file holds

When a glTF file is imported or cooked (chapter 4), its animations come
along as `AnimationData`, one per animation in the file. Each has a name,
a duration and *channels*: keyframes for the translation, rotation or scale
of one node of the model. Channels interpolate as the file says (step,
linear, or cubic spline).

Characters are usually *skinned*: their mesh bends with a skeleton of
joints, and each vertex follows up to four joints. The renderer computes
the skinned vertices on the GPU each frame, so animating many characters
costs little CPU time.

## Playing an animation

An `AnimationPlayer` on an entity with a `Model` chooses which of the
model's animations plays. `advance_animations` moves every player's clock
once per frame. The renderer then draws the model in that pose:

```rust
use tessaly::anim::advance_animations;
use tessaly::prelude::*;

fn main() {
    let mut world = World::new();
    let robot = world.spawn((
        Transform::IDENTITY,
        Model::new("models/robot.tscene"),
        AnimationPlayer::new("idle"),
    ));

    // Each frame:
    advance_animations(&mut world, 1.0 / 60.0);

    let player = world.get::<AnimationPlayer>(robot).unwrap();
    assert_eq!(player.animation, "idle");
    assert!(player.time > 0.0);
}
```

`AnimationPlayer` has these fields:

| Field | Meaning |
|---|---|
| `animation` | the name of the animation; empty plays the model's first one |
| `time` | the position in seconds |
| `speed` | 1 plays as authored, 2 twice as fast, negative backwards |
| `looping` | start over at the end, or stop on the last keyframe |
| `playing` | whether the clock moves |
| `fade` | the animation fading out, during a crossfade |

Players are components, so scenes save them. The editor plays the
animations when you press Play.

## Crossfades

`play(name, seconds)` switches to another animation and fades the old one
out over that time, so the character does not snap from one pose to the
next:

```rust
use tessaly::anim::advance_animations;
use tessaly::prelude::*;

fn main() {
    let mut world = World::new();
    let robot = world.spawn((Transform::IDENTITY, AnimationPlayer::new("idle")));

    // The robot starts to walk: fade from "idle" to "walk" over 0.2 s.
    world.get_mut::<AnimationPlayer>(robot).unwrap().play("walk", 0.2);
    advance_animations(&mut world, 0.1);
    let player = world.get::<AnimationPlayer>(robot).unwrap();
    // Halfway: each animation counts for half of the pose.
    assert!((player.fade_weight() - 0.5).abs() < 1e-6);

    advance_animations(&mut world, 0.1);
    let player = world.get::<AnimationPlayer>(robot).unwrap();
    assert!(player.fade.is_none());

    // Playing the animation that already plays changes nothing.
    world.get_mut::<AnimationPlayer>(robot).unwrap().play("walk", 0.2);
    assert!(world.get::<AnimationPlayer>(robot).unwrap().fade.is_none());
}
```

Because `play` ignores the animation that already plays, a game can call it
every frame with the animation it wants. Beacons does this for its robot:
it plays "walk" when the robot moves and "idle" when it stands still, and
sets `speed` from the robot's speed so that the steps keep pace.

## Poses in your own code

The renderer samples poses itself. To read one, for example to attach a
sword to a character's hand, use the functions under it:

- `pose(nodes, animations, player)` samples the pose that a player
  shows: the local transform of every node, with the fading animation
  blended in.
- `blend(a, b, weight)` mixes two transforms.
- `node_matrices(nodes, locals)` turns local transforms into model-space
  matrices.
- `skin_matrices(skin, node_matrices)` gives the joint matrices that skin a
  mesh.

`find_animation` finds an animation by name, and `clip_time` wraps or
clamps a time to an animation's length.

Blend trees, state machines and inverse kinematics are not part of
Tessaly yet. Until they are, games build them from `play`, `speed` and the
functions above.

Next: [UI and right-to-left text](10-ui.md).
