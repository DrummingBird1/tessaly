//! Vulkan 1.3 backend of the Tessaly RHI, built on `ash`.
//!
//! [`VulkanDevice`] implements [`tessaly_rhi::Device`]: resources live in
//! `gpu-allocator` memory, textures, samplers and storage buffers are bound
//! through one bindless descriptor set, frames in flight are paced with a
//! timeline semaphore, and barriers use synchronization2. Rendering uses
//! dynamic rendering, so there are no render-pass objects.
//!
//! The lower-level [`Context`] and [`Swapchain`] are public too, for tools and
//! examples that need raw Vulkan.
//!
//! Conventions shared with shaders: clip space is y-up with depth in `[0, 1]`,
//! front faces are counter-clockwise by default, and descriptor set 0 holds
//! the bindless arrays (see the crate's `bindless` module documentation).
//!
//! Games usually open the device through `tessaly::gpu::AnyDevice`, which
//! picks this backend or another one. Opening it directly:
//!
//! ```no_run
//! use tessaly_rhi::Device;
//! use tessaly_rhi_vulkan::{ContextDesc, VulkanDevice};
//!
//! let desc = ContextDesc {
//!     app_name: "my tool".to_owned(),
//!     ..ContextDesc::default()
//! };
//! let device = VulkanDevice::new_headless(&desc)?;
//! println!("rendering on {}", device.info().name);
//! # Ok::<(), tessaly_rhi::Error>(())
//! ```

mod bindless;
mod command;
mod context;
mod convert;
mod device;
mod error;
mod swapchain;
mod timing;
mod validation;

pub use ash;
pub use command::VulkanCommandList;
pub use context::{Context, ContextDesc, SurfaceTarget};
pub use device::{FRAMES_IN_FLIGHT, VulkanDevice};
pub use error::{Error, Result};
pub use swapchain::{AcquiredImage, Swapchain};
pub use validation::validation_error_count;
