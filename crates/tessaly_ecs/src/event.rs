//! Events: messages between systems that live for two schedule runs.

use std::marker::PhantomData;

use crate::World;

/// A queue of events of type `E`, stored as a resource.
///
/// Events are kept in two buffers. [`send`](Self::send) adds to the newer
/// one, and [`update`](Self::update), which [`Schedule::run`] calls once per
/// run for every event type added with [`World::add_event`], drops the older
/// buffer and starts a new one. An event therefore lives for two runs, and a
/// system that reads every run with an [`EventCursor`] sees each event once,
/// whether it runs before or after the sender.
///
/// [`Schedule::run`]: crate::Schedule::run
///
/// ```
/// use tessaly_ecs::{EventCursor, Events, World};
///
/// struct Hit(u32);
///
/// let mut world = World::new();
/// world.add_event::<Hit>();
/// world.send_event(Hit(3));
///
/// let mut cursor = EventCursor::<Hit>::default();
/// let events = world.resource::<Events<Hit>>().unwrap();
/// let damage: u32 = cursor.read(events).map(|hit| hit.0).sum();
/// assert_eq!(damage, 3);
/// assert_eq!(cursor.read(events).count(), 0);
/// ```
#[derive(Debug)]
pub struct Events<E> {
    older: Vec<E>,
    newer: Vec<E>,
    /// The number of the first event in `older`; events are numbered in the
    /// order they were sent.
    older_start: usize,
}

impl<E> Default for Events<E> {
    fn default() -> Self {
        Self {
            older: Vec::new(),
            newer: Vec::new(),
            older_start: 0,
        }
    }
}

impl<E> Events<E> {
    /// Sends an event.
    pub fn send(&mut self, event: E) {
        self.newer.push(event);
    }

    /// Drops the events of the run before last and starts a new buffer.
    pub fn update(&mut self) {
        self.older_start += self.older.len();
        std::mem::swap(&mut self.older, &mut self.newer);
        self.newer.clear();
    }

    /// Number of events stored.
    pub fn len(&self) -> usize {
        self.older.len() + self.newer.len()
    }

    /// Returns `true` if no events are stored.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Every stored event, oldest first.
    pub fn iter(&self) -> impl Iterator<Item = &E> {
        self.older.iter().chain(&self.newer)
    }

    /// Removes and returns every stored event, oldest first.
    pub fn drain(&mut self) -> impl Iterator<Item = E> + '_ {
        self.older_start += self.older.len() + self.newer.len();
        self.older.drain(..).chain(self.newer.drain(..))
    }

    /// The number the next event will get.
    fn end(&self) -> usize {
        self.older_start + self.older.len() + self.newer.len()
    }
}

/// Remembers which events of type `E` a reader has seen.
#[derive(Debug)]
pub struct EventCursor<E> {
    next: usize,
    _marker: PhantomData<fn() -> E>,
}

impl<E> Default for EventCursor<E> {
    fn default() -> Self {
        Self {
            next: 0,
            _marker: PhantomData,
        }
    }
}

impl<E> Clone for EventCursor<E> {
    fn clone(&self) -> Self {
        Self {
            next: self.next,
            _marker: PhantomData,
        }
    }
}

impl<E> EventCursor<E> {
    /// The events this cursor has not seen yet, oldest first. Events that
    /// were dropped before the cursor read them are skipped.
    pub fn read<'a>(&mut self, events: &'a Events<E>) -> impl Iterator<Item = &'a E> + use<'a, E> {
        let skip = self.next.saturating_sub(events.older_start);
        self.next = events.end();
        events.iter().skip(skip)
    }
}

impl World {
    /// Adds the [`Events<E>`] resource, which schedules update once per
    /// run. Does nothing if it was already added.
    pub fn add_event<E: Send + Sync + 'static>(&mut self) {
        if self.resource::<Events<E>>().is_none() {
            self.insert_resource(Events::<E>::default());
            self.event_updaters.push(|world| {
                if let Some(events) = world.resource_mut::<Events<E>>() {
                    events.update();
                }
            });
        }
    }

    /// Sends an event.
    ///
    /// # Panics
    ///
    /// If [`add_event`](Self::add_event) was not called for `E`.
    pub fn send_event<E: Send + Sync + 'static>(&mut self, event: E) {
        self.resource_mut::<Events<E>>()
            .unwrap_or_else(|| {
                panic!(
                    "send_event: add_event::<{}>() was not called",
                    std::any::type_name::<E>()
                )
            })
            .send(event);
    }

    /// Updates every event type added with [`add_event`](Self::add_event).
    /// [`Schedule::run`](crate::Schedule::run) calls this at its start.
    pub fn update_events(&mut self) {
        for update in self.event_updaters.clone() {
            update(self);
        }
    }
}
