//! The crate's error type.

use std::fmt;

use serde::{de, ser};

use crate::Entity;

/// What went wrong in `tessaly_ecs`.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Error {
    /// The entity does not exist: it was never spawned, or it was despawned.
    NoSuchEntity(Entity),
    /// A parent would be the child itself or one of its descendants.
    HierarchyCycle,
    /// A value could not be converted to or from a
    /// [`Value`](crate::reflect::Value).
    Reflect(String),
    /// The text is not a valid scene, or a component value does not match
    /// its type. Unknown component names are reported here too.
    SceneParse {
        /// What the parser reported.
        message: String,
        /// The line of the error, counted from 1.
        line: usize,
        /// The column of the error, counted from 1.
        column: usize,
    },
    /// A scene lists a stable ID twice, or one that an entity in the world
    /// already has.
    DuplicateId(u64),
    /// Writing a scene failed.
    SceneWrite(String),
}

/// The result of this crate's fallible functions.
pub type Result<T> = std::result::Result<T, Error>;

impl Error {
    pub(crate) fn reflect(message: impl Into<String>) -> Self {
        Self::Reflect(message.into())
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoSuchEntity(e) => write!(f, "entity {e:?} does not exist"),
            Self::HierarchyCycle => {
                f.write_str("the parent is the child or one of its descendants")
            }
            Self::Reflect(message) => f.write_str(message),
            Self::SceneParse {
                message,
                line,
                column,
            } => write!(f, "invalid scene at {line}:{column}: {message}"),
            Self::DuplicateId(id) => write!(f, "stable ID {id} is used twice"),
            Self::SceneWrite(message) => write!(f, "cannot write the scene: {message}"),
        }
    }
}

impl std::error::Error for Error {}

impl ser::Error for Error {
    fn custom<T: fmt::Display>(msg: T) -> Self {
        Self::Reflect(msg.to_string())
    }
}

impl de::Error for Error {
    fn custom<T: fmt::Display>(msg: T) -> Self {
        Self::Reflect(msg.to_string())
    }
}
