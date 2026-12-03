//! The world: every entity, its components, and global resources.

use std::any::{Any, TypeId};
use std::collections::HashMap;
use std::fmt;

use crate::Component;
use crate::bundle::{Bundle, BundleSink, ComponentSet};
use crate::change::{Mut, Tick};
use crate::entity::{Entities, Entity, Location};
use crate::hierarchy::{Children, Parent};
use crate::query::{Fetcher, Query, QueryData, QueryFilter, ReadOnlyQueryData, access_of, matches};
use crate::storage::{AnyColumn, Archetype, Ticks, downcast_mut, new_column};

/// The entity does not exist: it was never spawned, or it was despawned.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NoSuchEntity(pub Entity);

impl fmt::Display for NoSuchEntity {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "entity {:?} does not exist", self.0)
    }
}

impl std::error::Error for NoSuchEntity {}

/// Stores entities and their components, grouped into archetypes by
/// component set, plus resources: global values with one instance per type.
///
/// ```
/// use tessaly_ecs::World;
///
/// struct Position(f32);
/// struct Velocity(f32);
///
/// let mut world = World::new();
/// let e = world.spawn((Position(0.0), Velocity(2.0)));
/// for (mut p, v) in world.query_mut::<(&mut Position, &Velocity)>() {
///     p.0 += v.0;
/// }
/// assert_eq!(world.get::<Position>(e).unwrap().0, 2.0);
/// ```
pub struct World {
    entities: Entities,
    archetypes: Vec<Archetype>,
    by_types: HashMap<Box<[TypeId]>, usize>,
    by_bundle: HashMap<TypeId, usize>,
    insert_edges: HashMap<(usize, TypeId), usize>,
    remove_edges: HashMap<(usize, TypeId), usize>,
    resources: HashMap<TypeId, Box<dyn Any + Send + Sync>>,
    /// Updates every event type added with [`World::add_event`].
    pub(crate) event_updaters: Vec<fn(&mut World)>,
    /// The tick that writes are recorded at.
    change_tick: Tick,
    /// Changes after this tick count for `Added` and `Changed` filters.
    last_run: Tick,
}

impl World {
    /// An empty world.
    pub fn new() -> Self {
        let mut world = Self {
            entities: Entities::default(),
            archetypes: Vec::new(),
            by_types: HashMap::new(),
            by_bundle: HashMap::new(),
            insert_edges: HashMap::new(),
            remove_edges: HashMap::new(),
            resources: HashMap::new(),
            event_updaters: Vec::new(),
            change_tick: 1,
            last_run: 0,
        };
        world.archetype_with(Box::new([]), Vec::new);
        world
    }

    /// Number of entities.
    pub fn len(&self) -> usize {
        self.entities.len()
    }

    /// Returns `true` if there are no entities.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// The tick at which writes are recorded now.
    pub fn change_tick(&self) -> Tick {
        self.change_tick
    }

    /// The tick that [`Added`](crate::Added) and [`Changed`](crate::Changed)
    /// filters compare against: only changes after it count.
    pub fn last_run(&self) -> Tick {
        self.last_run
    }

    /// Starts a new change-detection period: changes made so far no longer
    /// count as added or changed. Schedules do this for each system; call it
    /// once per frame in code that does not use a schedule.
    pub fn clear_trackers(&mut self) {
        self.last_run = self.change_tick;
        self.change_tick += 1;
    }

    /// Advances the change tick and makes filters compare against
    /// `last_run`. Returns the new change tick. Used by schedules, which
    /// remember each system's last run.
    pub(crate) fn begin_system(&mut self, last_run: Tick) -> Tick {
        self.change_tick += 1;
        self.last_run = last_run;
        self.change_tick
    }

    /// Number of archetypes, including the one for entities without
    /// components.
    pub fn archetype_count(&self) -> usize {
        self.archetypes.len()
    }

    /// Creates an entity with the components in `bundle`.
    pub fn spawn<B: Bundle>(&mut self, bundle: B) -> Entity {
        let archetype = self.bundle_archetype::<B>();
        let row = self.archetypes[archetype].len();
        let entity = self.entities.alloc(Location { archetype, row });
        self.write_bundle(archetype, entity, bundle);
        entity
    }

    /// Creates an entity that [`Commands::spawn`](crate::Commands::spawn)
    /// reserved, with the components in `bundle`. Returns `false` (and
    /// drops the bundle) if `entity` is not such an entity.
    pub(crate) fn spawn_reserved<B: Bundle>(&mut self, entity: Entity, bundle: B) -> bool {
        let archetype = self.bundle_archetype::<B>();
        let row = self.archetypes[archetype].len();
        if !self.entities.place(entity, Location { archetype, row }) {
            return false;
        }
        self.write_bundle(archetype, entity, bundle);
        true
    }

    /// The archetypes, the resources and the entities, borrowed separately
    /// so a schedule can hand them out to systems.
    pub(crate) fn parts_mut(
        &mut self,
    ) -> (
        &mut Vec<Archetype>,
        &mut HashMap<TypeId, Box<dyn Any + Send + Sync>>,
        &Entities,
    ) {
        (&mut self.archetypes, &mut self.resources, &self.entities)
    }

    /// Advances the change tick for a stage of systems that run together.
    pub(crate) fn begin_stage(&mut self) -> Tick {
        self.change_tick += 1;
        self.change_tick
    }

    /// Advances the change tick after a system or stage, so that writes
    /// made before the next one (such as by code outside the schedule) count
    /// as changes for the systems that already ran.
    pub(crate) fn end_system(&mut self) {
        self.increment_change_tick();
    }

    /// Advances the change tick and returns the new one. Code that keeps
    /// ticks from [`last_changed`](Self::last_changed) calls it after reading
    /// them, so that writes made afterwards get a newer tick even outside a
    /// schedule.
    pub fn increment_change_tick(&mut self) -> Tick {
        self.change_tick += 1;
        self.change_tick
    }

    pub(crate) fn flush_reserved(&mut self) {
        self.entities.flush_reserved();
    }

    fn write_bundle<B: Bundle>(&mut self, archetype: usize, entity: Entity, bundle: B) {
        let archetype = &mut self.archetypes[archetype];
        archetype.entities.push(entity);
        bundle.write(&mut BundleSink {
            archetype,
            tick: self.change_tick,
        });
    }

    /// The archetype for the components of `B`.
    fn bundle_archetype<B: Bundle>(&mut self) -> usize {
        match self.by_bundle.get(&TypeId::of::<B>()) {
            Some(&a) => a,
            None => {
                let mut set = ComponentSet::default();
                B::describe(&mut set);
                let (types, columns) = set.finish();
                let a = self.archetype_with(types, || columns);
                self.by_bundle.insert(TypeId::of::<B>(), a);
                a
            }
        }
    }

    /// Removes an entity and drops its components. Returns `false` if it did
    /// not exist.
    ///
    /// Its children become roots; see [`despawn_recursive`] to despawn them
    /// too.
    ///
    /// [`despawn_recursive`]: Self::despawn_recursive
    pub fn despawn(&mut self, entity: Entity) -> bool {
        if self.has::<Parent>(entity) || self.has::<Children>(entity) {
            self.detach_for_despawn(entity);
        }
        let Some(location) = self.entities.location(entity) else {
            return false;
        };
        let archetype = &mut self.archetypes[location.archetype];
        for (column, ticks) in archetype.columns.iter_mut().zip(&mut archetype.ticks) {
            column.swap_remove_drop(location.row);
            ticks.swap_remove(location.row);
        }
        self.swap_remove_entity(location);
        self.entities.free(entity);
        true
    }

    /// Returns `true` if the entity exists.
    pub fn contains(&self, entity: Entity) -> bool {
        self.entities.location(entity).is_some()
    }

    /// Returns `true` if the entity exists and has a `T`.
    pub fn has<T: Component>(&self, entity: Entity) -> bool {
        self.entities
            .location(entity)
            .is_some_and(|l| self.archetypes[l.archetype].contains(TypeId::of::<T>()))
    }

    /// Whether the entity's `T` was added or changed after
    /// [`last_run`](Self::last_run). `false` if it has no `T`.
    pub fn is_changed<T: Component>(&self, entity: Entity) -> bool {
        self.ticks_of::<T>(entity)
            .is_some_and(|(_, changed)| changed > self.last_run)
    }

    /// Whether the entity's `T` was added after
    /// [`last_run`](Self::last_run). `false` if it has no `T`.
    pub fn is_added<T: Component>(&self, entity: Entity) -> bool {
        self.ticks_of::<T>(entity)
            .is_some_and(|(added, _)| added > self.last_run)
    }

    /// The tick at which the entity's `T` was last changed (or added), or
    /// `None` if it has no `T`. Comparing it with an earlier value tells
    /// whether the component changed in between, independent of
    /// [`last_run`](Self::last_run).
    pub fn last_changed<T: Component>(&self, entity: Entity) -> Option<Tick> {
        self.ticks_of::<T>(entity).map(|(_, changed)| changed)
    }

    /// The sorted component types of an entity.
    pub(crate) fn entity_types(&self, entity: Entity) -> Option<&[TypeId]> {
        let location = self.entities.location(entity)?;
        Some(&self.archetypes[location.archetype].types)
    }

    /// The added and changed ticks of the entity's `T`.
    fn ticks_of<T: Component>(&self, entity: Entity) -> Option<(Tick, Tick)> {
        let location = self.entities.location(entity)?;
        let archetype = &self.archetypes[location.archetype];
        let ticks = &archetype.ticks[archetype.column_index(TypeId::of::<T>())?];
        Some((ticks.added[location.row], ticks.changed[location.row]))
    }

    /// The entity's `T`, if it exists and has one.
    pub fn get<T: Component>(&self, entity: Entity) -> Option<&T> {
        let location = self.entities.location(entity)?;
        self.archetypes[location.archetype]
            .column::<T>()?
            .get(location.row)
    }

    /// The entity's `T` for writing, if it exists and has one. Writing
    /// through it marks the component as changed.
    pub fn get_mut<T: Component>(&mut self, entity: Entity) -> Option<Mut<'_, T>> {
        let location = self.entities.location(entity)?;
        let (column, ticks) = self.archetypes[location.archetype].column_and_ticks_mut::<T>()?;
        Some(Mut::new(
            &mut column[location.row],
            &mut ticks.changed[location.row],
            self.change_tick,
        ))
    }

    /// Adds a component to an entity, or replaces the one it has.
    pub fn insert<T: Component>(&mut self, entity: Entity, value: T) -> Result<(), NoSuchEntity> {
        let location = self.entities.location(entity).ok_or(NoSuchEntity(entity))?;
        let tick = self.change_tick;
        if let Some((column, ticks)) =
            self.archetypes[location.archetype].column_and_ticks_mut::<T>()
        {
            column[location.row] = value;
            ticks.changed[location.row] = tick;
            return Ok(());
        }
        let ty = TypeId::of::<T>();
        let target = match self.insert_edges.get(&(location.archetype, ty)) {
            Some(&target) => target,
            None => {
                let source = &self.archetypes[location.archetype];
                let mut types = source.types.to_vec();
                let mut columns: Vec<_> = source.columns.iter().map(|c| c.new_empty()).collect();
                let at = types.binary_search(&ty).unwrap_err();
                types.insert(at, ty);
                columns.insert(at, new_column::<T>());
                let target = self.archetype_with(types.into(), || columns);
                self.insert_edges.insert((location.archetype, ty), target);
                target
            }
        };
        self.move_entity(entity, location, target, None);
        let (column, ticks) = self.archetypes[target]
            .column_and_ticks_mut::<T>()
            .expect("target archetype has the inserted type");
        column.push(value);
        ticks.push(tick, tick);
        Ok(())
    }

    /// Removes a component from an entity and returns it. Returns `None` if
    /// the entity does not exist or has no `T`.
    pub fn remove<T: Component>(&mut self, entity: Entity) -> Option<T> {
        let location = self.entities.location(entity)?;
        let ty = TypeId::of::<T>();
        let source = &mut self.archetypes[location.archetype];
        let index = source.column_index(ty)?;
        let value = downcast_mut::<T>(&mut *source.columns[index])
            .0
            .swap_remove(location.row);
        source.ticks[index].swap_remove(location.row);
        let target = match self.remove_edges.get(&(location.archetype, ty)) {
            Some(&target) => target,
            None => {
                let source = &self.archetypes[location.archetype];
                let mut types = source.types.to_vec();
                let mut columns: Vec<_> = source.columns.iter().map(|c| c.new_empty()).collect();
                types.remove(index);
                columns.remove(index);
                let target = self.archetype_with(types.into(), || columns);
                self.remove_edges.insert((location.archetype, ty), target);
                target
            }
        };
        self.move_entity(entity, location, target, Some(index));
        Some(value)
    }

    /// Iterates over every entity that matches `Q`, reading only.
    ///
    /// # Panics
    ///
    /// If a component type appears twice in `Q`.
    pub fn query<Q: ReadOnlyQueryData>(&self) -> Query<'_, Q> {
        self.query_filtered::<Q, ()>()
    }

    /// Like [`query`](Self::query), for the entities that also pass the
    /// filter `F`, such as `Changed<Position>` or `(With<A>, Without<B>)`.
    ///
    /// # Panics
    ///
    /// If a component type appears twice in `Q`.
    pub fn query_filtered<Q: ReadOnlyQueryData, F: QueryFilter>(&self) -> Query<'_, Q> {
        let access = access_of::<Q>();
        let slices = self
            .archetypes
            .iter()
            .filter(|a| a.len() > 0 && matches(&access, &a.types) && F::matches_archetype(&a.types))
            .map(|a| {
                let mut fetcher = Fetcher::shared(
                    &a.types,
                    &a.columns,
                    &a.ticks,
                    &a.entities,
                    self.change_tick,
                );
                let mask = F::row_mask(&fetcher, self.last_run);
                (Q::fetch(&mut fetcher), mask)
            })
            .collect();
        Query::new(slices)
    }

    /// Iterates over every entity that matches `Q`, with write access.
    ///
    /// # Panics
    ///
    /// If a component type appears twice in `Q`.
    pub fn query_mut<Q: QueryData>(&mut self) -> Query<'_, Q> {
        self.query_filtered_mut::<Q, ()>()
    }

    /// Like [`query_mut`](Self::query_mut), for the entities that also pass
    /// the filter `F`.
    ///
    /// # Panics
    ///
    /// If a component type appears twice in `Q`.
    pub fn query_filtered_mut<Q: QueryData, F: QueryFilter>(&mut self) -> Query<'_, Q> {
        let access = access_of::<Q>();
        let (change_tick, last_run) = (self.change_tick, self.last_run);
        let slices = self
            .archetypes
            .iter_mut()
            .filter(|a| a.len() > 0 && matches(&access, &a.types) && F::matches_archetype(&a.types))
            .map(|a| {
                let Archetype {
                    types,
                    columns,
                    ticks,
                    entities,
                } = a;
                let mut fetcher = Fetcher::exclusive(types, columns, ticks, entities, change_tick);
                let mask = F::row_mask(&fetcher, last_run);
                (Q::fetch(&mut fetcher), mask)
            })
            .collect();
        Query::new(slices)
    }

    /// Adds a resource, returning the previous one of the same type.
    pub fn insert_resource<R: Send + Sync + 'static>(&mut self, resource: R) -> Option<R> {
        self.resources
            .insert(TypeId::of::<R>(), Box::new(resource))
            .map(|old| *old.downcast().expect("resource stored under its own type"))
    }

    /// The resource of type `R`, if there is one.
    pub fn resource<R: Send + Sync + 'static>(&self) -> Option<&R> {
        self.resources.get(&TypeId::of::<R>())?.downcast_ref()
    }

    /// The resource of type `R` for writing, if there is one.
    pub fn resource_mut<R: Send + Sync + 'static>(&mut self) -> Option<&mut R> {
        self.resources.get_mut(&TypeId::of::<R>())?.downcast_mut()
    }

    /// Removes and returns the resource of type `R`.
    pub fn remove_resource<R: Send + Sync + 'static>(&mut self) -> Option<R> {
        self.resources
            .remove(&TypeId::of::<R>())
            .map(|old| *old.downcast().expect("resource stored under its own type"))
    }

    /// Finds the archetype for the sorted `types`, creating it with
    /// `columns` if needed.
    fn archetype_with(
        &mut self,
        types: Box<[TypeId]>,
        columns: impl FnOnce() -> Vec<Box<dyn AnyColumn>>,
    ) -> usize {
        if let Some(&index) = self.by_types.get(&types) {
            return index;
        }
        let index = self.archetypes.len();
        self.archetypes.push(Archetype {
            types: types.clone(),
            columns: columns().into_boxed_slice(),
            ticks: types.iter().map(|_| Ticks::default()).collect(),
            entities: Vec::new(),
        });
        self.by_types.insert(types, index);
        index
    }

    /// Moves an entity's row to another archetype. Columns missing from the
    /// target are dropped; column `skip` was already removed by the caller.
    fn move_entity(&mut self, entity: Entity, from: Location, to: usize, skip: Option<usize>) {
        let (source, target) = two_mut(&mut self.archetypes, from.archetype, to);
        for (i, column) in source.columns.iter_mut().enumerate() {
            if Some(i) == skip {
                continue;
            }
            let (added, changed) = source.ticks[i].swap_remove(from.row);
            match target.column_index(source.types[i]) {
                Some(j) => {
                    column.swap_remove_into(from.row, &mut *target.columns[j]);
                    target.ticks[j].push(added, changed);
                }
                None => column.swap_remove_drop(from.row),
            }
        }
        let row = target.len();
        target.entities.push(entity);
        self.swap_remove_entity(from);
        self.entities
            .set_location(entity, Location { archetype: to, row });
    }

    /// Removes the entity in `location` from its archetype's entity list and
    /// updates the entity that took its row.
    fn swap_remove_entity(&mut self, location: Location) {
        let archetype = &mut self.archetypes[location.archetype];
        archetype.entities.swap_remove(location.row);
        if let Some(&moved) = archetype.entities.get(location.row) {
            self.entities.set_location(moved, location);
        }
    }
}

impl Default for World {
    fn default() -> Self {
        Self::new()
    }
}

impl fmt::Debug for World {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("World")
            .field("entities", &self.len())
            .field("archetypes", &self.archetypes.len())
            .field("resources", &self.resources.len())
            .finish_non_exhaustive()
    }
}

fn two_mut<T>(items: &mut [T], a: usize, b: usize) -> (&mut T, &mut T) {
    assert_ne!(a, b, "an entity cannot move into its own archetype");
    if a < b {
        let (left, right) = items.split_at_mut(b);
        (&mut left[a], &mut right[0])
    } else {
        let (left, right) = items.split_at_mut(a);
        (&mut right[0], &mut left[b])
    }
}
