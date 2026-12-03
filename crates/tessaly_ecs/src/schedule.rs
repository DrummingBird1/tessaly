//! Ordered lists of systems.

use crate::World;

type System = Box<dyn FnMut(&mut World) + Send>;

/// Systems that run one after another, in the order they were added.
///
/// A system is any `FnMut(&mut World)`. Parallel schedules arrive in
/// milestone M3; until then, systems use [`Query::par_for_each`] for
/// parallel work inside one system.
///
/// [`Query::par_for_each`]: crate::Query::par_for_each
#[derive(Default)]
pub struct Schedule {
    systems: Vec<(&'static str, System)>,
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
        self.systems
            .push((std::any::type_name::<F>(), Box::new(system)));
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

    /// Runs every system once, in order.
    pub fn run(&mut self, world: &mut World) {
        for (_, system) in &mut self.systems {
            system(world);
        }
    }
}

impl std::fmt::Debug for Schedule {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_list()
            .entries(self.systems.iter().map(|(name, _)| name))
            .finish()
    }
}
