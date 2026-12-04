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
use tessaly::assets::{MaterialData, MeshData, NodeData, SceneData, shapes, write_scene};
use tessaly::audio::AudioSource;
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

/// The robot, with its feet at the origin, facing -Z.
fn robot() -> SceneData {
    let metal = material([0.78, 0.80, 0.84], 0.35, 0.7);
    let dark = material([0.12, 0.12, 0.14], 0.6, 0.2);
    model(
        "robot",
        vec![
            part(
                ball(),
                dark.clone(),
                Vec3::new(0.0, 0.25, 0.0),
                Vec3::splat(0.25),
            ),
            part(
                cylinder(0.3, 0.6),
                metal.clone(),
                Vec3::new(0.0, 0.3, 0.0),
                Vec3::ONE,
            ),
            part(ball(), metal, Vec3::new(0.0, 1.12, 0.0), Vec3::splat(0.27)),
            part(
                cube(),
                glowing([0.2, 0.9, 1.0], [0.6, 3.0, 3.5]),
                Vec3::new(0.0, 1.16, -0.24),
                Vec3::new(0.3, 0.08, 0.06),
            ),
            part(
                cylinder(0.02, 0.22),
                dark,
                Vec3::new(0.0, 1.36, 0.0),
                Vec3::ONE,
            ),
            part(
                ball(),
                glowing([1.0, 0.5, 0.2], [4.0, 1.6, 0.4]),
                Vec3::new(0.0, 1.6, 0.0),
                Vec3::splat(0.05),
            ),
        ],
    )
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
    crate_at(&mut world, "Crate 2", Vec3::new(0.0, 0.0, -24.0));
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
fn wav(samples: &[f32]) -> Vec<u8> {
    let data_len = u32::try_from(samples.len() * 2).expect("short sounds");
    let mut bytes = Vec::with_capacity(44 + samples.len() * 2);
    bytes.extend_from_slice(b"RIFF");
    bytes.extend_from_slice(&(36 + data_len).to_le_bytes());
    bytes.extend_from_slice(b"WAVEfmt ");
    bytes.extend_from_slice(&16u32.to_le_bytes());
    bytes.extend_from_slice(&1u16.to_le_bytes()); // PCM
    bytes.extend_from_slice(&1u16.to_le_bytes()); // mono
    bytes.extend_from_slice(&SAMPLE_RATE.to_le_bytes());
    bytes.extend_from_slice(&(SAMPLE_RATE * 2).to_le_bytes());
    bytes.extend_from_slice(&2u16.to_le_bytes());
    bytes.extend_from_slice(&16u16.to_le_bytes());
    bytes.extend_from_slice(b"data");
    bytes.extend_from_slice(&data_len.to_le_bytes());
    for sample in samples {
        let value = (sample.clamp(-1.0, 1.0) * f32::from(i16::MAX)) as i16;
        bytes.extend_from_slice(&value.to_le_bytes());
    }
    bytes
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
    write(&assets.join("sounds/chime.wav"), &wav(&chime()))?;
    write(&assets.join("sounds/wind.wav"), &wav(&wind()))?;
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
