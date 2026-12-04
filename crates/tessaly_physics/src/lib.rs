//! Physics for Tessaly, backed by [Jolt Physics](https://github.com/jrouwe/JoltPhysics).
//!
//! Entities with a [`RigidBody`], a [`Collider`] and a `Transform` become
//! bodies in the [`Physics`] resource. [`step_physics`] builds and removes
//! bodies as entities change, runs fixed simulation steps, and writes the
//! results back to the entities' transforms:
//!
//! ```
//! use tessaly_ecs::World;
//! use tessaly_math::{Transform, Vec3};
//! use tessaly_physics::{Collider, Physics, PhysicsSettings, RigidBody, step_physics};
//!
//! let mut world = World::new();
//! world.insert_resource(Physics::new(PhysicsSettings::default()).unwrap());
//! world.spawn((
//!     Transform::from_translation(Vec3::new(0.0, -1.0, 0.0)),
//!     RigidBody::fixed(),
//!     Collider::cuboid(50.0, 1.0, 50.0),
//! ));
//! let ball = world.spawn((
//!     Transform::from_translation(Vec3::new(0.0, 3.0, 0.0)),
//!     RigidBody::dynamic(),
//!     Collider::sphere(0.5),
//! ));
//! for _ in 0..60 {
//!     step_physics(&mut world, 1.0 / 60.0);
//! }
//! assert!(world.get::<Transform>(ball).unwrap().translation.y < 3.0);
//! ```
//!
//! The backend is an implementation detail: no type of the Jolt binding
//! appears in this crate's interface (ADR 0011).

mod components;
mod error;
mod jobs;
mod world;

pub use components::{BodyKind, Collider, CollisionEvent, RayHit, RigidBody, Velocity};
#[allow(deprecated)]
pub use error::PhysicsError;
pub use error::{Error, Result};
pub use world::{Physics, PhysicsSettings, step_physics};

use tessaly_ecs::SceneRegistry;

/// Registers [`RigidBody`], [`Collider`] and [`Velocity`] with a scene
/// registry, as `tessaly::RigidBody`, `tessaly::Collider` and
/// `tessaly::Velocity`, so that saved scenes keep their physics.
pub fn register_scene_components(registry: &mut SceneRegistry) {
    registry
        .register_default::<RigidBody>("tessaly::RigidBody")
        .register_default::<Collider>("tessaly::Collider")
        .register_default::<Velocity>("tessaly::Velocity");
}
