//! Frustum culling of bounding boxes, as the renderer does for every
//! instance each frame.

use std::hint::black_box;

use criterion::{Criterion, criterion_group, criterion_main};
use tessaly_math::{Aabb, Frustum, Mat4, Vec3};

fn benches(c: &mut Criterion) {
    let view = Mat4::look_at_rh(Vec3::new(0.0, 5.0, 20.0), Vec3::ZERO, Vec3::Y);
    let projection = Mat4::perspective_rh(60f32.to_radians(), 16.0 / 9.0, 0.1, 200.0);
    let frustum = Frustum::from_view_projection(&(projection * view));
    // A 100 x 100 grid of unit boxes around the camera.
    let boxes: Vec<Aabb> = (0..10_000)
        .map(|i| {
            let center = Vec3::new((i % 100) as f32 - 50.0, 0.0, (i / 100) as f32 - 50.0) * 2.0;
            Aabb {
                min: center - Vec3::splat(0.5),
                max: center + Vec3::splat(0.5),
            }
        })
        .collect();
    let transform = Mat4::from_rotation_y(0.3);

    c.bench_function("culling/10k boxes", |b| {
        b.iter(|| {
            boxes
                .iter()
                .filter(|aabb| frustum.intersects_aabb(black_box(aabb)))
                .count()
        });
    });
    c.bench_function("culling/10k transformed boxes", |b| {
        b.iter(|| {
            boxes
                .iter()
                .filter(|aabb| frustum.intersects_aabb(&aabb.transformed(black_box(&transform))))
                .count()
        });
    });
}

criterion_group!(culling, benches);
criterion_main!(culling);
