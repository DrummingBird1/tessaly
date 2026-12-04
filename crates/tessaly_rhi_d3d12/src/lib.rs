//! Direct3D 12 backend of the Tessaly RHI (RFC 0013, ADR 0017).
//!
//! [`D3d12Device`] implements [`tessaly_rhi::Device`] on Windows: textures,
//! samplers and storage buffers are bound through unbounded descriptor
//! tables in one shader-visible heap per kind, push constants are 32 root
//! constants, frames in flight are paced with one fence, and barriers are
//! resource-state transitions. The device needs feature level 12_0, Shader
//! Model 6.6 and resource binding tier 3.
//!
//! Shaders are read as DXIL, one blob per entry point, from
//! [`ShaderModule::dxil`](tessaly_rhi::ShaderModule::dxil); vertex inputs
//! take their semantics from each vertex shader's input signature.
//!
//! On other systems the crate is empty, so workspaces build everywhere.

#[cfg(windows)]
mod command;
#[cfg(windows)]
mod convert;
#[cfg(windows)]
mod debug;
#[cfg(windows)]
mod device;
#[cfg(any(windows, test))]
mod dxil;
#[cfg(windows)]
mod timing;

#[cfg(windows)]
pub use command::D3d12CommandList;
#[cfg(windows)]
pub use debug::debug_error_count;
#[cfg(windows)]
pub use device::{D3d12Device, DeviceDesc, FRAMES_IN_FLIGHT, SurfaceTarget};
