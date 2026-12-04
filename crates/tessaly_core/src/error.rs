//! The crate's error type.

use std::path::PathBuf;

/// What went wrong in `tessaly_core`.
#[derive(Debug)]
#[non_exhaustive]
pub enum Error {
    /// A file watch could not be set up, or a path could not be watched.
    Watch {
        /// The path, when the failure concerned one.
        path: Option<PathBuf>,
        /// What the operating system reported.
        source: Box<dyn std::error::Error + Send + Sync>,
    },
}

/// The result of this crate's fallible functions.
pub type Result<T> = std::result::Result<T, Error>;

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Watch {
                path: Some(path),
                source,
            } => write!(f, "cannot watch {}: {source}", path.display()),
            Self::Watch { path: None, source } => write!(f, "cannot watch files: {source}"),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Watch { source, .. } => Some(source.as_ref()),
        }
    }
}
