//! The crate's error type.

use std::path::PathBuf;
use std::sync::Arc;

/// What went wrong while loading or decoding a sound.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub enum Error {
    /// A sound file could not be read.
    Read {
        /// The file, as the loader saw it.
        path: PathBuf,
        /// Why reading failed.
        source: Arc<std::io::Error>,
    },
    /// The bytes are not a sound this crate decodes (WAV or Ogg Vorbis), or
    /// they are damaged.
    Decode {
        /// The file the bytes came from, when there was one.
        path: Option<PathBuf>,
        /// What the decoder reported.
        message: String,
    },
}

/// The result of this crate's fallible functions.
pub type Result<T> = std::result::Result<T, Error>;

/// The old name of [`Error`].
#[deprecated(since = "0.2.0", note = "renamed to `tessaly_audio::Error`")]
pub type DecodeError = Error;

impl Error {
    pub(crate) fn decode(message: impl Into<String>) -> Self {
        Self::Decode {
            path: None,
            message: message.into(),
        }
    }

    /// The same error, naming the file it came from.
    pub(crate) fn in_file(self, file: PathBuf) -> Self {
        match self {
            Self::Decode {
                path: None,
                message,
            } => Self::Decode {
                path: Some(file),
                message,
            },
            other => other,
        }
    }
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Read { path, source } => write!(f, "cannot read {}: {source}", path.display()),
            Self::Decode {
                path: Some(path),
                message,
            } => write!(f, "{}: {message}", path.display()),
            Self::Decode {
                path: None,
                message,
            } => f.write_str(message),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Read { source, .. } => Some(source.as_ref()),
            Self::Decode { .. } => None,
        }
    }
}
