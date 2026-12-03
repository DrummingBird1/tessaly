//! Archetype entity-component-system (ADR 0007).
//!
//! This is the minimal version for milestone M2: entities with generational
//! IDs, components stored by archetype, queries with parallel iteration on
//! [`tessaly_jobs`], resources, and sequential schedules. Parallel schedules,
//! events, hierarchies, change detection and serialization follow in M3.
//!
//! Any `Send + Sync + 'static` type is a [`Component`].
//!
//! [`World::query`] takes `&World` and accepts only read-only queries;
//! writing needs [`World::query_mut`]:
//!
//! ```compile_fail
//! # use tessaly_ecs::World;
//! struct Position(f32);
//! let world = World::new();
//! for p in world.query::<&mut Position>() {}
//! ```

mod bundle;
mod entity;
mod query;
mod schedule;
mod storage;
mod world;

pub use bundle::{Bundle, BundleSink, ComponentSet};
pub use entity::Entity;
pub use query::{
    ComponentAccess, EntitySlice, Fetcher, OptionIter, OptionSlice, Query, QueryData, QueryItem,
    QueryIter, QuerySlice, ReadOnlyQueryData, TupleIter,
};
pub use schedule::Schedule;
pub use world::{NoSuchEntity, World};

/// Data attached to an entity. Implemented for every `Send + Sync + 'static`
/// type.
pub trait Component: Send + Sync + 'static {}

impl<T: Send + Sync + 'static> Component for T {}

#[cfg(test)]
mod tests;
