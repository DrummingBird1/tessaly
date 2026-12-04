//! Sampling the pose of a model with many animated nodes.

use std::hint::black_box;

use criterion::{Criterion, criterion_group, criterion_main};
use tessaly_anim::{AnimationPlayer, node_matrices, pose};
use tessaly_assets::{AnimatedProperty, AnimationData, ChannelData, Interpolation, NodeData};
use tessaly_math::{Quat, Transform};

const NODES: u32 = 64;
const KEYS: usize = 30;

/// A chain of nodes, each with animated translation, rotation and scale.
fn rig(name: &str) -> (Vec<NodeData>, AnimationData) {
    let nodes = (0..NODES)
        .map(|i| NodeData {
            name: format!("bone{i}"),
            parent: i.checked_sub(1),
            transform: Transform::IDENTITY,
            mesh: None,
            skin: None,
        })
        .collect();
    let times: Vec<f32> = (0..KEYS).map(|k| k as f32 / 30.0).collect();
    let mut channels = Vec::new();
    for node in 0..NODES {
        let wave = |k: usize| (k as f32 * 0.3 + node as f32).sin();
        channels.push(ChannelData {
            node,
            property: AnimatedProperty::Translation,
            interpolation: Interpolation::Linear,
            times: times.clone(),
            values: (0..KEYS).map(|k| [0.0, 0.1 * wave(k), 0.0, 0.0]).collect(),
        });
        channels.push(ChannelData {
            node,
            property: AnimatedProperty::Rotation,
            interpolation: Interpolation::Linear,
            times: times.clone(),
            values: (0..KEYS)
                .map(|k| Quat::from_rotation_z(0.2 * wave(k)).to_array())
                .collect(),
        });
        channels.push(ChannelData {
            node,
            property: AnimatedProperty::Scale,
            interpolation: Interpolation::CubicSpline,
            times: times.clone(),
            values: (0..KEYS)
                .flat_map(|k| [[0.0; 4], [1.0 + 0.1 * wave(k); 4], [0.0; 4]])
                .collect(),
        });
    }
    let animation = AnimationData {
        name: name.to_owned(),
        duration: times[KEYS - 1],
        channels,
    };
    (nodes, animation)
}

fn benches(c: &mut Criterion) {
    let (nodes, walk) = rig("walk");
    let (_, run) = rig("run");
    let animations = [walk, run];
    let mut player = AnimationPlayer::new("walk");
    player.time = 0.517;
    c.bench_function("anim/pose 64 nodes", |b| {
        b.iter(|| node_matrices(&nodes, &pose(&nodes, black_box(&animations), &player)));
    });
    player.play("run", 0.3);
    player.advance(0.1);
    c.bench_function("anim/pose 64 nodes crossfading", |b| {
        b.iter(|| node_matrices(&nodes, &pose(&nodes, black_box(&animations), &player)));
    });
}

criterion_group!(group, benches);
criterion_main!(group);
