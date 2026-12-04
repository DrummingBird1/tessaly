//! Shader pipeline: Slang compilation to SPIR-V and DXIL, reflection and
//! caching (see ADR 0013 and ADR 0017).
//!
//! Tessaly's shaders are written in [Slang](https://shader-slang.org). This
//! crate drives the `slangc` compiler, which is a native tool dependency:
//! shipped games contain only compiled shaders.
//!
//! - [`Compiler`] finds `slangc` and compiles one source file into one
//!   SPIR-V module that contains every entry point of the file, together
//!   with [`Reflection`] data and the list of files the source included,
//!   and each entry point into DXIL for Direct3D 12.
//! - [`ShaderCache`] stores compiled modules on disk, keyed by the compiler
//!   version, the options and the contents of the source and its includes.
//! - [`manifest`] keeps checked-in SPIR-V and DXIL in sync with their sources; the
//!   `tessaly-shaderc` tool writes it and tests check it without `slangc`.
//! - With the `hot-reload` feature, `ShaderReloader` recompiles shaders
//!   whose sources change while an application runs.
//!
//! The MSL target follows with the Metal backend (RFC 0014).
//!
//! ```no_run
//! use std::path::Path;
//! use tessaly_shader::{CompileOptions, Compiler};
//!
//! let compiler = Compiler::find()?;
//! let shader = compiler.compile(Path::new("shaders/triangle.slang"), &CompileOptions::default())?;
//! println!("{} bytes of SPIR-V", shader.code.len());
//! # Ok::<(), tessaly_shader::Error>(())
//! ```

mod cache;
mod compiler;
mod hash;
pub mod manifest;
mod reflection;
#[cfg(feature = "hot-reload")]
mod reload;

pub use cache::ShaderCache;
pub use compiler::{CompileOptions, CompiledShader, Compiler};
pub use hash::content_hash;
pub use reflection::{Binding, EntryPoint, Reflection, Stage};
#[cfg(feature = "hot-reload")]
pub use reload::{ReloadedShader, ShaderReloader};

use std::path::PathBuf;

/// Errors of the shader pipeline.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// `slangc` was not found.
    #[error(
        "the Slang compiler (slangc) was not found; install the Vulkan SDK or set TESSALY_SLANGC \
         to the path of slangc"
    )]
    CompilerNotFound,
    /// Reading or writing a file failed.
    #[error("{path}: {source}")]
    Io {
        /// The file.
        path: PathBuf,
        /// The underlying error.
        source: std::io::Error,
    },
    /// `slangc` reported errors.
    #[error("compiling {source_file} failed:\n{log}")]
    Compile {
        /// The source file.
        source_file: PathBuf,
        /// The compiler output.
        log: String,
    },
    /// The reflection data could not be read.
    #[error("invalid reflection data: {0}")]
    Reflection(String),
    /// Shader files could not be watched for changes.
    #[error(transparent)]
    Watch(#[from] tessaly_core::Error),
}

/// Result type of the shader pipeline.
pub type Result<T, E = Error> = std::result::Result<T, E>;

pub(crate) fn io_error(path: impl Into<PathBuf>) -> impl FnOnce(std::io::Error) -> Error {
    let path = path.into();
    move |source| Error::Io { path, source }
}
