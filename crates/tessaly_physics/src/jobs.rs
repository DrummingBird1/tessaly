//! Runs Jolt's jobs on the engine's job system.

use std::sync::Arc;

use tessaly_jobs::{JobSystem, Priority};

/// Hands each Jolt job to `tessaly_jobs`. The thread that steps the world
/// also runs jobs while it waits, so a step finishes even when every worker
/// is busy with other work.
pub(crate) struct EngineJobs {
    jobs: Arc<JobSystem>,
}

impl EngineJobs {
    pub(crate) fn new(jobs: Arc<JobSystem>) -> Self {
        Self { jobs }
    }
}

impl oxijolt::JobSystem for EngineJobs {
    fn max_concurrency(&self) -> u32 {
        // The workers and the thread that steps the world.
        u32::try_from(self.jobs.worker_count())
            .map_or(u32::MAX, |n| n.saturating_add(1))
            .min(oxijolt::WorldSettings::MAX_CONCURRENCY)
    }

    fn queue_job(&self, job: oxijolt::Job) {
        // Physics is on the frame's critical path.
        self.jobs.spawn(Priority::High, move || job.run());
    }
}
