//! The crate's error type.

use std::path::PathBuf;
use std::sync::Arc;

/// What went wrong while setting up the script host or compiling or
/// starting a script.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub enum Error {
    /// The WebAssembly engine could not be set up.
    Engine(String),
    /// A script file could not be read.
    Read {
        /// The file, as the host saw it.
        path: PathBuf,
        /// Why reading failed.
        source: Arc<std::io::Error>,
    },
    /// A script is not a valid component for the script interface, or it
    /// failed while starting.
    Compile {
        /// The script, relative to the project.
        path: PathBuf,
        /// What the engine reported.
        message: String,
    },
}

/// The result of this crate's fallible functions.
pub type Result<T> = std::result::Result<T, Error>;

/// The old name of [`Error`].
#[deprecated(since = "0.2.0", note = "renamed to `tessaly_script::Error`")]
pub type ScriptError = Error;

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Engine(message) => write!(f, "cannot set up the script engine: {message}"),
            Self::Read { path, source } => write!(f, "cannot read {}: {source}", path.display()),
            Self::Compile { path, message } => write!(f, "{}: {message}", path.display()),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Read { source, .. } => Some(source.as_ref()),
            Self::Engine(_) | Self::Compile { .. } => None,
        }
    }
}

impl From<wasmtime::Error> for Error {
    fn from(error: wasmtime::Error) -> Self {
        Self::Engine(format!("{error:#}"))
    }
}
