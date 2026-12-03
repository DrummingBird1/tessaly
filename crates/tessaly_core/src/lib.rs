//! Foundation types shared by every Tessaly crate. For now this is the
//! profiling hooks in [`profiling`]; logging, handles and allocators follow
//! (see `docs/ROADMAP.md`).

pub mod profiling;
#[cfg(feature = "hot-reload")]
pub mod watch;
