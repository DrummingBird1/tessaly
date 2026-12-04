//! Groups of components that are added together.

use std::any::{TypeId, type_name};

use crate::Component;
use crate::storage::{AnyColumn, Archetype, new_column};

/// A set of components spawned together, such as `(Position, Velocity)`.
///
/// Implemented for tuples of up to eight components. A single component is
/// written as a one-element tuple: `(Position,)`. Each component type may
/// appear only once.
pub trait Bundle: Send + Sync + 'static {
    #[doc(hidden)]
    fn describe(set: &mut ComponentSet);
    #[doc(hidden)]
    fn write(self, sink: &mut BundleSink<'_>);
}

/// Creates an empty column of one component type.
type ColumnFactory = fn() -> Box<dyn AnyColumn>;

/// The component types of a bundle. Used by the [`Bundle`] implementations.
#[doc(hidden)]
#[derive(Default)]
pub struct ComponentSet {
    entries: Vec<(TypeId, &'static str, ColumnFactory)>,
}

impl std::fmt::Debug for ComponentSet {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_list()
            .entries(self.entries.iter().map(|entry| entry.1))
            .finish()
    }
}

impl ComponentSet {
    pub(crate) fn add<T: Component>(&mut self) {
        self.entries
            .push((TypeId::of::<T>(), type_name::<T>(), new_column::<T>));
    }

    /// Sorts the types and panics if one appears twice.
    pub(crate) fn finish(mut self) -> (Box<[TypeId]>, Vec<Box<dyn AnyColumn>>) {
        self.entries.sort_unstable_by_key(|e| e.0);
        if let Some(pair) = self.entries.windows(2).find(|w| w[0].0 == w[1].0) {
            panic!("component type {} appears twice in a bundle", pair[0].1);
        }
        let types = self.entries.iter().map(|e| e.0).collect();
        let columns = self.entries.iter().map(|e| (e.2)()).collect();
        (types, columns)
    }
}

/// Receives the components of a bundle. Used by the [`Bundle`]
/// implementations.
#[doc(hidden)]
pub struct BundleSink<'a> {
    pub(crate) archetype: &'a mut Archetype,
    /// The change tick the components are added at.
    pub(crate) tick: u64,
}

impl std::fmt::Debug for BundleSink<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("BundleSink")
            .field("tick", &self.tick)
            .finish_non_exhaustive()
    }
}

impl BundleSink<'_> {
    pub(crate) fn push<T: Component>(&mut self, value: T) {
        let (column, ticks) = self
            .archetype
            .column_and_ticks_mut::<T>()
            .expect("archetype has a column for every bundle component");
        column.push(value);
        ticks.push(self.tick, self.tick);
    }
}

macro_rules! impl_bundle {
    ($($name:ident),+) => {
        impl<$($name: Component),+> Bundle for ($($name,)+) {
            fn describe(set: &mut ComponentSet) {
                $(set.add::<$name>();)+
            }

            #[allow(non_snake_case)]
            fn write(self, sink: &mut BundleSink<'_>) {
                let ($($name,)+) = self;
                $(sink.push($name);)+
            }
        }
    };
}

impl Bundle for () {
    fn describe(_: &mut ComponentSet) {}
    fn write(self, _: &mut BundleSink<'_>) {}
}

impl_bundle!(A);
impl_bundle!(A, B);
impl_bundle!(A, B, C);
impl_bundle!(A, B, C, D);
impl_bundle!(A, B, C, D, E);
impl_bundle!(A, B, C, D, E, F);
impl_bundle!(A, B, C, D, E, F, G);
impl_bundle!(A, B, C, D, E, F, G, H);
