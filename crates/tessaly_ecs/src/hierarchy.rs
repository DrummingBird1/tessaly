//! Parent and child relations between entities, and transforms that follow
//! them.

use std::fmt;

use tessaly_math::{Mat4, Transform};

use crate::{Entity, NoSuchEntity, With, Without, World};

/// The entity's parent. Change it with [`World::set_parent`] and
/// [`World::remove_parent`], which keep [`Children`] in step.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Parent(pub(crate) Entity);

impl Parent {
    /// The parent entity.
    pub fn get(&self) -> Entity {
        self.0
    }
}

/// The entity's children, in the order they were added. Kept in step with
/// [`Parent`] by [`World::set_parent`] and [`World::remove_parent`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Children(Vec<Entity>);

impl Children {
    /// The children.
    pub fn as_slice(&self) -> &[Entity] {
        &self.0
    }

    /// Iterates over the children.
    pub fn iter(&self) -> impl Iterator<Item = Entity> + '_ {
        self.0.iter().copied()
    }
}

/// The world-space transform of an entity with a [`Transform`]: its own
/// transform combined with those of its ancestors. Written by
/// [`propagate_transforms`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GlobalTransform(pub Mat4);

impl Default for GlobalTransform {
    fn default() -> Self {
        Self(Mat4::IDENTITY)
    }
}

/// Why a parent could not be set.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HierarchyError {
    /// The child or the parent does not exist.
    NoSuchEntity(Entity),
    /// The parent is the child itself or one of its descendants.
    Cycle,
}

impl fmt::Display for HierarchyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoSuchEntity(e) => write!(f, "entity {e:?} does not exist"),
            Self::Cycle => f.write_str("the parent is the child or one of its descendants"),
        }
    }
}

impl std::error::Error for HierarchyError {}

impl From<NoSuchEntity> for HierarchyError {
    fn from(e: NoSuchEntity) -> Self {
        Self::NoSuchEntity(e.0)
    }
}

impl World {
    /// Makes `parent` the parent of `child`, moving it from its old parent
    /// if it had one.
    pub fn set_parent(&mut self, child: Entity, parent: Entity) -> Result<(), HierarchyError> {
        for e in [child, parent] {
            if !self.contains(e) {
                return Err(HierarchyError::NoSuchEntity(e));
            }
        }
        let mut ancestor = Some(parent);
        while let Some(a) = ancestor {
            if a == child {
                return Err(HierarchyError::Cycle);
            }
            ancestor = self.get::<Parent>(a).map(Parent::get);
        }
        self.remove_parent(child);
        self.insert(child, Parent(parent))?;
        match self.get_mut::<Children>(parent) {
            Some(mut children) => children.0.push(child),
            None => self.insert(parent, Children(vec![child]))?,
        }
        Ok(())
    }

    /// Detaches `child` from its parent, making it a root. Returns the old
    /// parent.
    pub fn remove_parent(&mut self, child: Entity) -> Option<Entity> {
        let parent = self.remove::<Parent>(child)?.0;
        self.forget_child(parent, child);
        self.mark_transform_changed(child);
        Some(parent)
    }

    /// Removals are not changes, so an entity that lost its parent marks its
    /// own transform for [`propagate_transforms`].
    fn mark_transform_changed(&mut self, entity: Entity) {
        if let Some(mut transform) = self.get_mut::<Transform>(entity) {
            transform.set_changed();
        }
    }

    /// Removes `child` from the [`Children`] of `parent`, removing the
    /// component when it becomes empty.
    fn forget_child(&mut self, parent: Entity, child: Entity) {
        let now_empty = match self.get_mut::<Children>(parent) {
            Some(mut children) => {
                children.0.retain(|&c| c != child);
                children.0.is_empty()
            }
            None => false,
        };
        if now_empty {
            self.remove::<Children>(parent);
        }
    }

    /// Keeps the hierarchy consistent before `entity` is despawned: it
    /// leaves its parent's children, and its children become roots.
    pub(crate) fn detach_for_despawn(&mut self, entity: Entity) {
        if let Some(parent) = self.get::<Parent>(entity).map(Parent::get) {
            self.forget_child(parent, entity);
        }
        if let Some(children) = self.remove::<Children>(entity) {
            for child in children.0 {
                self.remove::<Parent>(child);
                self.mark_transform_changed(child);
            }
        }
    }

    /// Despawns `entity` and all its descendants. Returns `false` if it did
    /// not exist.
    pub fn despawn_recursive(&mut self, entity: Entity) -> bool {
        if !self.contains(entity) {
            return false;
        }
        if let Some(parent) = self.get::<Parent>(entity).map(Parent::get) {
            self.forget_child(parent, entity);
        }
        let mut stack = vec![entity];
        while let Some(e) = stack.pop() {
            if let Some(children) = self.remove::<Children>(e) {
                stack.extend(children.0);
            }
            self.remove::<Parent>(e);
            self.despawn(e);
        }
        true
    }
}

/// Computes the [`GlobalTransform`] of every entity with a [`Transform`],
/// adding the component where it is missing.
///
/// Only subtrees in which a `Transform` or `Parent` changed since the last
/// run (see [`World::last_run`]) are recomputed. Run it once per frame,
/// after gameplay moved things and before rendering, for example as
/// `schedule.add_system(propagate_transforms)`.
pub fn propagate_transforms(world: &mut World) {
    let missing: Vec<Entity> = world
        .query_filtered::<Entity, (With<Transform>, Without<GlobalTransform>)>()
        .into_iter()
        .collect();
    for entity in missing {
        world
            .insert(entity, GlobalTransform::default())
            .expect("entity was just queried");
    }

    let roots: Vec<Entity> = world
        .query_filtered::<Entity, (With<Transform>, Without<Parent>)>()
        .into_iter()
        .collect();
    let mut stack: Vec<(Entity, Mat4, bool)> = roots
        .into_iter()
        .map(|root| (root, Mat4::IDENTITY, false))
        .collect();
    while let Some((entity, parent_matrix, parent_dirty)) = stack.pop() {
        let Some(local) = world.get::<Transform>(entity) else {
            // Children without a Transform break the chain.
            continue;
        };
        let dirty = parent_dirty
            || world.is_changed::<Transform>(entity)
            || world.is_changed::<Parent>(entity)
            || world.is_added::<GlobalTransform>(entity);
        let matrix = if dirty {
            let matrix = parent_matrix * local.to_matrix();
            world
                .get_mut::<GlobalTransform>(entity)
                .expect("every entity with a Transform has a GlobalTransform")
                .0 = matrix;
            matrix
        } else {
            world
                .get::<GlobalTransform>(entity)
                .expect("every entity with a Transform has a GlobalTransform")
                .0
        };
        if let Some(children) = world.get::<Children>(entity) {
            stack.extend(children.iter().map(|child| (child, matrix, dirty)));
        }
    }
}
