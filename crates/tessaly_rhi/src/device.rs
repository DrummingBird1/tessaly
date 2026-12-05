//! The device trait.

use crate::access::Access;
use crate::command::CommandList;
use crate::desc::{
    BufferDesc, ComputePipelineDesc, GraphicsPipelineDesc, SamplerDesc, TextureDesc,
};
use crate::handle::{Buffer, Pipeline, Sampler, Texture};

/// Errors returned by RHI backends.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// The backend's graphics API reported an error.
    #[error("{0}")]
    Backend(String),
    /// GPU memory could not be allocated.
    #[error("out of GPU memory: {0}")]
    OutOfMemory(String),
    /// The arguments describe something the device cannot do.
    #[error("invalid usage: {0}")]
    InvalidUsage(String),
    /// The GPU was lost (driver reset or hardware fault).
    #[error("the GPU device was lost")]
    DeviceLost,
}

/// Result type of the RHI.
pub type Result<T, E = Error> = std::result::Result<T, E>;

/// Facts about the device. Backends make it with [`DeviceInfo::new`].
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct DeviceInfo {
    /// Name of the GPU.
    pub name: String,
    /// Name of the backend, such as `"Vulkan"`.
    pub backend: &'static str,
    /// Number of frames the CPU may record ahead of the GPU.
    pub frames_in_flight: u32,
    /// Whether textures may use the BC formats (desktop GPUs).
    pub supports_bc: bool,
    /// Whether textures may use the ASTC LDR formats (mobile GPUs).
    pub supports_astc: bool,
}

/// How long the GPU spent in a named region of a frame: a pass of the render
/// graph, a region opened with
/// [`CommandList::begin_debug_label`](crate::CommandList::begin_debug_label),
/// or the whole frame (named `"frame"`, depth 0).
#[derive(Clone, Debug, PartialEq)]
pub struct GpuTiming {
    /// Name of the region.
    pub name: String,
    /// Nesting depth: 0 for the frame, 1 for regions directly inside it.
    pub depth: u32,
    /// Time from the start to the end of the region, in milliseconds.
    pub milliseconds: f64,
}

impl DeviceInfo {
    /// A device named `name` on `backend` that records `frames_in_flight`
    /// frames ahead, with no compressed texture formats.
    pub fn new(name: impl Into<String>, backend: &'static str, frames_in_flight: u32) -> Self {
        Self {
            name: name.into(),
            backend,
            frames_in_flight,
            supports_bc: false,
            supports_astc: false,
        }
    }

    /// Whether textures of `format` can be created and sampled.
    pub fn supports_format(&self, format: crate::Format) -> bool {
        use crate::Format;
        match format {
            Format::Bc1Unorm
            | Format::Bc1Srgb
            | Format::Bc3Unorm
            | Format::Bc3Srgb
            | Format::Bc4Unorm
            | Format::Bc5Unorm => self.supports_bc,
            Format::Astc4x4Unorm | Format::Astc4x4Srgb => self.supports_astc,
            _ => true,
        }
    }
}

/// A frame started by [`Device::begin_frame`].
#[derive(Clone, Copy, Debug)]
pub struct Frame {
    /// Increases by one every frame, starting at 0.
    pub number: u64,
    /// The window image to render to, or `None` for a device without a
    /// window. It starts in [`Access::Undefined`] and must be in
    /// [`Access::Present`] when the frame ends.
    pub backbuffer: Option<Texture>,
}

/// A GPU device: creates resources and runs frames.
///
/// Destroying a resource is deferred until the GPU finished every frame that
/// may use it, so it is safe to destroy a resource right after recording its
/// last use.
pub trait Device {
    /// The command list type of this backend.
    type CommandList<'a>: CommandList
    where
        Self: 'a;

    /// Facts about the device.
    fn info(&self) -> &DeviceInfo;

    /// GPU timings of the most recent frame the GPU has finished, in the
    /// order the regions began. That frame is usually
    /// [`frames_in_flight`](DeviceInfo::frames_in_flight) frames old. Empty
    /// before the first frame finishes and on GPUs without timestamps.
    fn gpu_timings(&self) -> &[GpuTiming];

    /// Creates a buffer. `label` names it in GPU debuggers.
    fn create_buffer(&mut self, desc: &BufferDesc, label: &str) -> Result<Buffer>;

    /// Creates a texture. `label` names it in GPU debuggers.
    fn create_texture(&mut self, desc: &TextureDesc, label: &str) -> Result<Texture>;

    /// Creates a sampler.
    fn create_sampler(&mut self, desc: &SamplerDesc) -> Result<Sampler>;

    /// Creates a graphics pipeline.
    fn create_graphics_pipeline(&mut self, desc: &GraphicsPipelineDesc<'_>) -> Result<Pipeline>;

    /// Creates a compute pipeline.
    fn create_compute_pipeline(&mut self, desc: &ComputePipelineDesc<'_>) -> Result<Pipeline>;

    /// Destroys a buffer once the GPU no longer uses it.
    fn destroy_buffer(&mut self, buffer: Buffer);

    /// Destroys a texture once the GPU no longer uses it.
    fn destroy_texture(&mut self, texture: Texture);

    /// Destroys a sampler once the GPU no longer uses it.
    fn destroy_sampler(&mut self, sampler: Sampler);

    /// Destroys a pipeline once the GPU no longer uses it.
    fn destroy_pipeline(&mut self, pipeline: Pipeline);

    /// The description a texture was created with.
    fn texture_desc(&self, texture: Texture) -> Option<TextureDesc>;

    /// Bindless index of a texture created with
    /// [`TextureUsage::SAMPLED`](crate::TextureUsage::SAMPLED).
    fn texture_index(&self, texture: Texture) -> u32;

    /// Bindless index of a sampler.
    fn sampler_index(&self, sampler: Sampler) -> u32;

    /// Bindless index of a buffer created with
    /// [`BufferUsage::STORAGE`](crate::BufferUsage::STORAGE).
    fn buffer_index(&self, buffer: Buffer) -> u32;

    /// Writes into a buffer created with
    /// [`MemoryLocation::CpuToGpu`](crate::MemoryLocation::CpuToGpu).
    ///
    /// The caller must make sure the GPU is not reading that range, for
    /// example by using one region per frame in flight.
    fn write_buffer(&mut self, buffer: Buffer, offset: u64, data: &[u8]) -> Result<()>;

    /// Uploads data into a GPU-only buffer and waits until the copy finished.
    /// The buffer needs [`BufferUsage::TRANSFER_DST`](crate::BufferUsage::TRANSFER_DST).
    ///
    /// Meant for loading. Streaming uploads arrive with the asset pipeline.
    fn upload_buffer(&mut self, buffer: Buffer, offset: u64, data: &[u8]) -> Result<()>;

    /// Uploads tightly packed pixels for every mip level (largest first) and
    /// waits until the copy finished. The texture needs
    /// [`TextureUsage::TRANSFER_DST`](crate::TextureUsage::TRANSFER_DST) and
    /// ends up in `final_access`.
    fn upload_texture(&mut self, texture: Texture, data: &[u8], final_access: Access)
    -> Result<()>;

    /// Reads mip level 0 of a texture back to the CPU, tightly packed, and
    /// waits for the result. `current` is the texture's access when no frame
    /// is being recorded; the texture is returned to it afterwards. The
    /// texture needs [`TextureUsage::TRANSFER_SRC`](crate::TextureUsage::TRANSFER_SRC).
    ///
    /// Meant for tests and screenshots: it stalls the GPU.
    fn read_texture(&mut self, texture: Texture, current: Access) -> Result<Vec<u8>>;

    /// Reads `size` bytes at `offset` of a buffer back to the CPU and waits
    /// for the result. `current` is the buffer's access, such as
    /// [`Access::ShaderWrite`] after a compute pass wrote it; the buffer is
    /// returned to it afterwards. The buffer needs
    /// [`BufferUsage::TRANSFER_SRC`](crate::BufferUsage::TRANSFER_SRC).
    ///
    /// Meant for tools and tests: it stalls the GPU.
    fn read_buffer(
        &mut self,
        buffer: Buffer,
        offset: u64,
        size: u64,
        current: Access,
    ) -> Result<Vec<u8>>;

    /// Records commands with `record`, submits them and waits until the GPU
    /// has run them. For one-off work such as GPU tools and load-time
    /// processing, like uploads it may be called while a frame is being
    /// recorded; the commands run before that frame. They record their own
    /// barriers.
    fn run_now(&mut self, record: &mut dyn FnMut(&mut dyn CommandList)) -> Result<()>;

    /// Starts a frame: waits until the GPU finished the frame that last used
    /// the same resources, frees deferred destructions and acquires the
    /// window image.
    ///
    /// Returns `None` when there is nothing to render to, for example while
    /// the window is minimized. Call [`end_frame`](Self::end_frame) only after
    /// a frame was started.
    fn begin_frame(&mut self) -> Result<Option<Frame>>;

    /// The command list of the current frame.
    fn command_list(&mut self) -> Self::CommandList<'_>;

    /// Submits the current frame and presents the window image.
    fn end_frame(&mut self) -> Result<()>;

    /// Tells the device the window's size in physical pixels changed.
    fn resize(&mut self, width: u32, height: u32);

    /// Waits until the GPU finished all submitted work.
    fn wait_idle(&mut self) -> Result<()>;
}
