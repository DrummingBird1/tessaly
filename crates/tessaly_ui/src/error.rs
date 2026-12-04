//! The crate's error type.

/// What went wrong in `tessaly_ui`.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub enum Error {
    /// The bytes are not a TrueType or OpenType font, or the font is damaged.
    Font(String),
}

/// The result of this crate's fallible functions.
pub type Result<T> = std::result::Result<T, Error>;

/// The old name of [`Error`].
#[deprecated(since = "0.2.0", note = "replaced by `tessaly_ui::Error`")]
pub type FontError = Error;

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Font(message) => write!(f, "cannot load the font: {message}"),
        }
    }
}

impl std::error::Error for Error {}
