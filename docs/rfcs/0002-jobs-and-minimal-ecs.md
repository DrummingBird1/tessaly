# RFC 0002: The job system and the minimal ECS

- **Status:** Draft
- **Author(s):** Tessaly contributors
- **Pull request:** the M2 pull request that implements `tessaly_jobs` and `tessaly_ecs`

## Summary

This RFC describes the first versions of `tessaly_jobs` (ADR 0014) and
`tessaly_ecs` (ADR 0007), which milestone M2 needs to drive a scene: a
work-stealing job system with priorities and scoped jobs, and a minimal
archetype ECS with queries that can run in parallel on it. An implementation
accompanies the RFC.

## Motivation

The M2 vertical slice walks a camera through a large scene. Updating
transforms, culling and preparing draws for thousands of objects should use
every core, and gameplay code needs a place to keep its data. Both crates
are core crates, so their shape should be agreed before the renderer and the
asset pipeline depend on them.

## Design

### Job system (`tessaly_jobs`)

- **`JobSystem::new(workers)`** starts worker threads named
  `tessaly-worker-N`. `with_default_workers()` uses one per core minus one.
- **Queues.** Each worker has a local LIFO deque (`crossbeam-deque`). There
  are three global injectors, one per `Priority` (`High`, `Normal`, `Low`).
  `Normal` jobs spawned from a worker go to its local deque; everything else
  goes to an injector.
- **Order of work.** A thread looking for work takes, in order: a high
  priority job, its local queue (refilled in batches from the normal
  injector), the normal injector, other workers' queues, and finally a low
  priority job.
- **Sleeping.** Idle workers sleep on a condition variable. Spawning bumps an
  epoch counter and wakes a worker only if one is asleep; the epoch check
  under the lock prevents lost wake-ups. A 50 ms timeout is a safety net.
- **Scopes.** `JobSystem::scope(|s| ...)` lets jobs borrow from the caller's
  stack, like `std::thread::scope`. Jobs may spawn more jobs into the same
  scope. The calling thread executes queued jobs while it waits, so a scope
  inside a job does not deadlock even with one worker. A panic in a job is
  caught, the other jobs still finish, and the first panic is resumed on the
  thread that opened the scope.
- **Detached jobs.** `JobSystem::spawn(priority, f)` runs a `'static` job. A
  panic is logged and does not stop the worker.
- **Helpers.** `for_each_chunk_mut` splits a slice into chunks and processes
  them in parallel.
- **Shutdown.** Dropping the system waits for running jobs and discards
  detached jobs that have not started.

### ECS (`tessaly_ecs`)

- **Entities** are a 32-bit index plus a 32-bit generation. A despawned
  index is reused with the next generation, so stale IDs never resolve.
  `to_bits`/`from_bits` pack an entity into a `u64`. Stable IDs across save
  and load are designed in M3 with serialization.
- **Components** are any `Send + Sync + 'static` type. There is no derive and
  no registration.
- **Storage.** Entities with the same set of component types share an
  archetype, which stores one `Vec<T>` per type (structure of arrays) plus
  the entity of each row. Columns are type-erased behind a small trait;
  the ECS has no `unsafe` code.
- **Changes.** `spawn` takes a tuple bundle (`(Pos, Vel)`, or `(Pos,)` for one
  component). `insert` and `remove` move the entity to another archetype; the
  transitions are cached per archetype and type. `despawn` swap-removes the
  row and fixes the entity that took its place.
- **Queries.** `world.query::<Q>()` on `&World` accepts read-only queries;
  `world.query_mut::<Q>()` on `&mut World` allows `&mut T`. `Q` is `&T`,
  `&mut T`, `Entity`, `Option<&T>`, `Option<&mut T>`, or a tuple of up to eight
  of them. A type may appear only once, which is checked when the query is
  created. A query borrows each matching archetype's columns as slices, so
  iteration is a plain slice walk.
- **Parallel iteration.** `Query::par_for_each(&jobs, batch_size, f)` splits
  each archetype's slices into batches and runs them as scoped jobs. Mutable
  slices are split with `split_at_mut`, so parallel writes stay in safe code.
- **Resources** are global values, one per type: `insert_resource`,
  `resource`, `resource_mut`, `remove_resource`.
- **Schedules** run `FnMut(&mut World)` systems in order. Parallel schedules
  that infer dependencies from system access are M3 work.

## Performance and safety

Iteration is a linear walk over contiguous slices. Creating a query scans the
archetype list and allocates one small vector; the number of archetypes is
expected to stay in the hundreds. Moving an entity between archetypes does
one dynamic call per column. Spawning a known bundle type does one hash
lookup.

The job system has one `unsafe` block: a scoped job is boxed with the scope's
lifetime and stored as `'static`. It is sound because `scope` returns, by
value or by unwinding, only after every job spawned in it completed and
dropped its closure. The same argument underlies `std::thread::scope` and
rayon's scopes. `Scope<'scope>` is invariant in `'scope`.

## Alternatives

- **rayon** for parallelism: excellent, but ADR 0014 rejects it for the core
  because it has no priorities or frame-aware scheduling.
- **Sparse-set storage** (one map per component type): cheap insert and
  remove, slower iteration over several components. Archetypes favour the
  iteration that dominates frame time (ADR 0007).
- **Blob columns** with raw pointers and layouts, as `bevy_ecs` uses: avoids
  the dynamic call per column on archetype moves, but needs `unsafe` code. It
  can replace the boxed columns later without changing the public API.
- **A lending iterator** instead of collecting matched slices into a vector:
  saves one allocation per query, at the cost of a less ergonomic API.

## Migration

Both crates were placeholders, so nothing breaks.

## Unresolved questions

- Frame pipelining (simulating frame N+1 while frame N renders): which
  scheduling primitive the renderer needs, decided with the M2 renderer work.
- Tracy zones for jobs and systems, added with the profiling work in M2.
- Whether `par_for_each` should choose the batch size itself.
- Query filters such as `With<T>` and `Without<T>`, and caching matched
  archetypes per query.
