//! Archetype entity-component-system (ADR 0007).
//!
//! Entities with generational IDs, components stored by archetype, queries
//! with filters and parallel iteration on [`tessaly_jobs`], change detection,
//! events, resources, schedules that run systems in parallel when their
//! declared access allows, parent and child hierarchies with transform
//! propagation, and text scenes with stable entity IDs (see RFC 0004).
//! [`reflect`] reads and writes registered components in a generic form, for
//! tools such as the editor's inspector (RFC 0007).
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
mod change;
mod entity;
mod error;
mod event;
mod hierarchy;
mod name;
mod query;
pub mod reflect;
mod scene;
mod schedule;
mod storage;
mod system;
mod world;

pub use bundle::{Bundle, BundleSink, ComponentSet};
pub use change::{Mut, Tick};
pub use entity::Entity;
pub use error::{Error, Result};
pub use event::{EventCursor, Events};
#[allow(deprecated)]
pub use hierarchy::HierarchyError;
pub use hierarchy::{Children, GlobalTransform, Parent, propagate_transforms};
pub use name::Name;
pub use query::{
    Added, Changed, ComponentAccess, EntitySlice, Fetcher, MutIter, MutSlice, OptionIter,
    OptionSlice, Query, QueryData, QueryFilter, QueryItem, QueryIter, QuerySlice,
    ReadOnlyQueryData, TupleIter, With, Without,
};
#[allow(deprecated)]
pub use scene::SceneError;
pub use scene::{MapEntities, SceneRegistry, StableId};
pub use schedule::Schedule;
#[doc(hidden)]
pub use storage::Ticks;
pub use system::{Access, Commands, System, SystemContext};
pub use world::World;

/// Data attached to an entity. Implemented for every `Send + Sync + 'static`
/// type.
pub trait Component: Send + Sync + 'static {}

impl<T: Send + Sync + 'static> Component for T {}

#[cfg(test)]
mod tests;
