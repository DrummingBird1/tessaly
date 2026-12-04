//! Metal backend of the Tessaly RHI (RFC 0014).
//!
//! `MetalDevice` implements [`tessaly_rhi::Device`] on macOS and iOS with
//! Metal 3. Textures, samplers and storage buffers are bound through one
//! argument buffer (tier 2), laid out as `bindless.slang` declares it for
//! Metal; push constants are set with `setBytes`; frames in flight wait on
//! the command buffer each frame slot submitted last. Resources use Metal's
//! hazard tracking, so the RHI's barriers record nothing.
//!
//! Shaders are read as Metal Shading Language source from
//! [`ShaderModule::msl`](tessaly_rhi::ShaderModule::msl) and compiled when a
//! pipeline is created, so building the engine needs no Apple tools.
//!
//! On other systems the crate is empty, so workspaces build everywhere.
//!
//! ```no_run
//! # #[cfg(target_vendor = "apple")]
//! # fn main() -> tessaly_rhi::Result<()> {
//! use tessaly_rhi::Device;
//! use tessaly_rhi_metal::{DeviceDesc, MetalDevice};
//!
//! let device = MetalDevice::new_headless(&DeviceDesc::default())?;
//! println!("rendering on {}", device.info().name);
//! # Ok(())
//! # }
//! # #[cfg(not(target_vendor = "apple"))]
//! # fn main() {}
//! ```

#[cfg(target_vendor = "apple")]
mod command;
#[cfg(target_vendor = "apple")]
mod convert;
#[cfg(target_vendor = "apple")]
mod device;
#[cfg(any(target_vendor = "apple", test))]
mod msl;

#[cfg(target_vendor = "apple")]
pub use command::MetalCommandList;
#[cfg(target_vendor = "apple")]
pub use device::{DeviceDesc, FRAMES_IN_FLIGHT, MetalDevice, SurfaceTarget};
