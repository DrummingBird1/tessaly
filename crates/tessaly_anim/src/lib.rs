//! Animation: keyframe sampling, players and crossfades.
//!
//! Scenes imported by `tessaly_assets` carry [`AnimationData`]: keyframes
//! for the translation, rotation and scale of their nodes. This crate
//! samples them into a pose, the local transform of every node, and blends
//! two animations while one fades into the next.
//!
//! An [`AnimationPlayer`] component on an entity chooses which animation of
//! the entity's model plays, how fast and whether it loops;
//! [`advance_animations`] moves every player's clock once per frame. The
//! renderer samples the pose of each animated model when it places it, so
//! the poses never have to be stored in the world.
//!
//! Skinned meshes bend with a skeleton: [`skin_matrices`] turns a pose
//! into the joint matrices the renderer skins vertices with (RFC 0011).
//! Blend trees and state machines come later.
//!
//! ```
//! use tessaly_anim::{AnimationPlayer, advance_animations};
//! use tessaly_ecs::World;
//! use tessaly_math::Transform;
//!
//! let mut world = World::new();
//! let robot = world.spawn((Transform::IDENTITY, AnimationPlayer::new("idle")));
//! // The robot starts to move: fade from "idle" to "walk" over 0.2 s.
//! world.get_mut::<AnimationPlayer>(robot).unwrap().play("walk", 0.2);
//! advance_animations(&mut world, 0.1);
//! let player = world.get::<AnimationPlayer>(robot).unwrap();
//! assert!((player.fade_weight() - 0.5).abs() < 1e-6);
//! ```

use serde::{Deserialize, Serialize};
use tessaly_assets::{
    AnimatedProperty, AnimationData, ChannelData, Interpolation, NodeData, SkinData,
};
use tessaly_ecs::{SceneRegistry, World};
use tessaly_math::{Mat4, Quat, Transform, Vec4};

/// Plays one animation of the entity's model, possibly fading in from
/// another one.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AnimationPlayer {
    /// The name of the animation; empty plays the model's first one.
    pub animation: String,
    /// The playback position in seconds, before looping or clamping.
    pub time: f32,
    /// Playback speed; 1 is as authored, negative plays backwards.
    pub speed: f32,
    /// Whether the animation starts over at its end. Without looping it
    /// stops at its last keyframe.
    pub looping: bool,
    /// Whether the clock moves.
    pub playing: bool,
    /// The animation being faded out, if any.
    pub fade: Option<Fade>,
}

/// An animation fading out under the one playing.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Fade {
    /// The name of the animation fading out.
    pub animation: String,
    /// Its playback position in seconds.
    pub time: f32,
    /// Whether it loops.
    pub looping: bool,
    /// Seconds since the fade began.
    pub elapsed: f32,
    /// How long the fade takes, in seconds.
    pub duration: f32,
}

impl Default for Fade {
    fn default() -> Self {
        Self {
            animation: String::new(),
            time: 0.0,
            looping: true,
            elapsed: 0.0,
            duration: 0.0,
        }
    }
}

impl Default for AnimationPlayer {
    fn default() -> Self {
        Self {
            animation: String::new(),
            time: 0.0,
            speed: 1.0,
            looping: true,
            playing: true,
            fade: None,
        }
    }
}

impl AnimationPlayer {
    /// Plays `animation` from the start, looping.
    pub fn new(animation: impl Into<String>) -> Self {
        Self {
            animation: animation.into(),
            ..Self::default()
        }
    }

    /// Switches to `animation` from its start, fading the current one out
    /// over `fade_seconds` (0 switches at once). Switching to the animation
    /// that already plays does nothing.
    pub fn play(&mut self, animation: impl Into<String>, fade_seconds: f32) {
        let animation = animation.into();
        if animation == self.animation {
            return;
        }
        let previous = std::mem::replace(&mut self.animation, animation);
        self.fade = (fade_seconds > 0.0).then_some(Fade {
            animation: previous,
            time: self.time,
            looping: self.looping,
            elapsed: 0.0,
            duration: fade_seconds,
        });
        self.time = 0.0;
        self.playing = true;
    }

    /// The weight of the animation fading out, from 1 down to 0.
    pub fn fade_weight(&self) -> f32 {
        self.fade.as_ref().map_or(0.0, |fade| {
            if fade.duration > 0.0 {
                (1.0 - fade.elapsed / fade.duration).clamp(0.0, 1.0)
            } else {
                0.0
            }
        })
    }

    /// Moves the clocks forward by `dt` seconds and ends a finished fade.
    pub fn advance(&mut self, dt: f32) {
        if !self.playing {
            return;
        }
        self.time += dt * self.speed;
        if let Some(fade) = &mut self.fade {
            fade.time += dt * self.speed;
            fade.elapsed += dt;
            if fade.elapsed >= fade.duration {
                self.fade = None;
            }
        }
    }
}

/// Registers [`AnimationPlayer`] with a scene registry as
/// `tessaly::AnimationPlayer`.
pub fn register_scene_components(registry: &mut SceneRegistry) {
    registry.register_default::<AnimationPlayer>("tessaly::AnimationPlayer");
}

/// Advances every [`AnimationPlayer`] in the world by `dt` seconds.
pub fn advance_animations(world: &mut World, dt: f32) {
    for mut player in world.query_mut::<&mut AnimationPlayer>() {
        player.advance(dt);
    }
}

/// The position inside an animation of length `duration` at playback time
/// `time`: wrapped around when looping, otherwise held at either end.
pub fn clip_time(time: f32, duration: f32, looping: bool) -> f32 {
    if duration <= 0.0 || !time.is_finite() {
        0.0
    } else if looping {
        time.rem_euclid(duration)
    } else {
        time.clamp(0.0, duration)
    }
}

/// The value of a channel at `time` seconds: before the first keyframe it
/// holds the first value, after the last the last. Rotations come out as
/// unit quaternions.
///
/// # Panics
///
/// If the channel has no keyframes, or fewer values than its keyframes
/// need. Imported and cooked scenes never have such channels; [`apply`]
/// skips them.
pub fn sample_channel(channel: &ChannelData, time: f32) -> Vec4 {
    let times = &channel.times;
    let cubic = channel.interpolation == Interpolation::CubicSpline;
    // The value of key `k`, skipping the tangents of cubic splines.
    let value = |k: usize| Vec4::from_array(channel.values[if cubic { 3 * k + 1 } else { k }]);
    let last = times.len() - 1;
    let (k, s) = match times.partition_point(|&t| t <= time) {
        0 => return finish(channel, value(0)),
        n if n > last => return finish(channel, value(last)),
        n => {
            let k = n - 1;
            let span = times[k + 1] - times[k];
            (
                k,
                if span > 0.0 {
                    (time - times[k]) / span
                } else {
                    0.0
                },
            )
        }
    };
    let (a, b) = (value(k), value(k + 1));
    let v = match channel.interpolation {
        Interpolation::Step => a,
        Interpolation::Linear if channel.property == AnimatedProperty::Rotation => {
            let slerp = Quat::from_vec4(a)
                .normalize()
                .slerp(Quat::from_vec4(b).normalize(), s);
            Vec4::from(slerp)
        }
        Interpolation::Linear => a.lerp(b, s),
        Interpolation::CubicSpline => {
            let span = times[k + 1] - times[k];
            let out_tangent = Vec4::from_array(channel.values[3 * k + 2]) * span;
            let in_tangent = Vec4::from_array(channel.values[3 * (k + 1)]) * span;
            let (s2, s3) = (s * s, s * s * s);
            a * (2.0 * s3 - 3.0 * s2 + 1.0)
                + out_tangent * (s3 - 2.0 * s2 + s)
                + b * (-2.0 * s3 + 3.0 * s2)
                + in_tangent * (s3 - s2)
        }
    };
    finish(channel, v)
}

/// Whether the channel has keyframes, and the values they need.
fn has_keyframes(channel: &ChannelData) -> bool {
    let per_key = if channel.interpolation == Interpolation::CubicSpline {
        3
    } else {
        1
    };
    !channel.times.is_empty() && channel.values.len() >= channel.times.len() * per_key
}

/// Normalizes rotations.
fn finish(channel: &ChannelData, v: Vec4) -> Vec4 {
    if channel.property == AnimatedProperty::Rotation {
        let length = v.length();
        if length > 1e-6 { v / length } else { Vec4::W }
    } else {
        v
    }
}

/// Writes the values of `animation` at `time` into `locals`, one transform
/// per node. Properties the animation does not drive keep their values, and
/// so do the properties of channels without keyframes.
pub fn apply(animation: &AnimationData, time: f32, locals: &mut [Transform]) {
    for channel in &animation.channels {
        let Some(local) = locals.get_mut(channel.node as usize) else {
            continue;
        };
        if !has_keyframes(channel) {
            continue;
        }
        let v = sample_channel(channel, time);
        match channel.property {
            AnimatedProperty::Translation => local.translation = v.truncate(),
            AnimatedProperty::Rotation => local.rotation = Quat::from_vec4(v),
            AnimatedProperty::Scale => local.scale = v.truncate(),
            // Properties added after this crate leave the transform as is.
            _ => {}
        }
    }
}

/// Finds an animation by name; an empty name is the first animation.
pub fn find_animation<'a>(
    animations: &'a [AnimationData],
    name: &str,
) -> Option<&'a AnimationData> {
    if name.is_empty() {
        animations.first()
    } else {
        animations.iter().find(|a| a.name == name)
    }
}

/// The local transform of every node as `player` sees it, blending in the
/// animation that fades out. Unknown animation names leave the nodes as
/// authored.
pub fn pose(
    nodes: &[NodeData],
    animations: &[AnimationData],
    player: &AnimationPlayer,
) -> Vec<Transform> {
    let rest: Vec<Transform> = nodes.iter().map(|n| n.transform).collect();
    let mut locals = rest.clone();
    if let Some(animation) = find_animation(animations, &player.animation) {
        let time = clip_time(player.time, animation.duration, player.looping);
        apply(animation, time, &mut locals);
    }
    let weight = player.fade_weight();
    if let Some(fade) = player.fade.as_ref().filter(|_| weight > 0.0) {
        let mut previous = rest;
        if let Some(animation) = find_animation(animations, &fade.animation) {
            let time = clip_time(fade.time, animation.duration, fade.looping);
            apply(animation, time, &mut previous);
        }
        for (local, old) in locals.iter_mut().zip(&previous) {
            *local = blend(local, old, weight);
        }
    }
    locals
}

/// `a` blended towards `b` by `weight` (0 is `a`, 1 is `b`).
pub fn blend(a: &Transform, b: &Transform, weight: f32) -> Transform {
    Transform {
        translation: a.translation.lerp(b.translation, weight),
        rotation: a.rotation.slerp(b.rotation, weight),
        scale: a.scale.lerp(b.scale, weight),
    }
}

/// The model-space matrix of every node from its local transform. Parents
/// come before their children, as in `SceneData::nodes`.
pub fn node_matrices(nodes: &[NodeData], locals: &[Transform]) -> Vec<Mat4> {
    let mut matrices: Vec<Mat4> = Vec::with_capacity(nodes.len());
    for (node, local) in nodes.iter().zip(locals) {
        let local = local.to_matrix();
        let matrix = match node.parent {
            Some(parent) => matrices[parent as usize] * local,
            None => local,
        };
        matrices.push(matrix);
    }
    matrices
}

/// The skinning matrix of every joint of `skin`: the joint's model-space
/// matrix times its inverse bind matrix. A skinned mesh's vertices blend
/// these to move from the bind pose into the pose of `node_matrices`.
pub fn skin_matrices(skin: &SkinData, node_matrices: &[Mat4]) -> Vec<Mat4> {
    skin.joints
        .iter()
        .zip(&skin.inverse_bind)
        .map(|(&joint, inverse_bind)| {
            node_matrices
                .get(joint as usize)
                .copied()
                .unwrap_or(Mat4::IDENTITY)
                * *inverse_bind
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn channel(
        property: AnimatedProperty,
        interpolation: Interpolation,
        values: Vec<[f32; 4]>,
    ) -> ChannelData {
        let keys = if interpolation == Interpolation::CubicSpline {
            values.len() / 3
        } else {
            values.len()
        };
        ChannelData {
            node: 0,
            property,
            interpolation,
            times: (0..keys).map(|k| k as f32).collect(),
            values,
        }
    }

    #[test]
    fn linear_step_and_ends() {
        let c = channel(
            AnimatedProperty::Translation,
            Interpolation::Linear,
            vec![[0.0, 0.0, 0.0, 0.0], [2.0, 4.0, 0.0, 0.0]],
        );
        assert_eq!(sample_channel(&c, 0.25), Vec4::new(0.5, 1.0, 0.0, 0.0));
        assert_eq!(sample_channel(&c, -1.0), Vec4::ZERO);
        assert_eq!(sample_channel(&c, 7.0), Vec4::new(2.0, 4.0, 0.0, 0.0));
        let step = ChannelData {
            interpolation: Interpolation::Step,
            ..c
        };
        assert_eq!(sample_channel(&step, 0.99), Vec4::ZERO);
        assert_eq!(sample_channel(&step, 1.0), Vec4::new(2.0, 4.0, 0.0, 0.0));
    }

    #[test]
    fn rotations_slerp_at_constant_speed() {
        let quarter = Quat::from_rotation_y(std::f32::consts::FRAC_PI_2);
        let c = channel(
            AnimatedProperty::Rotation,
            Interpolation::Linear,
            vec![Quat::IDENTITY.to_array(), quarter.to_array()],
        );
        let half = Quat::from_vec4(sample_channel(&c, 0.5));
        let expected = Quat::from_rotation_y(std::f32::consts::FRAC_PI_4);
        assert!(half.angle_between(expected) < 1e-5, "{half:?}");
    }

    #[test]
    fn cubic_splines_follow_their_tangents() {
        // Values 0 and 1 with zero tangents: smoothstep.
        let flat = channel(
            AnimatedProperty::Scale,
            Interpolation::CubicSpline,
            vec![[0.0; 4], [0.0; 4], [0.0; 4], [0.0; 4], [1.0; 4], [0.0; 4]],
        );
        assert!((sample_channel(&flat, 0.5).x - 0.5).abs() < 1e-6);
        assert!((sample_channel(&flat, 0.25).x - 0.15625).abs() < 1e-6);
        // Tangents of 1 everywhere turn it into a straight line.
        let straight = channel(
            AnimatedProperty::Scale,
            Interpolation::CubicSpline,
            vec![[1.0; 4], [0.0; 4], [1.0; 4], [1.0; 4], [1.0; 4], [1.0; 4]],
        );
        for s in [0.1, 0.3, 0.7] {
            assert!((sample_channel(&straight, s).x - s).abs() < 1e-6);
        }
    }

    #[test]
    fn channels_without_keyframes_are_skipped() {
        let empty = ChannelData {
            times: Vec::new(),
            ..channel(AnimatedProperty::Scale, Interpolation::Linear, Vec::new())
        };
        let short = channel(
            AnimatedProperty::Translation,
            Interpolation::CubicSpline,
            vec![[1.0; 4]; 3],
        );
        let short = ChannelData {
            times: vec![0.0, 1.0],
            ..short
        };
        let animation = AnimationData {
            name: String::new(),
            duration: 1.0,
            channels: vec![empty, short],
        };
        let mut locals = [Transform::IDENTITY];
        apply(&animation, 0.5, &mut locals);
        assert_eq!(locals, [Transform::IDENTITY]);
    }

    #[test]
    fn clip_time_loops_or_holds() {
        assert_eq!(clip_time(2.5, 2.0, true), 0.5);
        assert_eq!(clip_time(-0.5, 2.0, true), 1.5);
        assert_eq!(clip_time(2.5, 2.0, false), 2.0);
        assert_eq!(clip_time(1.0, 0.0, true), 0.0);
        assert_eq!(clip_time(f32::NAN, 2.0, true), 0.0);
    }

    #[test]
    fn players_fade_between_animations() {
        let mut player = AnimationPlayer::new("walk");
        player.advance(0.5);
        player.play("run", 0.2);
        assert_eq!(player.time, 0.0);
        assert_eq!(player.fade_weight(), 1.0);
        player.advance(0.1);
        assert!((player.fade_weight() - 0.5).abs() < 1e-6);
        assert!((player.fade.as_ref().unwrap().time - 0.6).abs() < 1e-6);
        player.advance(0.1);
        assert!(player.fade.is_none());
        // Playing the same animation again keeps its clock.
        player.play("run", 0.2);
        assert!((player.time - 0.2).abs() < 1e-6 && player.fade.is_none());
        // A paused player does not move.
        player.playing = false;
        player.advance(1.0);
        assert!((player.time - 0.2).abs() < 1e-6);
    }
}
