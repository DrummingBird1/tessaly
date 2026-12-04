//! What almost every game uses, for `use tessaly::prelude::*;`.
//!
//! The ECS's world, queries, commands and schedules; the math types; the
//! components that games put on entities most often; and the engine-wide
//! [`Error`] and [`Result`]. Everything else is reached through the crate's
//! modules, such as [`render`](crate::render) or [`ui`](crate::ui).

pub use crate::anim::AnimationPlayer;
pub use crate::audio::{Audio, AudioListener, AudioSource};
pub use crate::ecs::{
    Added, Changed, Children, Commands, Entity, Events, GlobalTransform, Mut, Name, Parent, Query,
    Schedule, StableId, With, Without, World,
};
pub use crate::math::{Aabb, Mat4, Quat, Transform, Vec2, Vec3, Vec4};
pub use crate::physics::{BodyKind, Collider, Physics, RigidBody, Velocity};
pub use crate::render::{Light, Model};
pub use crate::{Error, Result};
