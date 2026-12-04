//! Foundation types shared by every Tessaly crate. For now these are the
//! profiling hooks in [`profiling`] and, with the `hot-reload` feature, the
//! file watching in `watch`.

pub mod profiling;
#[cfg(feature = "hot-reload")]
pub mod watch;
