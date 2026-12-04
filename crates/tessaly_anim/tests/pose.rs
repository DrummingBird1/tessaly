//! Posing a small hierarchy and playing it from the world.

use std::f32::consts::{FRAC_PI_2, FRAC_PI_4, PI};
use tessaly_anim::{AnimationPlayer, advance_animations, node_matrices, pose};
use tessaly_assets::{AnimatedProperty, AnimationData, ChannelData, Interpolation, NodeData};
use tessaly_ecs::World;

use tessaly_math::{Quat, Transform, Vec3};

/// An arm: a shoulder that turns, with a hand one unit along its x axis.
fn arm() -> (Vec<NodeData>, Vec<AnimationData>) {
    let nodes = vec![
        NodeData {
            name: "shoulder".to_owned(),
            parent: None,
            transform: Transform::IDENTITY,
            mesh: None,
            skin: None,
        },
        NodeData {
            name: "hand".to_owned(),
            parent: Some(0),
            transform: Transform::from_translation(Vec3::X),
            mesh: Some(0),
            skin: None,
        },
    ];
    let turn = |name: &str, angle: f32| AnimationData {
        name: name.to_owned(),
        duration: 1.0,
        channels: vec![ChannelData {
            node: 0,
            property: AnimatedProperty::Rotation,
            interpolation: Interpolation::Linear,
            times: vec![0.0, 1.0],
            values: vec![
                Quat::IDENTITY.to_array(),
                Quat::from_rotation_z(angle).to_array(),
            ],
        }],
    };
    let lift = AnimationData {
        name: "lift".to_owned(),
        duration: 1.0,
        channels: vec![ChannelData {
            node: 0,
            property: AnimatedProperty::Translation,
            interpolation: Interpolation::Step,
            times: vec![0.0],
            values: vec![[0.0, 2.0, 0.0, 0.0]],
        }],
    };
    // Keys of a linear rotation are less than half a turn apart: slerp
    // takes the shorter way.
    let animations = vec![turn("raise", FRAC_PI_2), lift];
    (nodes, animations)
}

fn hand(nodes: &[NodeData], animations: &[AnimationData], player: &AnimationPlayer) -> Vec3 {
    let matrices = node_matrices(nodes, &pose(nodes, animations, player));
    matrices[1].transform_point3(Vec3::ZERO)
}

fn close(a: Vec3, b: Vec3) -> bool {
    a.distance(b) < 1e-4
}

#[test]
fn children_follow_animated_parents() {
    let (nodes, animations) = arm();
    let mut player = AnimationPlayer::new("raise");
    assert!(close(hand(&nodes, &animations, &player), Vec3::X));
    player.time = 0.5;
    // An eighth of a turn about z, halfway up.
    let halfway = Quat::from_rotation_z(FRAC_PI_4) * Vec3::X;
    assert!(close(hand(&nodes, &animations, &player), halfway));
    // Looping wraps around; holding stops at the end.
    player.time = 1.5;
    assert!(close(hand(&nodes, &animations, &player), halfway));
    player.looping = false;
    assert!(close(hand(&nodes, &animations, &player), Vec3::Y));
    // The empty name plays the first animation, an unknown one nothing.
    player.animation.clear();
    assert!(close(hand(&nodes, &animations, &player), Vec3::Y));
    player.animation = "missing".to_owned();
    assert!(close(hand(&nodes, &animations, &player), Vec3::X));
}

#[test]
fn crossfades_blend_the_poses() {
    let (nodes, animations) = arm();
    let mut world = World::new();
    let entity = world.spawn((AnimationPlayer::new("lift"),));
    advance_animations(&mut world, 0.25);
    world
        .get_mut::<AnimationPlayer>(entity)
        .unwrap()
        .play("raise", 0.5);
    advance_animations(&mut world, 0.25);
    let player = world.get::<AnimationPlayer>(entity).unwrap().clone();
    assert!((player.fade_weight() - 0.5).abs() < 1e-6);
    // Halfway between "raise" at 0.25 s (a sixteenth of a turn, no lift)
    // and "lift" (no turn, two up): the rotation and the lift are halved.
    let expected = Quat::from_rotation_z(PI / 16.0) * Vec3::X + Vec3::Y;
    assert!(
        close(hand(&nodes, &animations, &player), expected),
        "{}",
        hand(&nodes, &animations, &player)
    );
    advance_animations(&mut world, 0.25);
    let player = world.get::<AnimationPlayer>(entity).unwrap();
    assert!(player.fade.is_none());
    assert!(close(
        hand(&nodes, &animations, player),
        Quat::from_rotation_z(FRAC_PI_4) * Vec3::X
    ));
}
