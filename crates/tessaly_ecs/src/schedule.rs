//! Ordered lists of systems.

use crate::{Tick, World};

type System = Box<dyn FnMut(&mut World) + Send>;

struct Entry {
    name: &'static str,
    system: System,
    /// The change tick of the system's last run.
    last_run: Tick,
}

/// Systems that run one after another, in the order they were added.
///
/// A system is any `FnMut(&mut World)`. Each system remembers when it last
/// ran, so [`Changed`](crate::Changed) and [`Added`](crate::Added) filters
/// in it see what changed since then. Parallel schedules arrive later in
/// milestone M3; until then, systems use [`Query::par_for_each`] for
/// parallel work inside one system.
///
/// [`Query::par_for_each`]: crate::Query::par_for_each
#[derive(Default)]
pub struct Schedule {
    systems: Vec<Entry>,
}

impl Schedule {
    /// An empty schedule.
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds a system to the end of the schedule.
    pub fn add_system<F>(&mut self, system: F) -> &mut Self
    where
        F: FnMut(&mut World) + Send + 'static,
    {
        self.systems.push(Entry {
            name: std::any::type_name::<F>(),
            system: Box::new(system),
            last_run: 0,
        });
        self
    }

    /// Number of systems.
    pub fn len(&self) -> usize {
        self.systems.len()
    }

    /// Returns `true` if the schedule has no systems.
    pub fn is_empty(&self) -> bool {
        self.systems.is_empty()
    }

    /// Updates events (see [`World::update_events`]), then runs every
    /// system once, in order.
    pub fn run(&mut self, world: &mut World) {
        world.update_events();
        for entry in &mut self.systems {
            entry.last_run = world.begin_system(entry.last_run);
            (entry.system)(world);
        }
    }
}

impl std::fmt::Debug for Schedule {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_list()
            .entries(self.systems.iter().map(|entry| entry.name))
            .finish()
    }
}
