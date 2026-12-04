//! Errors of the asset pipeline.

/// An asset could not be imported, cooked or loaded.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// The glTF file is invalid or could not be read.
    #[error("glTF: {0}")]
    Gltf(#[source] Box<dyn std::error::Error + Send + Sync>),
    /// Reading or writing a file failed.
    #[error("I/O: {0}")]
    Io(#[from] std::io::Error),
    /// The source uses a feature Tessaly does not support yet.
    #[error("unsupported: {0}")]
    Unsupported(String),
    /// Cooked data is truncated or corrupt.
    #[error("invalid cooked data: {0}")]
    InvalidCooked(String),
    /// Cooked data was written by a version of the cooker that wrote
    /// another format. Cooking the source again fixes it.
    #[error(
        "cooked data has format version {found}, this build reads version {expected}; cook the asset again"
    )]
    CookedVersion {
        /// The version in the file.
        found: u32,
        /// The version this build reads and writes.
        expected: u32,
    },
}

/// Result of asset operations.
pub type Result<T> = std::result::Result<T, Error>;

/// The old name of [`Error`].
#[deprecated(since = "0.2.0", note = "renamed to `tessaly_assets::Error`")]
pub type AssetError = Error;

impl Error {
    pub(crate) fn gltf(error: gltf::Error) -> Self {
        Self::Gltf(Box::new(error))
    }
}
