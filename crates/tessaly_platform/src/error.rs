//! The crate's error type.

use std::path::PathBuf;

/// What went wrong in `tessaly_platform`.
#[derive(Debug)]
#[non_exhaustive]
pub enum Error {
    /// A file or folder could not be read or written.
    Io {
        /// The file or folder.
        path: PathBuf,
        /// What the operating system reported.
        source: std::io::Error,
    },
    /// A project manifest is not valid.
    Manifest {
        /// The manifest file, when it was read from one.
        path: Option<PathBuf>,
        /// What is wrong with it.
        source: Box<dyn std::error::Error + Send + Sync>,
    },
    /// A path inside a project is absolute, uses backslashes or leaves the
    /// project with `..`.
    InvalidPath {
        /// The path as it was given.
        path: String,
    },
    /// A project has no manifest and no scene to start with.
    NoScene {
        /// The project folder.
        dir: PathBuf,
    },
}

/// The result of this crate's fallible functions.
pub type Result<T> = std::result::Result<T, Error>;

impl Error {
    pub(crate) fn io(path: impl Into<PathBuf>, source: std::io::Error) -> Self {
        Self::Io {
            path: path.into(),
            source,
        }
    }

    pub(crate) fn manifest(message: impl Into<String>) -> Self {
        let message: String = message.into();
        Self::Manifest {
            path: None,
            source: message.into(),
        }
    }
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Io { path, source } => write!(f, "{}: {source}", path.display()),
            Self::Manifest {
                path: Some(path),
                source,
            } => write!(f, "invalid manifest {}: {source}", path.display()),
            Self::Manifest { path: None, source } => write!(f, "invalid manifest: {source}"),
            Self::InvalidPath { path } => write!(
                f,
                "invalid project path {path:?}: paths are relative to the project, with forward slashes"
            ),
            Self::NoScene { dir } => write!(
                f,
                "{} has no tessaly.toml and no .scene.ron file to start with",
                dir.display()
            ),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io { source, .. } => Some(source),
            Self::Manifest { source, .. } => Some(source.as_ref()),
            Self::InvalidPath { .. } | Self::NoScene { .. } => None,
        }
    }
}
