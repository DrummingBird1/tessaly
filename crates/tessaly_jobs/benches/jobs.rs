//! Job system benchmarks: the cost of a job, and a parallel loop.

use std::hint::black_box;
use std::sync::atomic::{AtomicUsize, Ordering};

use criterion::{Criterion, criterion_group, criterion_main};
use tessaly_jobs::JobSystem;

fn benches(c: &mut Criterion) {
    let jobs = JobSystem::new(4);

    c.bench_function("jobs/scope 1k empty jobs", |b| {
        b.iter(|| {
            let count = AtomicUsize::new(0);
            jobs.scope(|s| {
                for _ in 0..1000 {
                    s.spawn(|_| {
                        count.fetch_add(1, Ordering::Relaxed);
                    });
                }
            });
            black_box(count.into_inner())
        });
    });

    let mut data = vec![1.0f32; 1 << 20];
    c.bench_function("jobs/for_each_chunk_mut 1M", |b| {
        b.iter(|| {
            jobs.for_each_chunk_mut(&mut data, 16 * 1024, |_, chunk| {
                for x in chunk {
                    *x = (*x * 1.0001).sqrt();
                }
            });
        });
    });
}

criterion_group!(jobs, benches);
criterion_main!(jobs);
