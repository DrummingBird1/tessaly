//! Entity identifiers and their allocation.

use std::fmt;
use std::sync::atomic::{AtomicU32, Ordering};

/// Identifies an entity in a [`World`](crate::World).
///
/// An entity is an index plus a generation. When an entity is despawned, its
/// index is reused with the next generation, so an old `Entity` never refers
/// to a new one.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Entity {
    index: u32,
    generation: u32,
}

impl Entity {
    /// The slot this entity occupies.
    pub fn index(self) -> u32 {
        self.index
    }

    /// How many times the slot was reused before this entity.
    pub fn generation(self) -> u32 {
        self.generation
    }

    /// Packs the entity into 64 bits, for example to store it.
    pub fn to_bits(self) -> u64 {
        (u64::from(self.generation) << 32) | u64::from(self.index)
    }

    /// Unpacks an entity packed by [`to_bits`](Self::to_bits).
    pub const fn from_bits(bits: u64) -> Self {
        Self {
            index: bits as u32,
            generation: (bits >> 32) as u32,
        }
    }
}

impl fmt::Debug for Entity {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}v{}", self.index, self.generation)
    }
}

/// Where an entity's components are stored.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Location {
    pub archetype: usize,
    pub row: usize,
}

#[derive(Debug)]
struct Slot {
    generation: u32,
    location: Option<Location>,
}

/// Allocates entity IDs and records where each entity lives.
#[derive(Debug, Default)]
pub(crate) struct Entities {
    slots: Vec<Slot>,
    free: Vec<u32>,
    alive: usize,
    /// Indices handed out by [`reserve`](Self::reserve) past the end of
    /// `slots`, which [`flush_reserved`](Self::flush_reserved) creates.
    reserved: AtomicU32,
}

impl Entities {
    pub fn alloc(&mut self, location: Location) -> Entity {
        self.alive += 1;
        if let Some(index) = self.free.pop() {
            let slot = &mut self.slots[index as usize];
            slot.location = Some(location);
            Entity {
                index,
                generation: slot.generation,
            }
        } else {
            let index = u32::try_from(self.slots.len()).expect("more than u32::MAX entities");
            self.slots.push(Slot {
                generation: 0,
                location: Some(location),
            });
            Entity {
                index,
                generation: 0,
            }
        }
    }

    pub fn free(&mut self, entity: Entity) {
        let slot = &mut self.slots[entity.index as usize];
        slot.location = None;
        // A slot whose generation would wrap is retired instead of reused.
        if let Some(next) = slot.generation.checked_add(1) {
            slot.generation = next;
            self.free.push(entity.index);
        }
        self.alive -= 1;
    }

    pub fn location(&self, entity: Entity) -> Option<Location> {
        let slot = self.slots.get(entity.index as usize)?;
        if slot.generation == entity.generation {
            slot.location
        } else {
            None
        }
    }

    /// Updates the row of an entity that was moved inside its archetype.
    pub fn set_location(&mut self, entity: Entity, location: Location) {
        self.slots[entity.index as usize].location = Some(location);
    }

    pub fn len(&self) -> usize {
        self.alive
    }

    /// Reserves an entity ID through a shared reference, for commands
    /// recorded while systems run. The entity does not exist until it is
    /// [placed](Self::place) after [`flush_reserved`](Self::flush_reserved).
    pub fn reserve(&self) -> Entity {
        let n = self.reserved.fetch_add(1, Ordering::Relaxed);
        let index =
            u32::try_from(self.slots.len() + n as usize).expect("more than u32::MAX entities");
        Entity {
            index,
            generation: 0,
        }
    }

    /// Creates the slots of reserved entities, still without a location.
    pub fn flush_reserved(&mut self) {
        let n = std::mem::take(self.reserved.get_mut());
        self.slots.extend((0..n).map(|_| Slot {
            generation: 0,
            location: None,
        }));
    }

    /// Gives a reserved entity its location. Returns `false` if the entity
    /// is not a reserved one waiting for it.
    pub fn place(&mut self, entity: Entity, location: Location) -> bool {
        match self.slots.get_mut(entity.index as usize) {
            Some(slot) if slot.generation == entity.generation && slot.location.is_none() => {
                slot.location = Some(location);
                self.alive += 1;
                true
            }
            _ => false,
        }
    }
}
