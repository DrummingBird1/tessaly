//! Asset processing benchmarks: mip generation, tangents, and writing and
//! reading cooked scenes and KTX2 textures.

use std::hint::black_box;

use criterion::{Criterion, criterion_group, criterion_main};
use tessaly_assets::{
    MaterialData, NodeData, SceneData, TextureData, TextureFormat, generate_mips,
    generate_tangents, read_ktx2, read_scene, shapes, write_ktx2, write_scene,
};
use tessaly_math::Transform;

const SIZE: u32 = 512;

fn image() -> Vec<u8> {
    (0..SIZE * SIZE)
        .flat_map(|i| {
            let (x, y) = (i % SIZE, i / SIZE);
            [(x ^ y) as u8, x as u8, y as u8, 255]
        })
        .collect()
}

fn scene() -> SceneData {
    let meshes = vec![
        shapes::sphere(32, 64, 0),
        shapes::cuboid(tessaly_math::Vec3::ONE, 1.0, 0),
    ];
    let nodes = (0..1000)
        .map(|i| NodeData {
            name: format!("node {i}"),
            parent: None,
            transform: Transform::default(),
            mesh: Some(i % 2),
            skin: None,
        })
        .collect();
    SceneData {
        meshes,
        materials: vec![MaterialData::default()],
        textures: Vec::new(),
        nodes,
        animations: Vec::new(),
        skins: Vec::new(),
    }
}

fn benches(c: &mut Criterion) {
    let level0 = image();
    c.bench_function("assets/mips 512 sRGB", |b| {
        b.iter(|| {
            generate_mips(
                SIZE,
                SIZE,
                TextureFormat::Rgba8Srgb,
                black_box(level0.clone()),
            )
        });
    });

    let sphere = shapes::sphere(64, 128, 0);
    c.bench_function("assets/tangents 8k vertices", |b| {
        b.iter_batched_ref(
            || sphere.vertices.clone(),
            |vertices| generate_tangents(vertices, &sphere.indices),
            criterion::BatchSize::SmallInput,
        );
    });

    let scene = scene();
    let bytes = write_scene(&scene);
    c.bench_function("assets/write scene", |b| {
        b.iter(|| write_scene(black_box(&scene)))
    });
    c.bench_function("assets/read scene", |b| {
        b.iter(|| read_scene(black_box(&bytes)).unwrap());
    });

    let texture = TextureData {
        name: "bench".to_owned(),
        width: SIZE,
        height: SIZE,
        format: TextureFormat::Rgba8Srgb,
        mips: generate_mips(SIZE, SIZE, TextureFormat::Rgba8Srgb, level0),
    };
    let ktx2 = write_ktx2(&texture);
    c.bench_function("assets/read ktx2", |b| {
        b.iter(|| read_ktx2(black_box(&ktx2), String::new()).unwrap());
    });
}

criterion_group!(assets, benches);
criterion_main!(assets);
