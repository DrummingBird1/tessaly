//! Ordered lists of systems, run in stages.

use std::ops::Range;

use tessaly_jobs::JobSystem;

use crate::system::{Command, System, split_world};
use crate::{Tick, World};

type ExclusiveFn = Box<dyn FnMut(&mut World) + Send>;

enum Kind {
    /// Takes the whole world, so it runs alone.
    Exclusive(ExclusiveFn),
    /// Declares its access, so it can run beside others.
    Parallel(System),
}

struct Entry {
    name: &'static str,
    kind: Kind,
    /// The change tick of the system's last run.
    last_run: Tick,
}

/// Systems that run in the order they were added.
///
/// A system is either a [`System`], which declares what it reads and writes,
/// or any `FnMut(&mut World)`, which may do anything and therefore runs
/// alone. Consecutive [`System`]s whose access does not conflict form a
/// stage; [`run_parallel`](Self::run_parallel) runs the systems of a stage
/// at the same time on a [`JobSystem`]. Commands recorded in a stage are
/// applied at its end, in system order.
///
/// Each system remembers when it last ran, so [`Changed`](crate::Changed)
/// and [`Added`](crate::Added) filters in it see what changed since then.
#[derive(Default)]
pub struct Schedule {
    systems: Vec<Entry>,
    /// Consecutive ranges of `systems` that run together.
    stages: Vec<Range<usize>>,
}

impl Schedule {
    /// An empty schedule.
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds a system that takes the whole world. It runs alone, after the
    /// systems added before it and before those added after it.
    pub fn add_system<F>(&mut self, system: F) -> &mut Self
    where
        F: FnMut(&mut World) + Send + 'static,
    {
        self.push(Entry {
            name: std::any::type_name::<F>(),
            kind: Kind::Exclusive(Box::new(system)),
            last_run: 0,
        });
        self
    }

    /// Adds a system that declares its access. It joins the last stage if
    /// that stage holds only such systems and none conflicts with it.
    pub fn add(&mut self, system: System) -> &mut Self {
        self.push(Entry {
            name: system.name,
            kind: Kind::Parallel(system),
            last_run: 0,
        });
        self
    }

    fn push(&mut self, entry: Entry) {
        let index = self.systems.len();
        let joins = match (&entry.kind, self.stages.last()) {
            (Kind::Parallel(new), Some(stage)) => {
                self.systems[stage.clone()]
                    .iter()
                    .all(|other| match &other.kind {
                        Kind::Parallel(other) => !new.access.conflicts_with(&other.access),
                        Kind::Exclusive(_) => false,
                    })
            }
            _ => false,
        };
        self.systems.push(entry);
        match self.stages.last_mut() {
            Some(stage) if joins => stage.end = index + 1,
            _ => self.stages.push(index..index + 1),
        }
    }

    /// Number of systems.
    pub fn len(&self) -> usize {
        self.systems.len()
    }

    /// Returns `true` if the schedule has no systems.
    pub fn is_empty(&self) -> bool {
        self.systems.is_empty()
    }

    /// The names of the systems in each stage, in order.
    pub fn stages(&self) -> Vec<Vec<&'static str>> {
        self.stages
            .iter()
            .map(|stage| self.systems[stage.clone()].iter().map(|e| e.name).collect())
            .collect()
    }

    /// Updates events (see [`World::update_events`]), then runs every
    /// system once, in order, on the calling thread.
    pub fn run(&mut self, world: &mut World) {
        self.run_with(world, None);
    }

    /// Like [`run`](Self::run), but runs the systems of each stage at the
    /// same time on `jobs`.
    pub fn run_parallel(&mut self, world: &mut World, jobs: &JobSystem) {
        self.run_with(world, Some(jobs));
    }

    fn run_with(&mut self, world: &mut World, jobs: Option<&JobSystem>) {
        world.update_events();
        for stage in &self.stages {
            let entries = &mut self.systems[stage.clone()];
            if let [
                Entry {
                    kind: Kind::Exclusive(system),
                    last_run,
                    name,
                },
            ] = entries
            {
                tessaly_core::profile_scope!(name);
                *last_run = world.begin_system(*last_run);
                system(world);
                world.end_system();
                continue;
            }
            let change_tick = world.begin_stage();
            let commands = run_stage(world, entries, jobs);
            for entry in entries.iter_mut() {
                entry.last_run = change_tick;
            }
            world.end_system();
            world.flush_reserved();
            for command in commands.into_iter().flatten() {
                command(world);
            }
        }
    }
}

/// Runs a stage of declared-access systems and returns their commands, in
/// system order.
fn run_stage(
    world: &mut World,
    entries: &mut [Entry],
    jobs: Option<&JobSystem>,
) -> Vec<Vec<Command>> {
    let mut runs = Vec::with_capacity(entries.len());
    let mut declared = Vec::with_capacity(entries.len());
    for entry in entries.iter_mut() {
        let Kind::Parallel(system) = &mut entry.kind else {
            unreachable!("stages with more than one system hold only declared systems");
        };
        declared.push((system.name, &system.access, entry.last_run));
        runs.push(&mut system.run);
    }
    let contexts = split_world(world, &declared);
    let mut commands: Vec<Vec<Command>> = (0..contexts.len()).map(|_| Vec::new()).collect();
    match jobs {
        Some(jobs) if contexts.len() > 1 => jobs.scope(|s| {
            for ((run, mut context), out) in runs.into_iter().zip(contexts).zip(&mut commands) {
                s.spawn(move |_| {
                    tessaly_core::profile_scope!(context.name());
                    run(&mut context);
                    *out = context.into_commands();
                });
            }
        }),
        _ => {
            for ((run, mut context), out) in runs.into_iter().zip(contexts).zip(&mut commands) {
                tessaly_core::profile_scope!(context.name());
                run(&mut context);
                *out = context.into_commands();
            }
        }
    }
    commands
}

impl std::fmt::Debug for Schedule {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_list().entries(self.stages()).finish()
    }
}
