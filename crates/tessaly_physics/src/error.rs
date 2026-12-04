//! The crate's error type.

use tessaly_ecs::Entity;

/// What went wrong in `tessaly_physics`.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Error {
    /// A setting is out of range, such as a timestep that is not positive.
    InvalidSettings(String),
    /// The entity has no rigid body in the physics world.
    NoBody(Entity),
    /// The physics engine refused an operation.
    Backend(String),
}

/// The result of this crate's fallible functions.
pub type Result<T> = std::result::Result<T, Error>;

/// The old name of [`Error`].
#[deprecated(since = "0.2.0", note = "renamed to `tessaly_physics::Error`")]
pub type PhysicsError = Error;

impl Error {
    pub(crate) fn backend(error: impl std::fmt::Display) -> Self {
        Self::Backend(error.to_string())
    }
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidSettings(message) => write!(f, "invalid physics settings: {message}"),
            Self::NoBody(entity) => write!(f, "{entity:?} has no rigid body"),
            Self::Backend(message) => write!(f, "the physics engine failed: {message}"),
        }
    }
}

impl std::error::Error for Error {}
