//! Vulkan 1.3 backend of the Tessaly RHI, built on `ash`.
//!
//! Status: early. This crate currently provides the bootstrap pieces that the
//! RHI will be built on: a [`Context`] (instance, validation layers, surface,
//! device and queue) and a [`Swapchain`]. The backend-neutral traits live in
//! `tessaly_rhi` and arrive in milestone M1 (see `docs/ROADMAP.md`). Until then
//! the API of this crate is unstable.

mod context;
mod error;
mod swapchain;
mod validation;

pub use ash;
pub use context::{Context, ContextDesc, SurfaceTarget};
pub use error::{Error, Result};
pub use swapchain::{AcquiredImage, Swapchain};
pub use validation::validation_error_count;
