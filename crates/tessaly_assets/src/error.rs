//! Errors of the asset pipeline.

/// An asset could not be imported, cooked or loaded.
#[derive(Debug, thiserror::Error)]
pub enum AssetError {
    /// The glTF file is invalid or could not be read.
    #[error("glTF: {0}")]
    Gltf(#[from] gltf::Error),
    /// Reading or writing a file failed.
    #[error("I/O: {0}")]
    Io(#[from] std::io::Error),
    /// The source uses a feature Tessaly does not support yet.
    #[error("unsupported: {0}")]
    Unsupported(String),
    /// Cooked data is truncated, corrupt or from another format version.
    #[error("invalid cooked data: {0}")]
    InvalidCooked(String),
}

/// Result of asset operations.
pub type Result<T> = std::result::Result<T, AssetError>;
