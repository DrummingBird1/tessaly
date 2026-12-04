//! Type-erased component columns and archetypes.

use std::any::{Any, TypeId};

use crate::Component;
use crate::entity::Entity;

/// A column of one component type, with its type erased.
pub(crate) trait AnyColumn: Send + Sync {
    /// An empty column of the same type.
    fn new_empty(&self) -> Box<dyn AnyColumn>;
    /// Removes `row`, moving the last element into its place, and drops it.
    fn swap_remove_drop(&mut self, row: usize);
    /// Removes `row` like [`swap_remove_drop`](Self::swap_remove_drop) and
    /// pushes the value onto `dst`, which must have the same type.
    fn swap_remove_into(&mut self, row: usize, dst: &mut dyn AnyColumn);
    fn as_any(&self) -> &dyn Any;
    fn as_any_mut(&mut self) -> &mut dyn Any;
}

pub(crate) struct Column<T>(pub Vec<T>);

/// A column with its type erased, as archetypes store it.
pub(crate) type BoxedColumn = Box<dyn AnyColumn>;

impl<T: Component> AnyColumn for Column<T> {
    fn new_empty(&self) -> Box<dyn AnyColumn> {
        Box::new(Column::<T>(Vec::new()))
    }

    fn swap_remove_drop(&mut self, row: usize) {
        self.0.swap_remove(row);
    }

    fn swap_remove_into(&mut self, row: usize, dst: &mut dyn AnyColumn) {
        let value = self.0.swap_remove(row);
        dst.as_any_mut()
            .downcast_mut::<Column<T>>()
            .expect("destination column has a different type")
            .0
            .push(value);
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
}

pub(crate) fn new_column<T: Component>() -> Box<dyn AnyColumn> {
    Box::new(Column::<T>(Vec::new()))
}

/// When the values of one column were added and last changed, one tick per
/// row. Used by the [`QueryFilter`](crate::QueryFilter) implementations.
#[doc(hidden)]
#[derive(Debug, Default)]
pub struct Ticks {
    pub(crate) added: Vec<u64>,
    pub(crate) changed: Vec<u64>,
}

impl Ticks {
    pub fn push(&mut self, added: u64, changed: u64) {
        self.added.push(added);
        self.changed.push(changed);
    }

    pub fn swap_remove(&mut self, row: usize) -> (u64, u64) {
        (self.added.swap_remove(row), self.changed.swap_remove(row))
    }
}

/// All entities that have exactly the same set of component types, stored
/// one column per type.
pub(crate) struct Archetype {
    /// Component types, sorted. `columns[i]` stores `types[i]`.
    pub types: Box<[TypeId]>,
    pub columns: Box<[Box<dyn AnyColumn>]>,
    /// The ticks of `columns[i]`.
    pub ticks: Box<[Ticks]>,
    /// The entity stored in each row.
    pub entities: Vec<Entity>,
}

impl Archetype {
    pub fn column_index(&self, ty: TypeId) -> Option<usize> {
        self.types.binary_search(&ty).ok()
    }

    pub fn contains(&self, ty: TypeId) -> bool {
        self.column_index(ty).is_some()
    }

    pub fn column<T: Component>(&self) -> Option<&Vec<T>> {
        let i = self.column_index(TypeId::of::<T>())?;
        Some(&downcast::<T>(&*self.columns[i]).0)
    }

    /// The values and ticks of the `T` column.
    pub fn column_and_ticks_mut<T: Component>(&mut self) -> Option<(&mut Vec<T>, &mut Ticks)> {
        let i = self.column_index(TypeId::of::<T>())?;
        Some((
            &mut downcast_mut::<T>(&mut *self.columns[i]).0,
            &mut self.ticks[i],
        ))
    }

    pub fn len(&self) -> usize {
        self.entities.len()
    }
}

pub(crate) fn downcast<T: Component>(column: &dyn AnyColumn) -> &Column<T> {
    column
        .as_any()
        .downcast_ref()
        .expect("column has a different type")
}

pub(crate) fn downcast_mut<T: Component>(column: &mut dyn AnyColumn) -> &mut Column<T> {
    column
        .as_any_mut()
        .downcast_mut()
        .expect("column has a different type")
}
