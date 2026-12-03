//! Change detection: ticks and [`Mut`].

use std::fmt;
use std::ops::{Deref, DerefMut};

/// A point in the world's history. The world's change tick increases each
/// time a system runs; components remember the ticks they were added and
/// last changed at.
pub type Tick = u64;

/// Write access to a component that records the change.
///
/// Reading through it (`Deref`) changes nothing. Writing through it
/// (`DerefMut`) marks the component as changed at the current tick, which
/// [`Changed`](crate::Changed) filters see.
pub struct Mut<'a, T> {
    value: &'a mut T,
    changed: &'a mut Tick,
    tick: Tick,
}

impl<'a, T> Mut<'a, T> {
    pub(crate) fn new(value: &'a mut T, changed: &'a mut Tick, tick: Tick) -> Self {
        Self {
            value,
            changed,
            tick,
        }
    }

    /// The value, for writing without marking it as changed.
    pub fn bypass_change_detection(self) -> &'a mut T {
        self.value
    }

    /// Marks the value as changed without writing to it.
    pub fn set_changed(&mut self) {
        *self.changed = self.tick;
    }

    /// The tick the value last changed at.
    pub fn last_changed(&self) -> Tick {
        *self.changed
    }

    /// The value, marked as changed, with the lifetime of the query.
    pub fn into_inner(self) -> &'a mut T {
        *self.changed = self.tick;
        self.value
    }
}

impl<T> Deref for Mut<'_, T> {
    type Target = T;

    fn deref(&self) -> &T {
        self.value
    }
}

impl<T> DerefMut for Mut<'_, T> {
    fn deref_mut(&mut self) -> &mut T {
        *self.changed = self.tick;
        self.value
    }
}

impl<T: fmt::Debug> fmt::Debug for Mut<'_, T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.value.fmt(f)
    }
}

impl<T: PartialEq> PartialEq<T> for Mut<'_, T> {
    fn eq(&self, other: &T) -> bool {
        *self.value == *other
    }
}
