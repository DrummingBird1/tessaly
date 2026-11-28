# ADR 0014: Work-stealing job system

- **Status:** Accepted
- **Date:** 2026-11-28

## Context

Frame time on modern CPUs depends on keeping all cores busy with simulation, render preparation and asset streaming at the same time.

## Decision

`tessaly_jobs` is a work-stealing job system built on `crossbeam-deque`, with job priorities and frame pipelining (simulation of frame N+1 overlaps rendering of frame N). The ECS scheduler and the render graph submit work to it. General-purpose pools such as rayon are not used in the core.

## Consequences

Control over priorities, latency and frame pipelining. A custom scheduler is subtle code that needs thorough tests and profiling; Tracy is integrated from the start.

## Alternatives considered

- rayon: excellent for data parallelism, but no priorities or frame-aware scheduling.
- An async runtime such as tokio: made for I/O, not for CPU-bound frame work.
