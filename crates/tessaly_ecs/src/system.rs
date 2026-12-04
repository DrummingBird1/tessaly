//! Systems that declare what they access, so a schedule can run them in
//! parallel, and the commands they record.

use std::any::{Any, TypeId, type_name};
use std::collections::HashMap;
use std::fmt;

use crate::bundle::Bundle;
use crate::change::{Mut, Tick};
use crate::entity::{Entities, Entity};
use crate::event::Events;
use crate::query::{
    ColumnRef, ComponentAccess, Fetcher, Query, QueryData, QueryFilter, access_of, matches,
};
use crate::storage::downcast_mut;
use crate::{Component, World};

/// A deferred change to the world.
pub(crate) type Command = Box<dyn FnOnce(&mut World) + Send>;

type Resource = dyn Any + Send + Sync;

/// What a system reads and writes.
#[derive(Clone, Debug, Default)]
pub struct Access {
    reads: Vec<(TypeId, &'static str)>,
    writes: Vec<(TypeId, &'static str)>,
    resource_reads: Vec<(TypeId, &'static str)>,
    resource_writes: Vec<(TypeId, &'static str)>,
}

fn contains(list: &[(TypeId, &'static str)], ty: TypeId) -> bool {
    list.iter().any(|&(t, _)| t == ty)
}

fn overlaps(a: &[(TypeId, &'static str)], b: &[(TypeId, &'static str)]) -> bool {
    a.iter().any(|&(t, _)| contains(b, t))
}

impl Access {
    fn reads_component(&self, ty: TypeId) -> bool {
        contains(&self.reads, ty) || contains(&self.writes, ty)
    }

    fn writes_component(&self, ty: TypeId) -> bool {
        contains(&self.writes, ty)
    }

    fn reads_resource(&self, ty: TypeId) -> bool {
        contains(&self.resource_reads, ty) || contains(&self.resource_writes, ty)
    }

    fn writes_resource(&self, ty: TypeId) -> bool {
        contains(&self.resource_writes, ty)
    }

    /// Whether two systems with these accesses may not run at the same
    /// time: one writes something the other reads or writes.
    pub fn conflicts_with(&self, other: &Access) -> bool {
        let writes_read = |a: &Access, b: &Access| {
            overlaps(&a.writes, &b.reads)
                || overlaps(&a.writes, &b.writes)
                || overlaps(&a.resource_writes, &b.resource_reads)
                || overlaps(&a.resource_writes, &b.resource_writes)
        };
        writes_read(self, other) || writes_read(other, self)
    }
}

type RunFn = Box<dyn FnMut(&mut SystemContext<'_>) + Send>;

/// A system that declares what it accesses, so that a
/// [`Schedule`](crate::Schedule) can run it in parallel with others.
///
/// ```
/// use tessaly_ecs::{Schedule, System, World};
///
/// struct Position(f32);
/// struct Velocity(f32);
///
/// let mut schedule = Schedule::new();
/// schedule.add(
///     System::new("integrate", |ctx| {
///         for (mut p, v) in ctx.query::<(&mut Position, &Velocity)>() {
///             p.0 += v.0;
///         }
///     })
///     .writes::<Position>()
///     .reads::<Velocity>(),
/// );
///
/// let mut world = World::new();
/// let e = world.spawn((Position(0.0), Velocity(1.0)));
/// schedule.run(&mut world);
/// assert_eq!(world.get::<Position>(e).unwrap().0, 1.0);
/// ```
pub struct System {
    pub(crate) name: &'static str,
    pub(crate) run: RunFn,
    pub(crate) access: Access,
}

impl System {
    /// A system called `name` (for error messages and profiling) that runs
    /// `f`. It may access nothing until access is declared with the builder
    /// methods.
    pub fn new(name: &'static str, f: impl FnMut(&mut SystemContext<'_>) + Send + 'static) -> Self {
        Self {
            name,
            run: Box::new(f),
            access: Access::default(),
        }
    }

    /// Declares that the system reads component `T`.
    #[must_use]
    pub fn reads<T: Component>(mut self) -> Self {
        self.access
            .reads
            .push((TypeId::of::<T>(), type_name::<T>()));
        self
    }

    /// Declares that the system writes (and reads) component `T`.
    #[must_use]
    pub fn writes<T: Component>(mut self) -> Self {
        self.access
            .writes
            .push((TypeId::of::<T>(), type_name::<T>()));
        self
    }

    /// Declares that the system reads resource `R`.
    #[must_use]
    pub fn reads_resource<R: Send + Sync + 'static>(mut self) -> Self {
        self.access
            .resource_reads
            .push((TypeId::of::<R>(), type_name::<R>()));
        self
    }

    /// Declares that the system writes (and reads) resource `R`.
    #[must_use]
    pub fn writes_resource<R: Send + Sync + 'static>(mut self) -> Self {
        self.access
            .resource_writes
            .push((TypeId::of::<R>(), type_name::<R>()));
        self
    }

    /// Declares that the system reads events of type `E`.
    #[must_use]
    pub fn reads_events<E: Send + Sync + 'static>(self) -> Self {
        self.reads_resource::<Events<E>>()
    }

    /// Declares that the system sends events of type `E`.
    #[must_use]
    pub fn sends_events<E: Send + Sync + 'static>(self) -> Self {
        self.writes_resource::<Events<E>>()
    }

    /// The system's name.
    pub fn name(&self) -> &'static str {
        self.name
    }

    /// What the system declared it accesses.
    pub fn access(&self) -> &Access {
        &self.access
    }
}

impl fmt::Debug for System {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("System")
            .field("name", &self.name)
            .field("access", &self.access)
            .finish_non_exhaustive()
    }
}

/// The columns of one archetype that a system may use.
struct ArchetypeView<'w> {
    types: &'w [TypeId],
    entities: &'w [Entity],
    /// `None` for columns the system did not declare.
    columns: Vec<Option<ColumnRef<'w>>>,
}

enum ResourceRef<'w> {
    Shared(&'w Resource),
    Mut(&'w mut Resource),
}

/// What a running [`System`] can reach: the components and resources it
/// declared, and [`Commands`] for changes that must wait until the systems
/// running beside it are done.
///
/// Every access is checked against the declaration. Using something
/// undeclared panics, naming the system and the type.
pub struct SystemContext<'w> {
    name: &'static str,
    access: &'w Access,
    archetypes: Vec<ArchetypeView<'w>>,
    resources: HashMap<TypeId, ResourceRef<'w>>,
    entities: &'w Entities,
    commands: Vec<Command>,
    change_tick: Tick,
    last_run: Tick,
}

impl std::fmt::Debug for SystemContext<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SystemContext")
            .field("name", &self.name)
            .field("change_tick", &self.change_tick)
            .field("last_run", &self.last_run)
            .finish_non_exhaustive()
    }
}

impl<'w> SystemContext<'w> {
    /// The system's name.
    pub fn name(&self) -> &'static str {
        self.name
    }

    /// The tick that changes made by this system are recorded at.
    pub fn change_tick(&self) -> Tick {
        self.change_tick
    }

    /// The tick of this system's previous run; [`Changed`](crate::Changed)
    /// and [`Added`](crate::Added) count changes after it.
    pub fn last_run(&self) -> Tick {
        self.last_run
    }

    fn check(&self, access: &[ComponentAccess]) {
        for a in access {
            let declared = if a.mutable {
                self.access.writes_component(a.type_id)
            } else {
                self.access.reads_component(a.type_id)
            };
            assert!(
                declared,
                "system `{}` {} component {} without declaring it; add .{}::<{}>() to the system",
                self.name,
                if a.mutable { "writes" } else { "reads" },
                a.type_name,
                if a.mutable { "writes" } else { "reads" },
                a.type_name,
            );
        }
    }

    /// Iterates over every entity that matches `Q`.
    ///
    /// # Panics
    ///
    /// If `Q` uses a component the system did not declare, or a component
    /// type twice.
    pub fn query<Q: QueryData>(&mut self) -> Query<'_, Q> {
        self.query_filtered::<Q, ()>()
    }

    /// Like [`query`](Self::query), for the entities that also pass the
    /// filter `F`.
    pub fn query_filtered<Q: QueryData, F: QueryFilter>(&mut self) -> Query<'_, Q> {
        let access = access_of::<Q>();
        self.check(&access);
        let mut filter_access = Vec::new();
        F::access(&mut filter_access);
        self.check(&filter_access);
        let (change_tick, last_run) = (self.change_tick, self.last_run);
        let slices = self
            .archetypes
            .iter_mut()
            .filter(|a| {
                !a.entities.is_empty() && matches(&access, a.types) && F::matches_archetype(a.types)
            })
            .map(|a| {
                let columns = a
                    .columns
                    .iter_mut()
                    .map(|c| c.as_mut().map(ColumnRef::reborrow))
                    .collect();
                let mut fetcher = Fetcher::from_refs(a.types, columns, a.entities, change_tick);
                let mask = F::row_mask(&fetcher, last_run);
                (Q::fetch(&mut fetcher), mask)
            })
            .collect();
        Query::new(slices)
    }

    /// Whether the entity exists. Entities spawned by commands exist only
    /// after the commands were applied.
    pub fn contains(&self, entity: Entity) -> bool {
        self.entities.location(entity).is_some()
    }

    /// The entity's `T`, if it exists and has one.
    ///
    /// # Panics
    ///
    /// If the system did not declare that it reads `T`.
    pub fn get<T: Component>(&self, entity: Entity) -> Option<&T> {
        self.check(&[component_access::<T>(false)]);
        let location = self.entities.location(entity)?;
        let view = &self.archetypes[location.archetype];
        let i = view.types.binary_search(&TypeId::of::<T>()).ok()?;
        let column: &dyn crate::storage::AnyColumn = match view.columns[i].as_ref()? {
            ColumnRef::Shared(c, _) => *c,
            ColumnRef::Mut(c, _) => &**c,
        };
        crate::storage::downcast::<T>(column).0.get(location.row)
    }

    /// The entity's `T` for writing, if it exists and has one.
    ///
    /// # Panics
    ///
    /// If the system did not declare that it writes `T`.
    pub fn get_mut<T: Component>(&mut self, entity: Entity) -> Option<Mut<'_, T>> {
        self.check(&[component_access::<T>(true)]);
        let location = self.entities.location(entity)?;
        let view = &mut self.archetypes[location.archetype];
        let i = view.types.binary_search(&TypeId::of::<T>()).ok()?;
        match view.columns[i].as_mut()? {
            ColumnRef::Mut(c, ticks) => Some(Mut::new(
                &mut downcast_mut::<T>(&mut **c).0[location.row],
                &mut ticks.changed[location.row],
                self.change_tick,
            )),
            ColumnRef::Shared(..) => unreachable!("declared writes get exclusive columns"),
        }
    }

    /// The resource of type `R`, if there is one.
    ///
    /// # Panics
    ///
    /// If the system did not declare that it reads `R`.
    pub fn resource<R: Send + Sync + 'static>(&self) -> Option<&R> {
        assert!(
            self.access.reads_resource(TypeId::of::<R>()),
            "system `{}` reads resource {} without declaring it; add .reads_resource::<{}>()",
            self.name,
            type_name::<R>(),
            type_name::<R>(),
        );
        match self.resources.get(&TypeId::of::<R>())? {
            ResourceRef::Shared(r) => r.downcast_ref(),
            ResourceRef::Mut(r) => r.downcast_ref(),
        }
    }

    /// The resource of type `R` for writing, if there is one.
    ///
    /// # Panics
    ///
    /// If the system did not declare that it writes `R`.
    pub fn resource_mut<R: Send + Sync + 'static>(&mut self) -> Option<&mut R> {
        assert!(
            self.access.writes_resource(TypeId::of::<R>()),
            "system `{}` writes resource {} without declaring it; add .writes_resource::<{}>()",
            self.name,
            type_name::<R>(),
            type_name::<R>(),
        );
        match self.resources.get_mut(&TypeId::of::<R>())? {
            ResourceRef::Mut(r) => r.downcast_mut(),
            ResourceRef::Shared(_) => unreachable!("declared writes get exclusive resources"),
        }
    }

    /// The events of type `E`, if [`World::add_event`] added them.
    ///
    /// # Panics
    ///
    /// If the system did not declare [`System::reads_events`] (or
    /// [`System::sends_events`]) for `E`.
    pub fn events<E: Send + Sync + 'static>(&self) -> Option<&Events<E>> {
        self.resource::<Events<E>>()
    }

    /// Sends an event.
    ///
    /// # Panics
    ///
    /// If the system did not declare [`System::sends_events`] for `E`, or
    /// [`World::add_event`] was not called for it.
    pub fn send_event<E: Send + Sync + 'static>(&mut self, event: E) {
        let name = self.name;
        self.resource_mut::<Events<E>>()
            .unwrap_or_else(|| {
                panic!(
                    "system `{name}` sends {}, but add_event was not called for it",
                    type_name::<E>()
                )
            })
            .send(event);
    }

    /// Records changes that the schedule applies after this system and the
    /// systems running beside it finished, in the order systems were added.
    pub fn commands(&mut self) -> Commands<'_> {
        Commands {
            queue: &mut self.commands,
            entities: self.entities,
        }
    }

    pub(crate) fn into_commands(self) -> Vec<Command> {
        self.commands
    }
}

fn component_access<T: Component>(mutable: bool) -> ComponentAccess {
    let mut out = Vec::new();
    if mutable {
        <&mut T as QueryData>::access(&mut out);
    } else {
        <&T as QueryData>::access(&mut out);
    }
    out.pop().expect("one component")
}

/// Changes to the world recorded while systems run, applied later.
pub struct Commands<'a> {
    queue: &'a mut Vec<Command>,
    entities: &'a Entities,
}

impl std::fmt::Debug for Commands<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Commands")
            .field("queued", &self.queue.len())
            .finish_non_exhaustive()
    }
}

impl Commands<'_> {
    /// Spawns an entity with `bundle`. The returned ID is valid at once, so
    /// later commands can use it, but the entity exists only after the
    /// commands are applied.
    pub fn spawn<B: Bundle>(&mut self, bundle: B) -> Entity {
        let entity = self.entities.reserve();
        self.queue.push(Box::new(move |world: &mut World| {
            let spawned = world.spawn_reserved(entity, bundle);
            debug_assert!(spawned, "a reserved entity is spawned once");
        }));
        entity
    }

    /// Despawns an entity, if it still exists then.
    pub fn despawn(&mut self, entity: Entity) {
        self.add(move |world| {
            world.despawn(entity);
        });
    }

    /// Adds or replaces a component, if the entity still exists then.
    pub fn insert<T: Component>(&mut self, entity: Entity, value: T) {
        self.add(move |world| {
            let _ = world.insert(entity, value);
        });
    }

    /// Removes a component, if the entity still exists then.
    pub fn remove<T: Component>(&mut self, entity: Entity) {
        self.add(move |world| {
            world.remove::<T>(entity);
        });
    }

    /// Makes `parent` the parent of `child`, if both still exist then and
    /// this creates no cycle.
    pub fn set_parent(&mut self, child: Entity, parent: Entity) {
        self.add(move |world| {
            let _ = world.set_parent(child, parent);
        });
    }

    /// Despawns an entity and its descendants, if it still exists then.
    pub fn despawn_recursive(&mut self, entity: Entity) {
        self.add(move |world| {
            world.despawn_recursive(entity);
        });
    }

    /// Records any change to the world.
    pub fn add(&mut self, command: impl FnOnce(&mut World) + Send + 'static) {
        self.queue.push(Box::new(command));
    }
}

/// Hands out the world's columns and resources to the systems of one stage:
/// each declared write to its system exclusively, each declared read shared.
/// The stage's systems must not conflict.
pub(crate) fn split_world<'w>(
    world: &'w mut World,
    systems: &[(&'static str, &'w Access, Tick)],
) -> Vec<SystemContext<'w>> {
    let change_tick = world.change_tick();
    let (archetypes, resources, entities) = world.parts_mut();
    let mut contexts: Vec<SystemContext<'w>> = systems
        .iter()
        .map(|&(name, access, last_run)| SystemContext {
            name,
            access,
            archetypes: Vec::with_capacity(archetypes.len()),
            resources: HashMap::new(),
            entities,
            commands: Vec::new(),
            change_tick,
            last_run,
        })
        .collect();

    for archetype in archetypes.iter_mut() {
        let types: &'w [TypeId] = &archetype.types;
        let entities: &'w [Entity] = &archetype.entities;
        for context in &mut contexts {
            context.archetypes.push(ArchetypeView {
                types,
                entities,
                columns: types.iter().map(|_| None).collect(),
            });
        }
        let index = contexts[0].archetypes.len() - 1;
        let columns = archetype.columns.iter_mut().zip(archetype.ticks.iter_mut());
        for (i, (column, ticks)) in columns.enumerate() {
            let ty = types[i];
            match systems.iter().position(|s| s.1.writes_component(ty)) {
                Some(writer) => {
                    contexts[writer].archetypes[index].columns[i] =
                        Some(ColumnRef::Mut(&mut **column, ticks));
                }
                None => {
                    let column: &'w crate::storage::BoxedColumn = column;
                    let ticks: &'w crate::storage::Ticks = ticks;
                    for (context, system) in contexts.iter_mut().zip(systems) {
                        if system.1.reads_component(ty) {
                            context.archetypes[index].columns[i] =
                                Some(ColumnRef::Shared(&**column, ticks));
                        }
                    }
                }
            }
        }
    }

    for (&ty, resource) in resources.iter_mut() {
        match systems.iter().position(|s| s.1.writes_resource(ty)) {
            Some(writer) => {
                contexts[writer]
                    .resources
                    .insert(ty, ResourceRef::Mut(&mut **resource));
            }
            None => {
                let resource: &'w Resource = &**resource;
                for (context, system) in contexts.iter_mut().zip(systems) {
                    if system.1.reads_resource(ty) {
                        context.resources.insert(ty, ResourceRef::Shared(resource));
                    }
                }
            }
        }
    }
    contexts
}
