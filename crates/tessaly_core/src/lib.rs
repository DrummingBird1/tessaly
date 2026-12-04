//! Foundation types shared by every Tessaly crate. For now these are the
//! profiling hooks in [`profiling`] and, with the `hot-reload` feature, the
//! file watching in `watch`. Fallible functions return the crate's
//! [`Error`].

mod error;
pub mod profiling;
#[cfg(feature = "hot-reload")]
pub mod watch;

pub use error::{Error, Result};
