//! Work-stealing job system with priorities.
//!
//! A [`JobSystem`] owns a fixed set of worker threads. Each worker has a local
//! queue, and idle workers steal from the others (see ADR 0014). Work enters
//! the system in two ways:
//!
//! - [`JobSystem::scope`] runs jobs that may borrow data from the caller's
//!   stack. It returns only after every job spawned in the scope finished, and
//!   the calling thread executes jobs while it waits.
//! - [`JobSystem::spawn`] starts a detached `'static` job.
//!
//! Every job has a [`Priority`]. Workers take high-priority work first, and
//! low-priority work only when nothing else is queued.
//!
//! ```
//! use tessaly_jobs::JobSystem;
//!
//! let jobs = JobSystem::new(2);
//! let mut values = vec![1, 2, 3, 4, 5, 6];
//! jobs.for_each_chunk_mut(&mut values, 2, |_, chunk| {
//!     for v in chunk {
//!         *v *= 10;
//!     }
//! });
//! assert_eq!(values, [10, 20, 30, 40, 50, 60]);
//! ```

use std::any::Any;
use std::cell::RefCell;
use std::marker::PhantomData;
use std::panic::{self, AssertUnwindSafe};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use crossbeam_deque::{Injector, Steal, Stealer, Worker};

/// How urgently a job should run.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Priority {
    /// Work on the critical path of the current frame.
    High,
    /// Ordinary work.
    #[default]
    Normal,
    /// Background work, such as streaming, that runs when nothing else waits.
    Low,
}

type Job = Box<dyn FnOnce() + Send + 'static>;

/// How long an idle thread sleeps before it looks for work again, in case a
/// wake-up was missed. Wake-ups are not expected to be missed; this is a
/// safety net, not the normal path.
const IDLE_TIMEOUT: Duration = Duration::from_millis(50);

/// How long a thread waiting for a scope sleeps before it looks for new jobs
/// to help with.
const SCOPE_POLL: Duration = Duration::from_millis(1);

static NEXT_POOL_ID: AtomicUsize = AtomicUsize::new(0);

thread_local! {
    /// The local queue of the job system this thread works for, if any.
    static LOCAL: RefCell<Option<LocalQueue>> = const { RefCell::new(None) };
}

struct LocalQueue {
    pool: usize,
    worker: Worker<Job>,
}

struct Shared {
    id: usize,
    high: Injector<Job>,
    normal: Injector<Job>,
    low: Injector<Job>,
    stealers: Vec<Stealer<Job>>,
    /// Incremented every time a job is queued, so a thread about to sleep can
    /// tell whether work arrived since it last looked.
    epoch: AtomicU64,
    sleepers: AtomicUsize,
    sleep_lock: Mutex<()>,
    wake: Condvar,
    shutdown: AtomicBool,
}

impl Shared {
    fn push(&self, priority: Priority, job: Job) {
        let job = match priority {
            Priority::Normal => self.push_local(job),
            _ => Some(job),
        };
        if let Some(job) = job {
            match priority {
                Priority::High => self.high.push(job),
                Priority::Normal => self.normal.push(job),
                Priority::Low => self.low.push(job),
            }
        }
        self.epoch.fetch_add(1, Ordering::SeqCst);
        if self.sleepers.load(Ordering::SeqCst) > 0 {
            let _guard = lock(&self.sleep_lock);
            self.wake.notify_one();
        }
    }

    /// Pushes to this thread's local queue when it is a worker of this
    /// system. Returns the job back otherwise.
    fn push_local(&self, job: Job) -> Option<Job> {
        LOCAL.with_borrow(|local| match local {
            Some(local) if local.pool == self.id => {
                local.worker.push(job);
                None
            }
            _ => Some(job),
        })
    }

    fn pop_local(&self) -> Option<Job> {
        LOCAL.with_borrow(|local| match local {
            Some(local) if local.pool == self.id => local
                .worker
                .pop()
                .or_else(|| steal(|| self.normal.steal_batch_and_pop(&local.worker))),
            _ => None,
        })
    }

    /// Finds the next job to run, in priority order.
    fn find_job(&self) -> Option<Job> {
        steal(|| self.high.steal())
            .or_else(|| self.pop_local())
            .or_else(|| steal(|| self.normal.steal()))
            .or_else(|| {
                self.stealers
                    .iter()
                    .find_map(|stealer| steal(|| stealer.steal()))
            })
            .or_else(|| steal(|| self.low.steal()))
    }
}

/// Retries a steal until it succeeds or the queue is empty.
fn steal(mut f: impl FnMut() -> Steal<Job>) -> Option<Job> {
    loop {
        match f() {
            Steal::Success(job) => return Some(job),
            Steal::Empty => return None,
            Steal::Retry => {}
        }
    }
}

/// Locks a mutex that guards no data, ignoring poisoning.
fn lock(mutex: &Mutex<()>) -> MutexGuard<'_, ()> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn worker_main(shared: Arc<Shared>, worker: Worker<Job>) {
    LOCAL.set(Some(LocalQueue {
        pool: shared.id,
        worker,
    }));
    while !shared.shutdown.load(Ordering::Acquire) {
        let seen = shared.epoch.load(Ordering::SeqCst);
        if let Some(job) = shared.find_job() {
            job();
            continue;
        }
        let guard = lock(&shared.sleep_lock);
        shared.sleepers.fetch_add(1, Ordering::SeqCst);
        // `push` increments the epoch before it reads `sleepers`, and this
        // thread increments `sleepers` before it reads the epoch. With
        // sequentially consistent ordering at least one side sees the other,
        // so a job is never queued while every worker sleeps unnotified.
        if shared.epoch.load(Ordering::SeqCst) == seen && !shared.shutdown.load(Ordering::Acquire) {
            let _ = shared.wake.wait_timeout(guard, IDLE_TIMEOUT);
        }
        shared.sleepers.fetch_sub(1, Ordering::SeqCst);
    }
    LOCAL.set(None);
}

/// A pool of worker threads that run jobs.
///
/// Dropping the job system waits for running jobs to finish. Detached jobs
/// that have not started yet are discarded.
pub struct JobSystem {
    shared: Arc<Shared>,
    threads: Vec<JoinHandle<()>>,
}

impl JobSystem {
    /// Starts a job system with `workers` worker threads (at least one).
    pub fn new(workers: usize) -> Self {
        let workers = workers.max(1);
        let queues: Vec<Worker<Job>> = (0..workers).map(|_| Worker::new_lifo()).collect();
        let shared = Arc::new(Shared {
            id: NEXT_POOL_ID.fetch_add(1, Ordering::Relaxed),
            high: Injector::new(),
            normal: Injector::new(),
            low: Injector::new(),
            stealers: queues.iter().map(Worker::stealer).collect(),
            epoch: AtomicU64::new(0),
            sleepers: AtomicUsize::new(0),
            sleep_lock: Mutex::new(()),
            wake: Condvar::new(),
            shutdown: AtomicBool::new(false),
        });
        let threads = queues
            .into_iter()
            .enumerate()
            .map(|(i, queue)| {
                let shared = Arc::clone(&shared);
                thread::Builder::new()
                    .name(format!("tessaly-worker-{i}"))
                    .spawn(move || worker_main(shared, queue))
                    .expect("failed to start a worker thread")
            })
            .collect();
        Self { shared, threads }
    }

    /// Starts a job system with one worker per CPU core, minus one for the
    /// thread that creates it.
    pub fn with_default_workers() -> Self {
        let cores = thread::available_parallelism().map_or(1, |n| n.get());
        Self::new(cores.saturating_sub(1))
    }

    /// Number of worker threads.
    pub fn worker_count(&self) -> usize {
        self.threads.len()
    }

    /// Starts a detached job.
    ///
    /// A panic inside the job is logged and does not stop the worker.
    pub fn spawn(&self, priority: Priority, f: impl FnOnce() + Send + 'static) {
        self.shared.push(
            priority,
            Box::new(move || {
                if panic::catch_unwind(AssertUnwindSafe(f)).is_err() {
                    log::error!("a detached job panicked");
                }
            }),
        );
    }

    /// Runs `f` with a [`Scope`] in which jobs can borrow data from the
    /// caller, and waits until every job spawned in the scope finished.
    ///
    /// The calling thread runs queued jobs while it waits, so a scope may be
    /// opened from inside another job without deadlocking.
    ///
    /// If `f` or any job panics, the panic is resumed on the calling thread
    /// after all jobs finished.
    pub fn scope<'scope, F, R>(&self, f: F) -> R
    where
        F: FnOnce(&Scope<'scope>) -> R,
    {
        let scope = Scope {
            shared: Arc::clone(&self.shared),
            state: Arc::new(ScopeState::default()),
            _marker: PhantomData,
        };
        let result = panic::catch_unwind(AssertUnwindSafe(|| f(&scope)));
        scope.wait();
        let job_panic = scope
            .state
            .panic
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        match result {
            Err(payload) => panic::resume_unwind(payload),
            Ok(_) if job_panic.is_some() => panic::resume_unwind(job_panic.expect("checked above")),
            Ok(value) => value,
        }
    }

    /// Splits `data` into chunks of at most `chunk_size` elements and calls
    /// `f` with each chunk's start index and contents, in parallel.
    pub fn for_each_chunk_mut<T, F>(&self, data: &mut [T], chunk_size: usize, f: F)
    where
        T: Send,
        F: Fn(usize, &mut [T]) + Sync,
    {
        let chunk_size = chunk_size.max(1);
        let f = &f;
        self.scope(|s| {
            for (i, chunk) in data.chunks_mut(chunk_size).enumerate() {
                s.spawn(move |_| f(i * chunk_size, chunk));
            }
        });
    }
}

impl Default for JobSystem {
    fn default() -> Self {
        Self::with_default_workers()
    }
}

impl Drop for JobSystem {
    fn drop(&mut self) {
        self.shared.shutdown.store(true, Ordering::Release);
        {
            let _guard = lock(&self.shared.sleep_lock);
            self.shared.wake.notify_all();
        }
        for thread in self.threads.drain(..) {
            if thread.join().is_err() {
                log::error!("a worker thread panicked");
            }
        }
    }
}

impl std::fmt::Debug for JobSystem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("JobSystem")
            .field("workers", &self.threads.len())
            .finish_non_exhaustive()
    }
}

#[derive(Default)]
struct ScopeState {
    pending: AtomicUsize,
    panic: Mutex<Option<Box<dyn Any + Send>>>,
    done_lock: Mutex<()>,
    done: Condvar,
}

impl ScopeState {
    fn complete(&self) {
        if self.pending.fetch_sub(1, Ordering::AcqRel) == 1 {
            let _guard = lock(&self.done_lock);
            self.done.notify_all();
        }
    }
}

/// Spawns jobs that may borrow data living at least as long as `'scope`.
///
/// Created by [`JobSystem::scope`].
pub struct Scope<'scope> {
    shared: Arc<Shared>,
    state: Arc<ScopeState>,
    /// Makes `'scope` invariant, so a scope cannot be treated as shorter or
    /// longer than it is.
    _marker: PhantomData<fn(&'scope ()) -> &'scope ()>,
}

impl<'scope> Scope<'scope> {
    /// Spawns a job with [`Priority::Normal`].
    pub fn spawn<F>(&self, f: F)
    where
        F: FnOnce(&Scope<'scope>) + Send + 'scope,
    {
        self.spawn_with_priority(Priority::Normal, f);
    }

    /// Spawns a job with the given priority.
    pub fn spawn_with_priority<F>(&self, priority: Priority, f: F)
    where
        F: FnOnce(&Scope<'scope>) + Send + 'scope,
    {
        self.state.pending.fetch_add(1, Ordering::AcqRel);
        let scope = Scope {
            shared: Arc::clone(&self.shared),
            state: Arc::clone(&self.state),
            _marker: PhantomData,
        };
        let job: Box<dyn FnOnce() + Send + 'scope> = Box::new(move || {
            // `f` is consumed by the call, so everything it borrows is
            // released before the scope learns that the job is done.
            if let Err(payload) = panic::catch_unwind(AssertUnwindSafe(|| f(&scope))) {
                let mut slot = scope
                    .state
                    .panic
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner);
                slot.get_or_insert(payload);
            }
            scope.state.complete();
        });
        // SAFETY: The job may borrow data that lives for `'scope`. The scope
        // that created it does not return (normally or by unwinding) until
        // `pending` is zero, which happens only after the job ran to
        // completion and dropped `f`. The job never outlives the borrowed
        // data, so treating it as `'static` is sound.
        let job: Job = unsafe {
            std::mem::transmute::<Box<dyn FnOnce() + Send + 'scope>, Box<dyn FnOnce() + Send>>(job)
        };
        self.shared.push(priority, job);
    }

    /// Runs jobs until every job of this scope finished.
    fn wait(&self) {
        loop {
            if self.state.pending.load(Ordering::Acquire) == 0 {
                return;
            }
            if let Some(job) = self.shared.find_job() {
                job();
                continue;
            }
            let guard = lock(&self.state.done_lock);
            if self.state.pending.load(Ordering::Acquire) == 0 {
                return;
            }
            let _ = self.state.done.wait_timeout(guard, SCOPE_POLL);
        }
    }
}

impl std::fmt::Debug for Scope<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Scope")
            .field("pending", &self.state.pending.load(Ordering::Relaxed))
            .finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;
    use std::sync::{Barrier, Mutex};

    #[test]
    fn scope_runs_every_job() {
        let jobs = JobSystem::new(3);
        let counter = AtomicUsize::new(0);
        jobs.scope(|s| {
            for _ in 0..1000 {
                s.spawn(|_| {
                    counter.fetch_add(1, Ordering::Relaxed);
                });
            }
        });
        assert_eq!(counter.load(Ordering::Relaxed), 1000);
    }

    #[test]
    fn nested_spawns_finish_before_scope_returns() {
        let jobs = JobSystem::new(2);
        let counter = AtomicUsize::new(0);
        jobs.scope(|s| {
            for _ in 0..10 {
                s.spawn(|s| {
                    for _ in 0..10 {
                        s.spawn(|_| {
                            counter.fetch_add(1, Ordering::Relaxed);
                        });
                    }
                });
            }
        });
        assert_eq!(counter.load(Ordering::Relaxed), 100);
    }

    #[test]
    fn scope_returns_value_and_borrows_stack() {
        let jobs = JobSystem::new(2);
        let mut data = vec![0u32; 1000];
        jobs.for_each_chunk_mut(&mut data, 64, |start, chunk| {
            for (i, v) in chunk.iter_mut().enumerate() {
                *v = (start + i) as u32;
            }
        });
        assert!(data.iter().enumerate().all(|(i, &v)| v == i as u32));
        let sum = jobs.scope(|_| data.iter().sum::<u32>());
        assert_eq!(sum, (0..1000).sum());
    }

    #[test]
    fn scope_inside_a_job_does_not_deadlock() {
        let jobs = JobSystem::new(1);
        let counter = AtomicUsize::new(0);
        jobs.scope(|s| {
            for _ in 0..4 {
                s.spawn(|_| {
                    jobs.scope(|inner| {
                        for _ in 0..4 {
                            inner.spawn(|_| {
                                counter.fetch_add(1, Ordering::Relaxed);
                            });
                        }
                    });
                });
            }
        });
        assert_eq!(counter.load(Ordering::Relaxed), 16);
    }

    #[test]
    fn job_panic_is_resumed_after_all_jobs_finish() {
        let jobs = JobSystem::new(2);
        let counter = AtomicUsize::new(0);
        let result = panic::catch_unwind(AssertUnwindSafe(|| {
            jobs.scope(|s| {
                s.spawn(|_| panic!("job failed"));
                for _ in 0..100 {
                    s.spawn(|_| {
                        counter.fetch_add(1, Ordering::Relaxed);
                    });
                }
            });
        }));
        let payload = result.expect_err("the panic should be resumed");
        assert_eq!(payload.downcast_ref::<&str>(), Some(&"job failed"));
        assert_eq!(counter.load(Ordering::Relaxed), 100);
        // The system still works afterwards.
        jobs.scope(|s| s.spawn(|_| {}));
    }

    #[test]
    fn detached_jobs_run() {
        let jobs = JobSystem::new(2);
        let (tx, rx) = mpsc::channel();
        for i in 0..10 {
            let tx = tx.clone();
            jobs.spawn(Priority::Normal, move || tx.send(i).unwrap());
        }
        let mut got: Vec<i32> = (0..10).map(|_| rx.recv().unwrap()).collect();
        got.sort_unstable();
        assert_eq!(got, (0..10).collect::<Vec<_>>());
    }

    #[test]
    fn detached_panic_does_not_kill_the_worker() {
        let jobs = JobSystem::new(1);
        jobs.spawn(Priority::Normal, || panic!("detached job failed"));
        let (tx, rx) = mpsc::channel();
        jobs.spawn(Priority::Normal, move || tx.send(()).unwrap());
        rx.recv_timeout(Duration::from_secs(10)).unwrap();
    }

    #[test]
    fn high_priority_runs_before_low() {
        let jobs = JobSystem::new(1);
        // Keep the only worker busy while both jobs are queued.
        let gate = Arc::new(Barrier::new(2));
        let started = Arc::new(Barrier::new(2));
        {
            let gate = Arc::clone(&gate);
            let started = Arc::clone(&started);
            jobs.spawn(Priority::Normal, move || {
                started.wait();
                gate.wait();
            });
        }
        started.wait();
        let order = Arc::new(Mutex::new(Vec::new()));
        let (tx, rx) = mpsc::channel();
        for (priority, name) in [(Priority::Low, "low"), (Priority::High, "high")] {
            let order = Arc::clone(&order);
            let tx = tx.clone();
            jobs.spawn(priority, move || {
                order.lock().unwrap().push(name);
                tx.send(()).unwrap();
            });
        }
        gate.wait();
        rx.recv().unwrap();
        rx.recv().unwrap();
        assert_eq!(*order.lock().unwrap(), ["high", "low"]);
    }

    #[test]
    fn drop_joins_idle_workers() {
        for _ in 0..20 {
            let jobs = JobSystem::new(4);
            jobs.scope(|s| s.spawn(|_| {}));
            drop(jobs);
        }
    }
}
