//! The set of selected entities.

use tessaly_ecs::{Entity, Parent, World};

/// How a click or a box changes the selection.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pick {
    /// The picked entities become the selection.
    Replace,
    /// Picked entities that were selected are deselected, the others are
    /// added (Ctrl or Command).
    Toggle,
    /// The picked entities are added (Shift).
    Add,
}

impl Pick {
    /// The pick that the held modifier keys ask for.
    pub fn from_modifiers(modifiers: egui::Modifiers) -> Self {
        if modifiers.command || modifiers.ctrl {
            Self::Toggle
        } else if modifiers.shift {
            Self::Add
        } else {
            Self::Replace
        }
    }
}

/// Selected entities by stable ID, in the order they were selected. The
/// last one is the primary selection, which the inspector shows and whose
/// axes the local handles use.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Selection {
    ids: Vec<u64>,
}

impl Selection {
    /// The primary selection.
    pub fn primary(&self) -> Option<u64> {
        self.ids.last().copied()
    }

    /// Every selected ID, the primary last.
    pub fn ids(&self) -> &[u64] {
        &self.ids
    }

    /// Whether `id` is selected.
    pub fn contains(&self, id: u64) -> bool {
        self.ids.contains(&id)
    }

    /// Whether nothing is selected.
    pub fn is_empty(&self) -> bool {
        self.ids.is_empty()
    }

    /// How many entities are selected.
    pub fn len(&self) -> usize {
        self.ids.len()
    }

    /// Selects only `id`, or nothing.
    pub fn set(&mut self, id: Option<u64>) {
        self.ids.clear();
        self.ids.extend(id);
    }

    /// Selects exactly `ids`; the last one becomes the primary.
    pub fn set_all(&mut self, ids: &[u64]) {
        self.ids.clear();
        for &id in ids {
            self.add(id);
        }
    }

    /// Adds `id`, or makes it the primary if it was selected already.
    pub fn add(&mut self, id: u64) {
        self.ids.retain(|&s| s != id);
        self.ids.push(id);
    }

    /// Deselects `id` if it is selected, and selects it otherwise.
    pub fn toggle(&mut self, id: u64) {
        if self.contains(id) {
            self.ids.retain(|&s| s != id);
        } else {
            self.ids.push(id);
        }
    }

    /// Keeps the IDs for which `keep` returns true.
    pub fn retain(&mut self, keep: impl FnMut(&u64) -> bool) {
        self.ids.retain(keep);
    }

    /// Applies a click on `id`, or on empty space.
    pub fn click(&mut self, pick: Pick, id: Option<u64>) {
        match (pick, id) {
            (Pick::Replace, id) => self.set(id),
            (Pick::Toggle, Some(id)) => self.toggle(id),
            (Pick::Add, Some(id)) => self.add(id),
            // Clicking nothing with a modifier keeps the selection.
            (Pick::Toggle | Pick::Add, None) => {}
        }
    }

    /// Applies a box that contains `ids`.
    pub fn pick_many(&mut self, pick: Pick, ids: &[u64]) {
        match pick {
            Pick::Replace => self.set_all(ids),
            Pick::Add => ids.iter().for_each(|&id| self.add(id)),
            Pick::Toggle => ids.iter().for_each(|&id| self.toggle(id)),
        }
    }
}

/// The IDs in `ids` that have no ancestor in `ids`, in the same order.
/// Moving, deleting or copying these moves, deletes or copies the rest
/// with them.
pub fn roots(world: &World, ids: &[u64]) -> Vec<u64> {
    let selected: Vec<Entity> = ids
        .iter()
        .filter_map(|&id| crate::history::find(world, id))
        .collect();
    ids.iter()
        .copied()
        .filter(|&id| {
            let Some(entity) = crate::history::find(world, id) else {
                return false;
            };
            let mut ancestor = world.get::<Parent>(entity).map(Parent::get);
            // The world refuses cycles; the bound only guards against bugs.
            for _ in 0..1024 {
                let Some(current) = ancestor else {
                    return true;
                };
                if selected.contains(&current) {
                    return false;
                }
                ancestor = world.get::<Parent>(current).map(Parent::get);
            }
            true
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use tessaly_ecs::{Name, StableId};

    use super::*;

    #[test]
    fn clicks_replace_toggle_and_add() {
        let mut selection = Selection::default();
        selection.click(Pick::Replace, Some(1));
        assert_eq!(selection.ids(), [1]);
        selection.click(Pick::Add, Some(2));
        selection.click(Pick::Toggle, Some(3));
        assert_eq!(selection.ids(), [1, 2, 3]);
        assert_eq!(selection.primary(), Some(3));
        // Adding a selected entity makes it the primary.
        selection.click(Pick::Add, Some(1));
        assert_eq!(selection.ids(), [2, 3, 1]);
        selection.click(Pick::Toggle, Some(3));
        assert_eq!(selection.ids(), [2, 1]);
        // Empty space clears only without modifiers.
        selection.click(Pick::Toggle, None);
        selection.click(Pick::Add, None);
        assert_eq!(selection.len(), 2);
        selection.click(Pick::Replace, None);
        assert!(selection.is_empty());
        assert_eq!(selection.primary(), None);
    }

    #[test]
    fn boxes_pick_many() {
        let mut selection = Selection::default();
        selection.pick_many(Pick::Replace, &[4, 5]);
        assert_eq!(selection.ids(), [4, 5]);
        selection.pick_many(Pick::Toggle, &[5, 6]);
        assert_eq!(selection.ids(), [4, 6]);
        selection.pick_many(Pick::Add, &[4, 7]);
        assert_eq!(selection.ids(), [6, 4, 7]);
        selection.pick_many(Pick::Replace, &[]);
        assert!(selection.is_empty());
    }

    #[test]
    fn modifiers_choose_the_pick() {
        let mut modifiers = egui::Modifiers::NONE;
        assert_eq!(Pick::from_modifiers(modifiers), Pick::Replace);
        modifiers.shift = true;
        assert_eq!(Pick::from_modifiers(modifiers), Pick::Add);
        modifiers.ctrl = true;
        assert_eq!(Pick::from_modifiers(modifiers), Pick::Toggle);
    }

    #[test]
    fn roots_skip_entities_whose_ancestor_is_selected() {
        let mut world = World::new();
        let a = world.spawn((StableId(1), Name::new("a")));
        let b = world.spawn((StableId(2), Name::new("b")));
        let c = world.spawn((StableId(3), Name::new("c")));
        world.spawn((StableId(4), Name::new("d")));
        world.set_parent(b, a).unwrap();
        world.set_parent(c, b).unwrap();
        assert_eq!(roots(&world, &[3, 1, 4]), [1, 4]);
        assert_eq!(roots(&world, &[3, 2]), [2]);
        assert_eq!(roots(&world, &[3, 99]), [3]);
    }
}
