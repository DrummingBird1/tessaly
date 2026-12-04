//! Writes the models and the scene of Beacons from code, so anyone can
//! rebuild every asset without a modelling tool (RFC 0016).
//!
//! ```text
//! cargo run -p tessaly_demo --bin generate [assets directory]
//! ```
//!
//! The directory defaults to `apps/demo/assets`. The models are built from
//! simple shapes and written as cooked `.tscene` files in `models/`; the
//! sounds are synthesized and written as WAV files in `sounds/`; the island
//! is written as a RON scene in `scenes/island.scene.ron`, which the editor
//! can open and change. Running the generator again overwrites them all.

#[path = "../src/components.rs"]
mod components;

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use components::Beacon;
use tessaly::anim::AnimationPlayer;
use tessaly::assets::{
    AnimatedProperty, AnimationData, ChannelData, Interpolation, MaterialData, MeshData, NodeData,
    SceneData, SkinData, SkinWeights, shapes, write_scene,
};
use tessaly::audio::{AudioSource, Sound};
use tessaly::ecs::{Name, World};
use tessaly::math::{Quat, Transform, Vec3};
use tessaly::physics::{Collider, RigidBody};
use tessaly::render::Model;
use tessaly::script::Script;

/// How far the bridges start below where they end, in metres; the beacon
/// script raises them by as much.
const BRIDGE_DROP: f32 = 4.0;

/// One part of a model: a mesh, its material and where it sits.
struct Part {
    mesh: MeshData,
    material: MaterialData,
    transform: Transform,
}

fn material(base_color: [f32; 3], roughness: f32, metallic: f32) -> MaterialData {
    let [r, g, b] = base_color;
    MaterialData {
        base_color: [r, g, b, 1.0],
        metallic,
        roughness,
        ..MaterialData::default()
    }
}

fn glowing(base_color: [f32; 3], emissive: [f32; 3]) -> MaterialData {
    MaterialData {
        emissive,
        ..material(base_color, 0.3, 0.0)
    }
}

fn part(mesh: MeshData, material: MaterialData, translation: Vec3, scale: Vec3) -> Part {
    Part {
        mesh,
        material,
        transform: Transform {
            translation,
            rotation: Quat::IDENTITY,
            scale,
        },
    }
}

/// A unit cube around the origin.
fn cube() -> MeshData {
    shapes::cuboid(Vec3::splat(0.5), 1.0, 0)
}

/// A sphere of radius 1 around the origin.
fn ball() -> MeshData {
    shapes::sphere(16, 32, 0)
}

/// A cylinder standing on the origin.
fn cylinder(radius: f32, height: f32) -> MeshData {
    shapes::cylinder(radius, height, 24, 1.0, 0)
}

fn model(name: &str, parts: Vec<Part>) -> SceneData {
    let mut scene = SceneData::default();
    for (index, part) in parts.into_iter().enumerate() {
        let index = u32::try_from(index).expect("few parts");
        let mut mesh = part.mesh;
        for submesh in &mut mesh.submeshes {
            submesh.material = index;
        }
        scene.meshes.push(mesh);
        scene.materials.push(MaterialData {
            name: format!("{name} {index}"),
            ..part.material
        });
        scene.nodes.push(NodeData {
            name: format!("{name} {index}"),
            parent: None,
            transform: part.transform,
            mesh: Some(index),
            skin: None,
        });
    }
    scene
}

const GRASS: [f32; 3] = [0.30, 0.52, 0.24];
const ROCK: [f32; 3] = [0.40, 0.35, 0.31];
const WOOD: [f32; 3] = [0.55, 0.37, 0.20];
const DARK_WOOD: [f32; 3] = [0.30, 0.19, 0.10];
const STONE: [f32; 3] = [0.62, 0.60, 0.56];

fn beacon(lit: bool) -> SceneData {
    let orb = if lit {
        glowing([1.0, 0.8, 0.4], [8.0, 5.0, 1.6])
    } else {
        material([0.18, 0.22, 0.28], 0.15, 0.0)
    };
    model(
        if lit { "beacon lit" } else { "beacon" },
        vec![
            part(
                cylinder(0.35, 1.0),
                material(STONE, 0.8, 0.0),
                Vec3::ZERO,
                Vec3::ONE,
            ),
            part(
                cylinder(0.45, 0.15),
                material(STONE, 0.7, 0.0),
                Vec3::new(0.0, 1.0, 0.0),
                Vec3::ONE,
            ),
            part(ball(), orb, Vec3::new(0.0, 1.42, 0.0), Vec3::splat(0.27)),
        ],
    )
}

/// The robot's skeleton: node indices of its joints.
mod joint {
    pub const HIPS: u32 = 1;
    pub const SPINE: u32 = 2;
    pub const HEAD: u32 = 3;
    pub const LEFT_LEG: u32 = 4;
    pub const RIGHT_LEG: u32 = 5;
}

/// `mesh` moved by `offset`, with each vertex bound to the joints that
/// `weights` gives for its position: indices into the skin's joints.
fn skinned(mut mesh: MeshData, offset: Vec3, weights: impl Fn(Vec3) -> SkinWeights) -> MeshData {
    for vertex in &mut mesh.vertices {
        let p = Vec3::from(vertex.position) + offset;
        vertex.position = p.into();
        mesh.skin.push(weights(p));
    }
    mesh.bounds =
        tessaly::math::Aabb::from_points(mesh.vertices.iter().map(|v| Vec3::from(v.position)));
    mesh
}

fn bound_to(joint: u16) -> SkinWeights {
    SkinWeights {
        joints: [joint, 0, 0, 0],
        weights: [1.0, 0.0, 0.0, 0.0],
    }
}

/// A rotation channel around `axis`, sampled from `angle` (radians, by
/// time in seconds) at `keys` + 1 evenly spaced times over `duration`.
fn rotation(
    node: u32,
    axis: Vec3,
    duration: f32,
    keys: u32,
    angle: impl Fn(f32) -> f32,
) -> ChannelData {
    let times: Vec<f32> = (0..=keys)
        .map(|k| duration * k as f32 / keys as f32)
        .collect();
    let values = times
        .iter()
        .map(|&t| Quat::from_axis_angle(axis, angle(t)).to_array())
        .collect();
    ChannelData {
        node,
        property: AnimatedProperty::Rotation,
        interpolation: Interpolation::Linear,
        times,
        values,
    }
}

/// A translation channel, sampled like [`rotation`].
fn translation(node: u32, duration: f32, keys: u32, at: impl Fn(f32) -> Vec3) -> ChannelData {
    let times: Vec<f32> = (0..=keys)
        .map(|k| duration * k as f32 / keys as f32)
        .collect();
    let values = times
        .iter()
        .map(|&t| at(t).extend(0.0).to_array())
        .collect();
    ChannelData {
        node,
        property: AnimatedProperty::Translation,
        interpolation: Interpolation::Linear,
        times,
        values,
    }
}

/// The robot, with its feet at the origin, facing -Z: a skinned torso and
/// legs on a skeleton of five joints, with the head, eye, antenna and feet
/// as rigid parts on the joints, and two animations, "idle" and "walk".
fn robot() -> SceneData {
    use std::f32::consts::TAU;
    const HIPS_Y: f32 = 0.55;
    const LEG_X: f32 = 0.15;

    let materials = vec![
        MaterialData {
            name: "metal".to_owned(),
            ..material([0.78, 0.80, 0.84], 0.35, 0.7)
        },
        MaterialData {
            name: "dark".to_owned(),
            ..material([0.12, 0.12, 0.14], 0.6, 0.2)
        },
        MaterialData {
            name: "eye".to_owned(),
            ..glowing([0.2, 0.9, 1.0], [0.6, 3.0, 3.5])
        },
        MaterialData {
            name: "tip".to_owned(),
            ..glowing([1.0, 0.5, 0.2], [4.0, 1.6, 0.4])
        },
    ];
    let (metal, dark, eye, tip) = (0, 1, 2, 3);

    // The skin's joints, in this order: hips, spine, head, legs.
    let joints = [
        joint::HIPS,
        joint::SPINE,
        joint::HEAD,
        joint::LEFT_LEG,
        joint::RIGHT_LEG,
    ];
    let rest = |translation: Vec3| Transform::from_translation(translation);
    let node =
        |name: &str, parent: Option<u32>, transform: Transform, mesh: Option<u32>| NodeData {
            name: name.to_owned(),
            parent,
            transform,
            mesh,
            skin: None,
        };
    let scaled = |translation: Vec3, scale: Vec3| Transform {
        translation,
        rotation: Quat::IDENTITY,
        scale,
    };

    let mut meshes = Vec::new();
    let mut add_mesh = |mut mesh: MeshData, material: u32| {
        for submesh in &mut mesh.submeshes {
            submesh.material = material;
        }
        meshes.push(mesh);
        u32::try_from(meshes.len() - 1).expect("few meshes")
    };
    // The torso bends between the hips and the spine.
    let torso = add_mesh(
        skinned(cylinder(0.3, 0.6), Vec3::new(0.0, 0.3, 0.0), |p| {
            let t = ((p.y - 0.3) / 0.6).clamp(0.0, 1.0);
            SkinWeights {
                joints: [0, 1, 0, 0],
                weights: [1.0 - t, t, 0.0, 0.0],
            }
        }),
        metal,
    );
    let legs = {
        let mut left = skinned(cylinder(0.09, 0.45), Vec3::new(-LEG_X, 0.1, 0.0), |_| {
            bound_to(3)
        });
        let right = skinned(cylinder(0.09, 0.45), Vec3::new(LEG_X, 0.1, 0.0), |_| {
            bound_to(4)
        });
        let base = u32::try_from(left.vertices.len()).expect("small meshes");
        left.vertices.extend(right.vertices);
        left.indices.extend(right.indices.iter().map(|i| i + base));
        left.skin.extend(right.skin);
        left.submeshes[0].index_count = u32::try_from(left.indices.len()).expect("small meshes");
        left.bounds =
            tessaly::math::Aabb::from_points(left.vertices.iter().map(|v| Vec3::from(v.position)));
        left
    };
    let legs = add_mesh(legs, dark);
    let head = add_mesh(ball(), metal);
    let eye_mesh = add_mesh(cube(), eye);
    let antenna = add_mesh(cylinder(0.02, 0.22), dark);
    let tip_mesh = add_mesh(ball(), tip);
    let foot = add_mesh(cube(), dark);

    let mut nodes = vec![
        node("root", None, Transform::IDENTITY, None),
        node("hips", Some(0), rest(Vec3::new(0.0, HIPS_Y, 0.0)), None),
        node(
            "spine",
            Some(joint::HIPS),
            rest(Vec3::new(0.0, 0.35, 0.0)),
            None,
        ),
        node(
            "head",
            Some(joint::SPINE),
            rest(Vec3::new(0.0, 0.22, 0.0)),
            None,
        ),
        node(
            "left leg",
            Some(joint::HIPS),
            rest(Vec3::new(-LEG_X, 0.0, 0.0)),
            None,
        ),
        node(
            "right leg",
            Some(joint::HIPS),
            rest(Vec3::new(LEG_X, 0.0, 0.0)),
            None,
        ),
        NodeData {
            skin: Some(0),
            ..node("torso", Some(0), Transform::IDENTITY, Some(torso))
        },
        NodeData {
            skin: Some(0),
            ..node("legs", Some(0), Transform::IDENTITY, Some(legs))
        },
        node(
            "head shell",
            Some(joint::HEAD),
            scaled(Vec3::ZERO, Vec3::splat(0.27)),
            Some(head),
        ),
        node(
            "eye",
            Some(joint::HEAD),
            scaled(Vec3::new(0.0, 0.04, -0.24), Vec3::new(0.3, 0.08, 0.06)),
            Some(eye_mesh),
        ),
        node(
            "antenna",
            Some(joint::HEAD),
            rest(Vec3::new(0.0, 0.24, 0.0)),
            Some(antenna),
        ),
        node(
            "antenna tip",
            Some(joint::HEAD),
            scaled(Vec3::new(0.0, 0.48, 0.0), Vec3::splat(0.05)),
            Some(tip_mesh),
        ),
    ];
    for (name, leg) in [
        ("left foot", joint::LEFT_LEG),
        ("right foot", joint::RIGHT_LEG),
    ] {
        nodes.push(node(
            name,
            Some(leg),
            scaled(Vec3::new(0.0, -0.5, -0.05), Vec3::new(0.16, 0.1, 0.26)),
            Some(foot),
        ));
    }

    let mut scene = SceneData {
        meshes,
        materials,
        nodes,
        ..SceneData::default()
    };
    let world = scene.world_matrices();
    scene.skins.push(SkinData {
        name: "robot".to_owned(),
        joints: joints.to_vec(),
        inverse_bind: joints
            .iter()
            .map(|&j| world[j as usize].inverse())
            .collect(),
    });

    let idle = 2.0;
    let walk = 0.7;
    scene.animations = vec![
        AnimationData {
            name: "idle".to_owned(),
            duration: idle,
            channels: vec![
                translation(joint::HIPS, idle, 16, |t| {
                    Vec3::new(0.0, HIPS_Y + 0.012 * (TAU * 2.0 * t / idle).sin(), 0.0)
                }),
                rotation(joint::SPINE, Vec3::X, idle, 16, |t| {
                    0.03 * (TAU * t / idle).sin()
                }),
                rotation(joint::HEAD, Vec3::Y, idle, 16, |t| {
                    0.15 * (TAU * t / idle).sin()
                }),
            ],
        },
        AnimationData {
            name: "walk".to_owned(),
            duration: walk,
            channels: vec![
                rotation(joint::LEFT_LEG, Vec3::X, walk, 16, |t| {
                    0.5 * (TAU * t / walk).sin()
                }),
                rotation(joint::RIGHT_LEG, Vec3::X, walk, 16, |t| {
                    -0.5 * (TAU * t / walk).sin()
                }),
                translation(joint::HIPS, walk, 16, |t| {
                    Vec3::new(0.0, HIPS_Y + 0.025 * (TAU * 2.0 * t / walk).cos(), 0.0)
                }),
                // Leaning forward, towards -Z, and swaying a little.
                rotation(joint::SPINE, Vec3::X, walk, 16, |t| {
                    -0.1 + 0.03 * (TAU * 2.0 * t / walk).sin()
                }),
                rotation(joint::HEAD, Vec3::Z, walk, 16, |t| {
                    0.04 * (TAU * t / walk).sin()
                }),
            ],
        },
    ];
    scene
}

fn models() -> Vec<(&'static str, SceneData)> {
    vec![
        (
            "grass",
            model(
                "grass",
                vec![part(
                    cube(),
                    material(GRASS, 0.9, 0.0),
                    Vec3::ZERO,
                    Vec3::ONE,
                )],
            ),
        ),
        (
            "rock",
            model(
                "rock",
                vec![part(
                    cube(),
                    material(ROCK, 0.95, 0.0),
                    Vec3::ZERO,
                    Vec3::ONE,
                )],
            ),
        ),
        (
            "plank",
            model(
                "plank",
                vec![part(
                    cube(),
                    material(WOOD, 0.8, 0.0),
                    Vec3::ZERO,
                    Vec3::ONE,
                )],
            ),
        ),
        (
            "crate",
            model(
                "crate",
                vec![
                    part(cube(), material(WOOD, 0.75, 0.0), Vec3::ZERO, Vec3::ONE),
                    part(
                        cube(),
                        material(DARK_WOOD, 0.8, 0.0),
                        Vec3::new(0.0, 0.42, 0.0),
                        Vec3::new(1.04, 0.12, 1.04),
                    ),
                    part(
                        cube(),
                        material(DARK_WOOD, 0.8, 0.0),
                        Vec3::new(0.0, -0.42, 0.0),
                        Vec3::new(1.04, 0.12, 1.04),
                    ),
                ],
            ),
        ),
        ("beacon", beacon(false)),
        ("beacon_lit", beacon(true)),
        ("robot", robot()),
    ]
}

fn transform(translation: Vec3, scale: Vec3) -> Transform {
    Transform {
        translation,
        rotation: Quat::IDENTITY,
        scale,
    }
}

/// A block of the island whose top face is at `top`: grass with a collider
/// over rock without one.
fn platform(world: &mut World, name: &str, center: Vec3, size: Vec3) {
    let top = center.y;
    world.spawn((
        Name::new(name),
        transform(Vec3::new(center.x, top - size.y / 2.0, center.z), size),
        Model::new("models/grass.tscene"),
        RigidBody::fixed().with_friction(0.8),
        Collider::cuboid(0.5, 0.5, 0.5),
    ));
    let depth = 5.0;
    world.spawn((
        Name::new(format!("{name} rock")),
        transform(
            Vec3::new(center.x, top - size.y - depth / 2.0, center.z),
            Vec3::new(size.x * 0.8, depth, size.z * 0.8),
        ),
        Model::new("models/rock.tscene"),
    ));
}

/// A bridge, lowered until its beacon raises it.
fn bridge(world: &mut World, name: &str, center: Vec3, size: Vec3) {
    world.spawn((
        Name::new(name),
        transform(
            center - Vec3::new(0.0, size.y / 2.0 + BRIDGE_DROP, 0.0),
            size,
        ),
        Model::new("models/plank.tscene"),
        RigidBody::kinematic().with_friction(0.8),
        Collider::cuboid(0.5, 0.5, 0.5),
    ));
}

fn crate_at(world: &mut World, name: &str, position: Vec3) {
    world.spawn((
        Name::new(name),
        transform(position + Vec3::new(0.0, 0.5, 0.0), Vec3::ONE),
        Model::new("models/crate.tscene"),
        RigidBody::dynamic().with_friction(0.6).with_mass(20.0),
        Collider::cuboid(0.5, 0.5, 0.5),
    ));
}

fn beacon_at(world: &mut World, number: u32, position: Vec3) {
    let beacon = world.spawn((
        Name::new(format!("Beacon {number}")),
        transform(position, Vec3::ONE),
        Model::new("models/beacon.tscene"),
        Beacon::default(),
        Script::new("scripts/beacon.wasm"),
    ));
    // The collider is a child, so it can stand on the beacon's base.
    let collider = world.spawn((
        Name::new(format!("Beacon {number} collider")),
        transform(Vec3::new(0.0, 0.8, 0.0), Vec3::ONE),
        RigidBody::fixed(),
        Collider::Cylinder {
            half_height: 0.8,
            radius: 0.4,
        },
    ));
    world
        .set_parent(collider, beacon)
        .expect("both entities exist");
}

/// The island: five platforms joined by bridges, a beacon on each, two of
/// them on ledges that need a crate to climb.
fn island() -> World {
    let mut world = World::new();
    platform(&mut world, "Start", Vec3::ZERO, Vec3::new(14.0, 1.0, 14.0));
    platform(
        &mut world,
        "Meadow",
        Vec3::new(0.0, 0.0, -24.0),
        Vec3::new(12.0, 1.0, 12.0),
    );
    platform(
        &mut world,
        "Ruins",
        Vec3::new(-24.0, 0.0, -24.0),
        Vec3::new(12.0, 1.0, 12.0),
    );
    platform(
        &mut world,
        "Cliff",
        Vec3::new(-24.0, 0.0, 0.0),
        Vec3::new(12.0, 1.0, 12.0),
    );
    platform(
        &mut world,
        "Summit",
        Vec3::new(-24.0, 0.0, 22.0),
        Vec3::new(12.0, 1.0, 12.0),
    );
    // Ledges, too high to jump onto without a crate.
    platform(
        &mut world,
        "Meadow ledge",
        Vec3::new(3.5, 1.8, -27.0),
        Vec3::new(3.0, 1.8, 3.0),
    );
    platform(
        &mut world,
        "Cliff ledge",
        Vec3::new(-27.5, 1.8, -2.0),
        Vec3::new(3.0, 1.8, 3.0),
    );

    bridge(
        &mut world,
        "Bridge 1",
        Vec3::new(0.0, 0.0, -12.5),
        Vec3::new(2.5, 0.2, 11.2),
    );
    bridge(
        &mut world,
        "Bridge 2",
        Vec3::new(-12.0, 0.0, -24.0),
        Vec3::new(12.2, 0.2, 2.5),
    );
    bridge(
        &mut world,
        "Bridge 3",
        Vec3::new(-24.0, 0.0, -12.0),
        Vec3::new(2.5, 0.2, 12.2),
    );
    bridge(
        &mut world,
        "Bridge 4",
        Vec3::new(-24.0, 0.0, 11.0),
        Vec3::new(2.5, 0.2, 10.2),
    );

    beacon_at(&mut world, 1, Vec3::new(4.0, 0.0, -4.0));
    beacon_at(&mut world, 2, Vec3::new(3.5, 1.8, -27.0));
    beacon_at(&mut world, 3, Vec3::new(-27.0, 0.0, -27.0));
    beacon_at(&mut world, 4, Vec3::new(-27.5, 1.8, -2.0));
    beacon_at(&mut world, 5, Vec3::new(-24.0, 0.0, 25.0));

    crate_at(&mut world, "Crate 1", Vec3::new(-3.0, 0.0, 2.0));
    crate_at(&mut world, "Crate 2", Vec3::new(0.3, 0.0, -27.0));
    crate_at(&mut world, "Crate 3", Vec3::new(-23.0, 0.0, -1.0));

    // The robot: a capsule body that physics moves, and a model child that
    // turns to face where it walks.
    let robot = world.spawn((
        Name::new("Robot"),
        transform(Vec3::new(0.0, 0.8, 3.0), Vec3::ONE),
        RigidBody::dynamic().with_friction(0.0).with_mass(60.0),
        Collider::capsule(0.4, 0.35),
    ));
    let body = world.spawn((
        Name::new("Robot model"),
        transform(Vec3::new(0.0, -0.75, 0.0), Vec3::ONE),
        Model::new("models/robot.tscene"),
        AnimationPlayer::new("idle"),
    ));
    world.set_parent(body, robot).expect("both entities exist");

    world.spawn((
        Name::new("Wind"),
        Transform::IDENTITY,
        AudioSource {
            volume: 0.35,
            looping: true,
            spatial: false,
            ..AudioSource::new("sounds/wind.wav")
        },
    ));
    world
}

/// The sample rate of the sounds: enough for a chime and wind, and half
/// the size of 44.1 kHz.
const SAMPLE_RATE: u32 = 22_050;

/// 16-bit mono WAV.
fn wav(samples: Vec<f32>) -> Vec<u8> {
    Sound::from_samples(SAMPLE_RATE, 1, samples).to_wav()
}

/// A bell-like chord that rings out: the sound of a beacon lighting.
fn chime() -> Vec<f32> {
    let seconds = 2.5;
    let count = (seconds * SAMPLE_RATE as f32) as usize;
    // A major chord with a bright partial; higher notes fade sooner.
    let partials = [
        (523.25, 0.5, 1.2),
        (659.25, 0.35, 1.0),
        (783.99, 0.3, 0.9),
        (2093.0, 0.12, 0.4),
    ];
    (0..count)
        .map(|i| {
            let t = i as f32 / SAMPLE_RATE as f32;
            let attack = (t / 0.005).min(1.0);
            let sum: f32 = partials
                .iter()
                .map(|&(frequency, amplitude, decay)| {
                    amplitude * (-t / decay).exp() * (std::f32::consts::TAU * frequency * t).sin()
                })
                .sum();
            0.6 * attack * sum
        })
        .collect()
}

/// Wind: filtered noise whose strength rises and falls, made to loop
/// without a click.
fn wind() -> Vec<f32> {
    let seconds = 6.0;
    let count = (seconds * SAMPLE_RATE as f32) as usize;
    let fade = SAMPLE_RATE as usize / 2;
    // A fixed generator, so the file is the same on every run.
    let mut state: u32 = 0x1234_5678;
    let mut noise = || {
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        state as f32 / u32::MAX as f32 * 2.0 - 1.0
    };
    let mut low = 0.0;
    let mut lower = 0.0;
    let raw: Vec<f32> = (0..count + fade)
        .map(|i| {
            let t = i as f32 / SAMPLE_RATE as f32;
            // Gusts: slow changes in strength, whole periods in the loop.
            let gust = 0.6
                + 0.25 * (std::f32::consts::TAU * t / 3.0).sin()
                + 0.15 * (std::f32::consts::TAU * t / 2.0 + 1.0).sin();
            low += 0.04 * (noise() - low);
            lower += 0.1 * (low - lower);
            lower * gust * 3.0
        })
        .collect();
    // The extra tail fades into the start, so the end meets the start.
    let mut samples = raw[..count].to_vec();
    for i in 0..fade {
        let w = i as f32 / fade as f32;
        samples[i] = samples[i] * w + raw[count + i] * (1.0 - w);
    }
    samples
}

fn write(path: &Path, bytes: &[u8]) -> Result<(), String> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    std::fs::write(path, bytes).map_err(|e| format!("{}: {e}", path.display()))?;
    println!("wrote {}", path.display());
    Ok(())
}

fn run(assets: &Path) -> Result<(), String> {
    for (name, scene) in models() {
        write(
            &assets.join("models").join(format!("{name}.tscene")),
            &write_scene(&scene),
        )?;
    }
    write(&assets.join("sounds/chime.wav"), &wav(chime()))?;
    write(&assets.join("sounds/wind.wav"), &wav(wind()))?;
    let mut world = island();
    let text = world
        .save_scene(&components::registry())
        .map_err(|e| e.to_string())?;
    write(
        &assets.join("scenes").join("island.scene.ron"),
        text.as_bytes(),
    )
}

fn main() -> ExitCode {
    let assets = std::env::args().nth(1).map_or_else(
        || PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("assets"),
        PathBuf::from,
    );
    match run(&assets) {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("{err}");
            ExitCode::FAILURE
        }
    }
}
