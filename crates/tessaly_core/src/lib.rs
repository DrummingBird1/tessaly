//! Foundation types shared by every Tessaly crate. For now these are the
//! profiling hooks in [`profiling`] and, with the `hot-reload` feature, the
//! file watching in `watch`. Fallible functions return the crate's
//! [`Error`].
//!
//! ```
//! fn update_world() {
//!     // Shows up as a zone in Tracy when the `tracy` feature is on, and
//!     // compiles to nothing otherwise.
//!     tessaly_core::profile_scope!("update world");
//! }
//!
//! tessaly_core::profiling::start();
//! update_world();
//! tessaly_core::profiling::frame_mark();
//! ```

mod error;
pub mod profiling;
#[cfg(feature = "hot-reload")]
pub mod watch;

pub use error::{Error, Result};
