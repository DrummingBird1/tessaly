//! ECS benchmarks: spawning, iterating with one thread and with jobs, and
//! adding a component (which moves an entity to another archetype).

use std::hint::black_box;

use criterion::{BatchSize, Criterion, criterion_group, criterion_main};
use tessaly_ecs::{Schedule, System, World};
use tessaly_jobs::JobSystem;

#[derive(Clone, Copy)]
struct Position([f32; 3]);
#[derive(Clone, Copy)]
struct Velocity([f32; 3]);
struct Tag;

const ENTITIES: usize = 10_000;

fn world() -> World {
    let mut world = World::new();
    for i in 0..ENTITIES {
        let p = Position([i as f32, 0.0, 0.0]);
        let v = Velocity([1.0, 0.5, 0.25]);
        if i % 4 == 0 {
            world.spawn((p, v, Tag));
        } else {
            world.spawn((p, v));
        }
    }
    world
}

fn integrate(p: &mut Position, v: &Velocity) {
    for axis in 0..3 {
        p.0[axis] += v.0[axis] * 0.016;
    }
}

fn benches(c: &mut Criterion) {
    c.bench_function("ecs/spawn 10k", |b| b.iter(|| black_box(world())));

    let mut w = world();
    c.bench_function("ecs/iterate 10k", |b| {
        b.iter(|| {
            for (mut p, v) in w.query_mut::<(&mut Position, &Velocity)>() {
                integrate(&mut p, v);
            }
        });
    });

    let jobs = JobSystem::new(4);
    c.bench_function("ecs/par_for_each 10k", |b| {
        b.iter(|| {
            w.query_mut::<(&mut Position, &Velocity)>()
                .par_for_each(&jobs, 1024, |(mut p, v)| integrate(&mut p, v));
        });
    });

    // Four independent systems over the same entities: one stage.
    let schedule = || {
        let mut schedule = Schedule::new();
        schedule.add(
            System::new("integrate", |ctx| {
                for (mut p, v) in ctx.query::<(&mut Position, &Velocity)>() {
                    integrate(&mut p, v);
                }
            })
            .writes::<Position>()
            .reads::<Velocity>(),
        );
        for (name, axis) in [("sum x", 0), ("sum y", 1), ("sum z", 2)] {
            schedule.add(
                System::new(name, move |ctx| {
                    let sum: f32 = ctx
                        .query::<&Velocity>()
                        .into_iter()
                        .map(|v| v.0[axis])
                        .sum();
                    black_box(sum);
                })
                .reads::<Velocity>(),
            );
        }
        schedule
    };
    let mut sequential = schedule();
    c.bench_function("ecs/schedule 4 systems 10k", |b| {
        b.iter(|| sequential.run(&mut w));
    });
    let mut parallel = schedule();
    c.bench_function("ecs/schedule parallel 4 systems 10k", |b| {
        b.iter(|| parallel.run_parallel(&mut w, &jobs));
    });

    c.bench_function("ecs/insert component 1k", |b| {
        b.iter_batched(
            || {
                let mut world = World::new();
                let entities: Vec<_> = (0..1000)
                    .map(|_| world.spawn((Position([0.0; 3]),)))
                    .collect();
                (world, entities)
            },
            |(mut world, entities)| {
                for e in entities {
                    world.insert(e, Velocity([1.0; 3])).unwrap();
                }
                world
            },
            BatchSize::SmallInput,
        );
    });
}

criterion_group!(ecs, benches);
criterion_main!(ecs);
