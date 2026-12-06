//! Undo and redo.
//!
//! A change stores the full state of every entity it touched, before and
//! after, as component values keyed by [`StableId`]. Applying a state
//! spawns, edits or despawns entities to match it, so a change still
//! applies after its entities were deleted and restored by other changes.

use std::time::{Duration, Instant};

use tessaly_ecs::reflect::Value;
use tessaly_ecs::{Entity, SceneRegistry, StableId, World};

/// The registered components of an entity, by name.
pub type EntityState = Vec<(String, Value)>;

/// Edits of the same thing closer together than this become one change.
const MERGE_WINDOW: Duration = Duration::from_millis(800);

/// The entity with a stable ID.
pub fn find(world: &World, id: u64) -> Option<Entity> {
    world
        .query::<(Entity, &StableId)>()
        .into_iter()
        .find(|(_, stable)| stable.0 == id)
        .map(|(entity, _)| entity)
}

/// A stable ID that no entity in the world has.
pub fn next_id(world: &World) -> u64 {
    world
        .query::<&StableId>()
        .into_iter()
        .map(|id| id.0 + 1)
        .max()
        .unwrap_or(1)
}

/// The state of the entity with stable ID `id`, or `None` if there is none.
pub fn capture(world: &World, registry: &SceneRegistry, id: u64) -> Option<EntityState> {
    let entity = find(world, id)?;
    let state = registry
        .components_of(world, entity)
        .into_iter()
        .filter_map(|name| {
            let value = registry.get_value(world, entity, name).ok()??;
            Some((name.to_owned(), value))
        })
        .collect();
    Some(state)
}

/// Makes the world match `states`: entities with a state get exactly those
/// components (spawned if missing), entities with `None` are despawned.
pub fn apply(world: &mut World, registry: &SceneRegistry, states: &[(u64, Option<EntityState>)]) {
    // Spawn first, so that references between the entities resolve.
    for (id, state) in states {
        if state.is_some() && find(world, *id).is_none() {
            world.spawn((StableId(*id),));
        }
    }
    for (id, state) in states {
        let (Some(state), Some(entity)) = (state, find(world, *id)) else {
            continue;
        };
        for name in registry.components_of(world, entity) {
            if !state.iter().any(|(n, _)| n == name) {
                registry.remove(world, entity, name);
            }
        }
        for (name, value) in state {
            if let Err(err) = registry.set_value(world, entity, name, value) {
                log::warn!("cannot restore {name} of entity {id}: {err}");
            }
        }
    }
    for (id, state) in states {
        if state.is_none()
            && let Some(entity) = find(world, *id)
        {
            world.despawn(entity);
        }
    }
}

/// One undoable change.
#[derive(Clone, Debug)]
pub struct Change {
    /// What the change did, for menus.
    pub label: String,
    /// The states of the touched entities before the change.
    pub before: Vec<(u64, Option<EntityState>)>,
    /// Their states after it.
    pub after: Vec<(u64, Option<EntityState>)>,
    /// Changes with the same key in quick succession are merged, such as
    /// the steps of dragging a value.
    pub merge_key: Option<String>,
    time: Instant,
}

impl Change {
    /// Captures `ids` before `edit` changes the world, and again after.
    pub fn record(
        world: &mut World,
        registry: &SceneRegistry,
        label: impl Into<String>,
        ids: &[u64],
        merge_key: Option<String>,
        edit: impl FnOnce(&mut World),
    ) -> Self {
        let before = ids
            .iter()
            .map(|&id| (id, capture(world, registry, id)))
            .collect();
        edit(world);
        let after = ids
            .iter()
            .map(|&id| (id, capture(world, registry, id)))
            .collect();
        Self {
            label: label.into(),
            before,
            after,
            merge_key,
            time: Instant::now(),
        }
    }

    /// A change from states captured before and after it happened, for
    /// edits that span several frames, such as dragging a handle.
    pub fn between(
        label: impl Into<String>,
        before: Vec<(u64, Option<EntityState>)>,
        after: Vec<(u64, Option<EntityState>)>,
    ) -> Self {
        Self {
            label: label.into(),
            before,
            after,
            merge_key: None,
            time: Instant::now(),
        }
    }

    /// Whether the change changed anything.
    pub fn is_empty(&self) -> bool {
        self.before == self.after
    }
}

/// The undo and redo stacks.
#[derive(Default)]
pub struct History {
    undo: Vec<Change>,
    redo: Vec<Change>,
    /// Bumped by every change, undo and redo, to tell whether the world
    /// changed since it was saved.
    version: u64,
}

impl History {
    /// Adds a change that was already applied to the world.
    pub fn push(&mut self, change: Change) {
        if change.is_empty() {
            return;
        }
        self.redo.clear();
        self.version += 1;
        if let Some(last) = self.undo.last_mut()
            && change.merge_key.is_some()
            && last.merge_key == change.merge_key
            && change.time.duration_since(last.time) < MERGE_WINDOW
        {
            last.after = change.after;
            last.time = change.time;
            return;
        }
        self.undo.push(change);
    }

    /// Reverts the last change and returns its label.
    pub fn undo(&mut self, world: &mut World, registry: &SceneRegistry) -> Option<String> {
        let change = self.undo.pop()?;
        apply(world, registry, &change.before);
        let label = change.label.clone();
        self.redo.push(change);
        self.version += 1;
        Some(label)
    }

    /// Applies the last undone change again and returns its label.
    pub fn redo(&mut self, world: &mut World, registry: &SceneRegistry) -> Option<String> {
        let change = self.redo.pop()?;
        apply(world, registry, &change.after);
        let label = change.label.clone();
        self.undo.push(change);
        self.version += 1;
        Some(label)
    }

    /// The label of the change [`undo`](Self::undo) would revert.
    pub fn undo_label(&self) -> Option<&str> {
        self.undo.last().map(|c| c.label.as_str())
    }

    /// The label of the change [`redo`](Self::redo) would apply.
    pub fn redo_label(&self) -> Option<&str> {
        self.redo.last().map(|c| c.label.as_str())
    }

    /// A number that changes whenever the world is changed through the
    /// history.
    pub fn version(&self) -> u64 {
        self.version
    }

    /// Forgets every change, for a newly opened world.
    pub fn clear(&mut self) {
        self.undo.clear();
        self.redo.clear();
        self.version += 1;
    }

    /// Ends merging, so the next change starts a new undo step.
    pub fn seal(&mut self) {
        if let Some(last) = self.undo.last_mut() {
            last.merge_key = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use tessaly_ecs::{Children, Name, Parent};
    use tessaly_math::{Transform, Vec3};

    use super::*;

    fn world() -> (World, SceneRegistry) {
        let registry = SceneRegistry::new();
        let mut world = World::new();
        let root = world.spawn((StableId(1), Name::new("root"), Transform::IDENTITY));
        let child = world.spawn((StableId(2), Name::new("child"), Transform::IDENTITY));
        world.set_parent(child, root).unwrap();
        (world, registry)
    }

    fn name(world: &World, id: u64) -> Option<String> {
        world
            .get::<Name>(find(world, id)?)
            .map(|n| n.as_str().to_owned())
    }

    #[test]
    fn edits_undo_and_redo() {
        let (mut world, registry) = world();
        let mut history = History::default();
        let change = Change::record(&mut world, &registry, "rename", &[1], None, |world| {
            let root = find(world, 1).unwrap();
            world.insert(root, Name::new("renamed")).unwrap();
        });
        history.push(change);
        assert_eq!(name(&world, 1).as_deref(), Some("renamed"));
        assert_eq!(
            history.undo(&mut world, &registry).as_deref(),
            Some("rename")
        );
        assert_eq!(name(&world, 1).as_deref(), Some("root"));
        assert_eq!(
            history.redo(&mut world, &registry).as_deref(),
            Some("rename")
        );
        assert_eq!(name(&world, 1).as_deref(), Some("renamed"));
        assert!(history.redo(&mut world, &registry).is_none());
    }

    #[test]
    fn deleted_entities_come_back_with_their_hierarchy() {
        let (mut world, registry) = world();
        let mut history = History::default();
        history.push(Change::record(
            &mut world,
            &registry,
            "delete",
            &[1, 2],
            None,
            |world| {
                let root = find(world, 1).unwrap();
                world.despawn_recursive(root);
            },
        ));
        assert!(find(&world, 1).is_none() && find(&world, 2).is_none());
        history.undo(&mut world, &registry);
        let (root, child) = (find(&world, 1).unwrap(), find(&world, 2).unwrap());
        assert_eq!(world.get::<Parent>(child).map(Parent::get), Some(root));
        assert_eq!(world.get::<Children>(root).unwrap().as_slice(), [child]);
        history.redo(&mut world, &registry);
        assert!(find(&world, 1).is_none() && find(&world, 2).is_none());
    }

    #[test]
    fn spawns_undo_to_nothing_and_removed_components_return() {
        let (mut world, registry) = world();
        let mut history = History::default();
        let id = next_id(&world);
        assert_eq!(id, 3);
        history.push(Change::record(
            &mut world,
            &registry,
            "create",
            &[id],
            None,
            |world| {
                world.spawn((StableId(id), Transform::from_translation(Vec3::X)));
            },
        ));
        history.push(Change::record(
            &mut world,
            &registry,
            "remove transform",
            &[id],
            None,
            |world| {
                let entity = find(world, id).unwrap();
                world.remove::<Transform>(entity);
            },
        ));
        history.undo(&mut world, &registry);
        let entity = find(&world, id).unwrap();
        assert_eq!(world.get::<Transform>(entity).unwrap().translation, Vec3::X);
        history.undo(&mut world, &registry);
        assert!(find(&world, id).is_none());
    }

    #[test]
    fn quick_edits_of_the_same_thing_merge() {
        let (mut world, registry) = world();
        let mut history = History::default();
        for step in 1..=3 {
            history.push(Change::record(
                &mut world,
                &registry,
                "move",
                &[1],
                Some("move 1".to_owned()),
                |world| {
                    let root = find(world, 1).unwrap();
                    world
                        .insert(root, Transform::from_translation(Vec3::X * step as f32))
                        .unwrap();
                },
            ));
        }
        history.undo(&mut world, &registry);
        let root = find(&world, 1).unwrap();
        assert_eq!(
            world.get::<Transform>(root).unwrap().translation,
            Vec3::ZERO
        );
        assert!(history.undo_label().is_none());

        // A sealed step does not merge with the next one.
        history.redo(&mut world, &registry);
        history.seal();
        history.push(Change::record(
            &mut world,
            &registry,
            "move",
            &[1],
            Some("move 1".to_owned()),
            |world| {
                let root = find(world, 1).unwrap();
                world.insert(root, Transform::IDENTITY).unwrap();
            },
        ));
        history.undo(&mut world, &registry);
        let root = find(&world, 1).unwrap();
        assert_eq!(
            world.get::<Transform>(root).unwrap().translation,
            Vec3::X * 3.0
        );
    }

    #[test]
    fn changes_without_effect_are_dropped() {
        let (mut world, registry) = world();
        let mut history = History::default();
        history.push(Change::record(
            &mut world,
            &registry,
            "nothing",
            &[1],
            None,
            |_| {},
        ));
        assert!(history.undo_label().is_none());
        assert_eq!(history.version(), 0);
    }
}
