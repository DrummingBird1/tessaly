//! Typed generational handles and a slot pool that backends use to store the
//! objects behind them.

use std::fmt;
use std::hash::{Hash, Hasher};
use std::marker::PhantomData;

/// Marker types that make handles of different resource kinds distinct types.
pub mod markers {
    /// Marker for [`Buffer`](super::Buffer) handles.
    #[derive(Debug)]
    pub enum Buffer {}
    /// Marker for [`Texture`](super::Texture) handles.
    #[derive(Debug)]
    pub enum Texture {}
    /// Marker for [`Sampler`](super::Sampler) handles.
    #[derive(Debug)]
    pub enum Sampler {}
    /// Marker for [`Pipeline`](super::Pipeline) handles.
    #[derive(Debug)]
    pub enum Pipeline {}
}

/// A GPU buffer.
pub type Buffer = Handle<markers::Buffer>;
/// A GPU texture.
pub type Texture = Handle<markers::Texture>;
/// A texture sampler.
pub type Sampler = Handle<markers::Sampler>;
/// A graphics pipeline.
pub type Pipeline = Handle<markers::Pipeline>;

/// A typed reference to an object owned by a [`HandlePool`].
///
/// A handle is an index plus a generation. When the object is freed and its
/// slot reused, the generation changes, so a stale handle never resolves to
/// the new object.
pub struct Handle<T> {
    index: u32,
    generation: u32,
    _marker: PhantomData<fn() -> T>,
}

impl<T> Handle<T> {
    /// Index of the slot, unique among live handles of the same pool.
    ///
    /// Backends use it as the bindless descriptor index.
    pub fn index(self) -> u32 {
        self.index
    }

    /// Generation of the slot when the handle was created.
    pub fn generation(self) -> u32 {
        self.generation
    }

    /// Builds a handle from its raw parts. Only useful for tests and backends.
    pub fn from_raw(index: u32, generation: u32) -> Self {
        Self {
            index,
            generation,
            _marker: PhantomData,
        }
    }
}

impl<T> Clone for Handle<T> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<T> Copy for Handle<T> {}

impl<T> PartialEq for Handle<T> {
    fn eq(&self, other: &Self) -> bool {
        self.index == other.index && self.generation == other.generation
    }
}

impl<T> Eq for Handle<T> {}

impl<T> Hash for Handle<T> {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.index.hash(state);
        self.generation.hash(state);
    }
}

impl<T> fmt::Debug for Handle<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let kind = std::any::type_name::<T>()
            .rsplit("::")
            .next()
            .unwrap_or("Handle");
        write!(f, "{kind}({}v{})", self.index, self.generation)
    }
}

struct Slot<V> {
    generation: u32,
    value: Option<V>,
}

/// Storage for objects addressed by [`Handle`]s.
///
/// Freed slots are reused, which keeps indices small and dense. That matters
/// for bindless descriptor arrays, whose size is fixed when they are created.
pub struct HandlePool<T, V> {
    slots: Vec<Slot<V>>,
    free: Vec<u32>,
    _marker: PhantomData<fn() -> T>,
}

impl<T, V> std::fmt::Debug for HandlePool<T, V> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HandlePool")
            .field("len", &self.len())
            .field("free", &self.free.len())
            .finish_non_exhaustive()
    }
}

impl<T, V> Default for HandlePool<T, V> {
    fn default() -> Self {
        Self {
            slots: Vec::new(),
            free: Vec::new(),
            _marker: PhantomData,
        }
    }
}

impl<T, V> HandlePool<T, V> {
    /// Creates an empty pool.
    pub fn new() -> Self {
        Self::default()
    }

    /// Stores `value` and returns its handle.
    pub fn insert(&mut self, value: V) -> Handle<T> {
        if let Some(index) = self.free.pop() {
            let slot = &mut self.slots[index as usize];
            slot.value = Some(value);
            Handle::from_raw(index, slot.generation)
        } else {
            let index = u32::try_from(self.slots.len()).expect("more than u32::MAX handles");
            self.slots.push(Slot {
                generation: 0,
                value: Some(value),
            });
            Handle::from_raw(index, 0)
        }
    }

    /// The index the next [`insert`](Self::insert) will use.
    pub fn next_index(&self) -> u32 {
        self.free
            .last()
            .copied()
            .unwrap_or_else(|| u32::try_from(self.slots.len()).expect("more than u32::MAX handles"))
    }

    /// Returns the value behind `handle`, or `None` if it was removed.
    pub fn get(&self, handle: Handle<T>) -> Option<&V> {
        self.slots
            .get(handle.index as usize)
            .filter(|slot| slot.generation == handle.generation)
            .and_then(|slot| slot.value.as_ref())
    }

    /// Returns the value behind `handle` mutably, or `None` if it was removed.
    pub fn get_mut(&mut self, handle: Handle<T>) -> Option<&mut V> {
        self.slots
            .get_mut(handle.index as usize)
            .filter(|slot| slot.generation == handle.generation)
            .and_then(|slot| slot.value.as_mut())
    }

    /// Removes the value behind `handle` and returns it. The slot is reused
    /// with a new generation.
    pub fn remove(&mut self, handle: Handle<T>) -> Option<V> {
        let slot = self
            .slots
            .get_mut(handle.index as usize)
            .filter(|slot| slot.generation == handle.generation)?;
        let value = slot.value.take()?;
        slot.generation = slot.generation.wrapping_add(1);
        self.free.push(handle.index);
        Some(value)
    }

    /// The live values with their handles, in index order.
    pub fn iter(&self) -> impl Iterator<Item = (Handle<T>, &V)> {
        (0u32..).zip(&self.slots).filter_map(|(index, slot)| {
            let value = slot.value.as_ref()?;
            Some((Handle::from_raw(index, slot.generation), value))
        })
    }

    /// Number of live values.
    pub fn len(&self) -> usize {
        self.slots.len() - self.free.len()
    }

    /// Whether the pool holds no values.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Removes every value and returns them. Like [`remove`](Self::remove),
    /// it keeps the slots with new generations, so handles from before
    /// never resolve to values inserted afterwards.
    pub fn drain(&mut self) -> Vec<V> {
        let mut values = Vec::with_capacity(self.len());
        for (index, slot) in self.slots.iter_mut().enumerate() {
            if let Some(value) = slot.value.take() {
                slot.generation = slot.generation.wrapping_add(1);
                values.push(value);
                self.free
                    .push(u32::try_from(index).expect("indices fit in u32"));
            }
        }
        values
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stale_handles_do_not_resolve() {
        let mut pool: HandlePool<markers::Buffer, &str> = HandlePool::new();
        let a = pool.insert("a");
        assert_eq!(pool.get(a), Some(&"a"));
        assert_eq!(pool.remove(a), Some("a"));
        assert_eq!(pool.get(a), None);
        assert_eq!(pool.remove(a), None);

        let b = pool.insert("b");
        assert_eq!(b.index(), a.index(), "the slot is reused");
        assert_ne!(b, a, "with a new generation");
        assert_eq!(pool.get(a), None);
        assert_eq!(pool.get(b), Some(&"b"));
    }

    #[test]
    fn drained_handles_do_not_resolve() {
        let mut pool: HandlePool<markers::Buffer, &str> = HandlePool::new();
        let a = pool.insert("a");
        let b = pool.insert("b");
        pool.remove(a);
        let mut drained = pool.drain();
        drained.sort_unstable();
        assert_eq!(drained, ["b"]);
        assert!(pool.is_empty());

        // The slots are reused with new generations.
        let c = pool.insert("c");
        let d = pool.insert("d");
        let mut indices = [c.index(), d.index()];
        indices.sort_unstable();
        assert_eq!(indices, [0, 1]);
        assert_eq!(pool.get(a), None);
        assert_eq!(pool.get(b), None);
        assert_eq!(pool.get(c), Some(&"c"));
        assert_eq!(pool.len(), 2);
    }

    #[test]
    fn iter_visits_live_values() {
        let mut pool: HandlePool<markers::Buffer, &str> = HandlePool::new();
        let a = pool.insert("a");
        let b = pool.insert("b");
        pool.remove(a);
        let c = pool.insert("c");
        let live: Vec<_> = pool
            .iter()
            .map(|(handle, value)| (handle, *value))
            .collect();
        assert_eq!(live, [(c, "c"), (b, "b")]);
    }

    #[test]
    fn next_index_predicts_insert() {
        let mut pool: HandlePool<markers::Texture, u32> = HandlePool::new();
        let first = pool.insert(1);
        let _second = pool.insert(2);
        pool.remove(first);
        let predicted = pool.next_index();
        assert_eq!(pool.insert(3).index(), predicted);
        assert_eq!(pool.next_index(), 2);
        assert_eq!(pool.len(), 2);
    }

    #[test]
    fn debug_names_the_kind() {
        let handle: Texture = Handle::from_raw(3, 1);
        assert_eq!(format!("{handle:?}"), "Texture(3v1)");
    }
}
