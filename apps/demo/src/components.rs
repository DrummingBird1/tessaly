//! The game's own components, shared by the game and the asset generator.

use serde::{Deserialize, Serialize};
use tessaly::ecs::SceneRegistry;

/// A beacon the player lights. Its script sets `lit`; the game turns its
/// light on and counts it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Beacon {
    /// Whether the player has lit it.
    pub lit: bool,
}

/// The engine's components and the game's, for loading and saving the
/// island and for scripts.
pub fn registry() -> SceneRegistry {
    let mut registry = tessaly::scene_registry();
    registry.register_default::<Beacon>("beacons::Beacon");
    registry
}
