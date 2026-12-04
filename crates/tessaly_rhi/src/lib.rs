//! Render Hardware Interface: the backend-neutral GPU API that the renderer is
//! written against (see ADR 0004).
//!
//! The RHI is deliberately small and explicit:
//!
//! - **Handles, not objects.** Resources are referred to by small copyable
//!   [`Handle`]s. The backend owns the GPU objects and frees them once the GPU
//!   no longer uses them.
//! - **Bindless.** Every sampled texture, sampler and storage buffer has an
//!   index into global descriptor arrays ([`Device::texture_index`] and
//!   friends). Shaders receive those indices through push constants, so there
//!   are no descriptor sets to manage per draw.
//! - **Explicit states.** Each use of a resource has an [`Access`]. Callers (in
//!   practice the render graph in `tessaly_render`) record barriers between
//!   accesses; the backend translates them to pipeline stages, access masks
//!   and image layouts.
//! - **Frames in flight.** [`Device::begin_frame`] and [`Device::end_frame`]
//!   bracket the work of one frame. The backend keeps a fixed number of frames
//!   in flight and synchronizes them with the GPU.
//!
//! Backends implement [`Device`] and [`CommandList`]: `tessaly_rhi_vulkan`
//! (Vulkan 1.3) and `tessaly_rhi_d3d12` (Direct3D 12, on Windows).
//! `tessaly::gpu::AnyDevice` chooses one at run time.
//!
//! Code written against [`Device`] runs on every backend:
//!
//! ```
//! use tessaly_rhi::{Buffer, BufferDesc, BufferUsage, Device, MemoryLocation, Result};
//!
//! /// Copies vertex positions into a new GPU buffer.
//! fn upload_vertices<D: Device>(device: &mut D, positions: &[[f32; 3]]) -> Result<Buffer> {
//!     let bytes: Vec<u8> = positions.iter().flatten().flat_map(|v| v.to_le_bytes()).collect();
//!     let desc = BufferDesc {
//!         size: bytes.len() as u64,
//!         usage: BufferUsage::VERTEX | BufferUsage::TRANSFER_DST,
//!         memory: MemoryLocation::GpuOnly,
//!     };
//!     let buffer = device.create_buffer(&desc, "vertices")?;
//!     device.upload_buffer(buffer, 0, &bytes)?;
//!     Ok(buffer)
//! }
//! ```

mod access;
mod command;
mod desc;
mod device;
mod format;
mod handle;

pub use access::{Access, BufferBarrier, TextureBarrier};
pub use command::{
    ColorAttachment, CommandList, DepthAttachment, IndexFormat, LoadOp, RenderingDesc, StoreOp,
};
pub use desc::{
    AddressMode, BlendMode, BufferDesc, BufferUsage, ColorTarget, CompareOp, ComputePipelineDesc,
    CullMode, DepthState, Filter, FrontFace, GraphicsPipelineDesc, MemoryLocation,
    PrimitiveTopology, SamplerDesc, ShaderCode, ShaderModule, TextureDesc, TextureUsage,
    VertexAttribute, VertexBufferLayout, VertexFormat, VertexStepMode,
};
pub use device::{Device, DeviceInfo, Error, Frame, GpuTiming, Result};
pub use format::Format;
pub use handle::{Buffer, Handle, HandlePool, Pipeline, Sampler, Texture, markers};

/// Maximum size in bytes of the push constants that every pipeline accepts.
///
/// 128 bytes is the minimum that Vulkan guarantees on every device.
pub const PUSH_CONSTANT_SIZE: u32 = 128;
