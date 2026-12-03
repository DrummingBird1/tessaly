//! Physics benchmarks: one frame of a pile of boxes, including the sync with
//! the ECS, on one thread and on the engine's job system.

use std::hint::black_box;
use std::sync::Arc;

use criterion::{BatchSize, Criterion, criterion_group, criterion_main};
use tessaly_ecs::World;
use tessaly_jobs::JobSystem;
use tessaly_math::{Transform, Vec3};
use tessaly_physics::{Collider, Physics, PhysicsSettings, RigidBody, step_physics};

const BOXES: usize = 1000;
const DT: f32 = 1.0 / 60.0;

/// A floor and a 10 x 10 x 10 stack of boxes, stepped `settle` times.
fn world(physics: Physics, settle: usize) -> World {
    let mut world = World::new();
    world.insert_resource(physics);
    world.spawn((
        Transform::from_translation(Vec3::new(0.0, -1.0, 0.0)),
        RigidBody::fixed(),
        Collider::cuboid(100.0, 1.0, 100.0),
    ));
    for i in 0..BOXES {
        let (x, y, z) = (i % 10, i / 100, (i / 10) % 10);
        world.spawn((
            Transform::from_translation(Vec3::new(
                x as f32 * 1.1,
                0.5 + y as f32 * 1.05,
                z as f32 * 1.1,
            )),
            RigidBody::dynamic(),
            Collider::cuboid(0.5, 0.5, 0.5),
        ));
    }
    for _ in 0..settle {
        step_physics(&mut world, DT);
    }
    world
}

fn benches(c: &mut Criterion) {
    let settings = PhysicsSettings::default();
    let jobs = Arc::new(JobSystem::new(4));

    // One step of a pile that is still settling: every body is awake.
    c.bench_function("physics/step 1k awake boxes", |b| {
        b.iter_batched(
            || world(Physics::single_threaded(settings).unwrap(), 5),
            |mut w| {
                step_physics(&mut w, DT);
                w
            },
            BatchSize::PerIteration,
        );
    });
    c.bench_function("physics/step 1k awake boxes on jobs", |b| {
        b.iter_batched(
            || world(Physics::with_jobs(settings, jobs.clone()).unwrap(), 5),
            |mut w| {
                step_physics(&mut w, DT);
                w
            },
            BatchSize::PerIteration,
        );
    });

    // A pile that has gone to sleep: what the sync with the ECS costs.
    let mut w = world(Physics::single_threaded(settings).unwrap(), 600);
    c.bench_function("physics/step 1k sleeping boxes", |b| {
        b.iter(|| step_physics(black_box(&mut w), DT));
    });
}

criterion_group!(physics, benches);
criterion_main!(physics);
