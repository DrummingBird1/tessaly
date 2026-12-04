//! Profiling hooks for the [Tracy](https://github.com/wolfpld/tracy)
//! profiler.
//!
//! Without the `tracy` feature every hook compiles to nothing. With it,
//! [`start`] starts a Tracy client that listens on localhost only and
//! records only while the Tracy viewer is connected, so a build with the
//! feature costs almost nothing until someone looks.
//!
//! ```
//! fn update() {
//!     tessaly_core::profile_scope!("update");
//!     // ...
//! }
//! tessaly_core::profiling::start();
//! update();
//! tessaly_core::profiling::frame_mark();
//! ```

/// Whether profiling support is compiled in (the `tracy` feature).
pub const ENABLED: bool = cfg!(feature = "tracy");

/// Starts the profiler. Call it once, early; later calls do nothing.
/// Without the `tracy` feature this does nothing.
pub fn start() {
    #[cfg(feature = "tracy")]
    {
        let _ = tracy_client::Client::start();
    }
}

/// Marks the end of a frame.
#[inline]
pub fn frame_mark() {
    #[cfg(feature = "tracy")]
    if let Some(client) = tracy_client::Client::running() {
        client.frame_mark();
    }
}

/// Records `value` on the plot called `name`, such as a GPU pass time.
pub fn plot(name: &str, value: f64) {
    #[cfg(feature = "tracy")]
    if let Some(client) = tracy_client::Client::running() {
        client.plot(plot_name(name), value);
    }
    #[cfg(not(feature = "tracy"))]
    let _ = (name, value);
}

/// Tracy needs plot names that live forever. Each distinct name is leaked
/// once, and plots use a small, fixed set of names.
#[cfg(feature = "tracy")]
fn plot_name(name: &str) -> tracy_client::PlotName {
    use std::collections::HashMap;
    use std::sync::{Mutex, OnceLock};

    static NAMES: OnceLock<Mutex<HashMap<String, tracy_client::PlotName>>> = OnceLock::new();
    let mut names = NAMES
        .get_or_init(Mutex::default)
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    *names
        .entry(name.to_owned())
        .or_insert_with(|| tracy_client::PlotName::new_leak(name.to_owned()))
}

/// A timed region on the calling thread; ends when dropped. Create it with
/// [`profile_scope!`](crate::profile_scope).
#[must_use = "the region ends when this is dropped"]
pub struct Scope {
    #[cfg(feature = "tracy")]
    _span: Option<tracy_client::Span>,
}

impl std::fmt::Debug for Scope {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Scope").finish_non_exhaustive()
    }
}

impl Scope {
    /// Opens a region named `name` at `file`:`line`.
    #[inline]
    pub fn new(name: &str, file: &str, line: u32) -> Self {
        #[cfg(feature = "tracy")]
        {
            Self {
                _span: tracy_client::Client::running()
                    .map(|client| client.span_alloc(Some(name), "", file, line, 0)),
            }
        }
        #[cfg(not(feature = "tracy"))]
        {
            let _ = (name, file, line);
            Self {}
        }
    }
}

/// Times the rest of the enclosing block as a region named by the argument.
#[macro_export]
macro_rules! profile_scope {
    ($name:expr) => {
        let _profile_scope = $crate::profiling::Scope::new($name, file!(), line!());
    };
}

#[cfg(test)]
mod tests {
    #[test]
    fn hooks_work_with_or_without_a_profiler() {
        super::start();
        {
            crate::profile_scope!("test");
            super::plot("test plot", 1.0);
            super::plot("test plot", 2.0);
        }
        super::frame_mark();
    }
}
