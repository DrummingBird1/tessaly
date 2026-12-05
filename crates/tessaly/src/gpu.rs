//! Choosing a GPU backend at run time (RFC 0013).
//!
//! [`AnyDevice`] wraps every RHI backend built for the target and
//! implements [`Device`] by passing each call to the one it holds, so a
//! renderer written against [`Device`] runs on any of them:
//!
//! ```no_run
//! use tessaly::gpu::{AnyDevice, Backend, DeviceOptions};
//! use tessaly::rhi::Device;
//!
//! let mut device = AnyDevice::new_headless(Backend::from_env(), &DeviceOptions::default())?;
//! println!("{} on {}", device.info().name, device.info().backend);
//! # Ok::<(), tessaly::rhi::Error>(())
//! ```

use std::ops::Range;
use std::sync::Arc;

use raw_window_handle::{HasDisplayHandle, HasWindowHandle};
use tessaly_rhi::{
    Access, Buffer, BufferBarrier, BufferDesc, CommandList, ComputePipelineDesc, Device,
    DeviceInfo, Error, Frame, GpuTiming, GraphicsPipelineDesc, IndexFormat, Pipeline,
    RenderingDesc, Result, Sampler, SamplerDesc, Texture, TextureBarrier, TextureDesc,
};
#[cfg(windows)]
use tessaly_rhi_d3d12::{D3d12CommandList, D3d12Device};
#[cfg(target_vendor = "apple")]
use tessaly_rhi_metal::{MetalCommandList, MetalDevice};
use tessaly_rhi_vulkan::{VulkanCommandList, VulkanDevice};

/// A graphics API to render with.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Backend {
    /// The platform's default: Metal on macOS and iOS, Vulkan elsewhere.
    #[default]
    Auto,
    /// Vulkan 1.3, on Windows, Linux and Android.
    Vulkan,
    /// Direct3D 12, on Windows.
    D3d12,
    /// Metal 3, on macOS and iOS.
    Metal,
}

impl Backend {
    /// Parses a backend name: `auto`, `vulkan`, `d3d12` (also `dx12`) or
    /// `metal`.
    pub fn parse(name: &str) -> Option<Self> {
        match name.to_ascii_lowercase().as_str() {
            "auto" | "" => Some(Self::Auto),
            "vulkan" | "vk" => Some(Self::Vulkan),
            "d3d12" | "dx12" | "direct3d12" => Some(Self::D3d12),
            "metal" | "mtl" => Some(Self::Metal),
            _ => None,
        }
    }

    /// The backend named by the `TESSALY_BACKEND` environment variable, or
    /// [`Auto`](Self::Auto) when it is not set or not a backend name.
    pub fn from_env() -> Self {
        std::env::var("TESSALY_BACKEND")
            .ok()
            .and_then(|name| {
                let backend = Self::parse(&name);
                if backend.is_none() {
                    log::warn!("TESSALY_BACKEND={name} is not a backend; using the default");
                }
                backend
            })
            .unwrap_or_default()
    }

    /// The backend [`Auto`](Self::Auto) stands for on this platform.
    #[must_use]
    pub fn resolve(self) -> Self {
        match self {
            Self::Auto if cfg!(target_vendor = "apple") => Self::Metal,
            Self::Auto => Self::Vulkan,
            other => other,
        }
    }
}

/// Options shared by every backend.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct DeviceOptions {
    /// Application name reported to the driver, where the API has one.
    pub app_name: String,
    /// Turns on the API's validation (the Vulkan validation layers, the
    /// Direct3D 12 debug layer) when it is installed. Defaults to `true` in
    /// debug builds.
    pub validation: bool,
}

impl Default for DeviceOptions {
    fn default() -> Self {
        Self {
            app_name: "Tessaly".to_owned(),
            validation: cfg!(debug_assertions),
        }
    }
}

impl DeviceOptions {
    /// Options with the given application name.
    pub fn new(app_name: impl Into<String>) -> Self {
        Self {
            app_name: app_name.into(),
            ..Self::default()
        }
    }

    fn vulkan(&self) -> tessaly_rhi_vulkan::ContextDesc {
        let mut desc = tessaly_rhi_vulkan::ContextDesc::new(self.app_name.clone());
        desc.validation = self.validation;
        desc
    }

    #[cfg(target_vendor = "apple")]
    fn metal(&self) -> tessaly_rhi_metal::DeviceDesc {
        tessaly_rhi_metal::DeviceDesc::default()
    }

    #[cfg(windows)]
    fn d3d12(&self) -> tessaly_rhi_d3d12::DeviceDesc {
        let mut desc = tessaly_rhi_d3d12::DeviceDesc::default();
        desc.debug_layer = self.validation;
        desc
    }
}

/// Errors reported by the validation of every backend in this process: the
/// Vulkan validation layers and the Direct3D 12 debug layer. Examples and
/// tests fail when it grows.
pub fn validation_error_count() -> u32 {
    let count = tessaly_rhi_vulkan::validation_error_count();
    #[cfg(windows)]
    let count = count + tessaly_rhi_d3d12::debug_error_count();
    count
}

fn unavailable(backend: Backend) -> Error {
    Error::InvalidUsage(format!(
        "the {backend:?} backend is not available on this platform"
    ))
}

/// A device of any backend built for this platform.
///
/// Its variants hold the backends' own devices, which are unstable
/// (RFC 0015): use it through [`Device`].
#[derive(Debug)]
// One device lives for the whole application; boxing it would only add an
// indirection to every call.
#[allow(clippy::large_enum_variant)]
#[non_exhaustive]
pub enum AnyDevice {
    /// A Vulkan device.
    Vulkan(VulkanDevice),
    /// A Direct3D 12 device.
    #[cfg(windows)]
    D3d12(D3d12Device),
    /// A Metal device.
    #[cfg(target_vendor = "apple")]
    Metal(MetalDevice),
}

impl AnyDevice {
    /// Creates a device of `backend` that renders to `window`, whose size in
    /// physical pixels is `width` by `height`.
    pub fn new<W>(
        window: Arc<W>,
        width: u32,
        height: u32,
        backend: Backend,
        options: &DeviceOptions,
    ) -> Result<Self>
    where
        W: HasWindowHandle + HasDisplayHandle + Send + Sync + 'static,
    {
        match backend.resolve() {
            Backend::Vulkan => {
                VulkanDevice::new(window, width, height, &options.vulkan()).map(Self::Vulkan)
            }
            #[cfg(windows)]
            Backend::D3d12 => {
                D3d12Device::new(window, width, height, &options.d3d12()).map(Self::D3d12)
            }
            #[cfg(target_vendor = "apple")]
            Backend::Metal => {
                MetalDevice::new(window, width, height, &options.metal()).map(Self::Metal)
            }
            other => Err(unavailable(other)),
        }
    }

    /// Creates a device of `backend` without a window, for offscreen
    /// rendering and tests.
    pub fn new_headless(backend: Backend, options: &DeviceOptions) -> Result<Self> {
        match backend.resolve() {
            Backend::Vulkan => VulkanDevice::new_headless(&options.vulkan()).map(Self::Vulkan),
            #[cfg(windows)]
            Backend::D3d12 => D3d12Device::new_headless(&options.d3d12()).map(Self::D3d12),
            #[cfg(target_vendor = "apple")]
            Backend::Metal => MetalDevice::new_headless(&options.metal()).map(Self::Metal),
            other => Err(unavailable(other)),
        }
    }

    /// The backend of this device.
    pub fn backend(&self) -> Backend {
        match self {
            Self::Vulkan(_) => Backend::Vulkan,
            #[cfg(windows)]
            Self::D3d12(_) => Backend::D3d12,
            #[cfg(target_vendor = "apple")]
            Self::Metal(_) => Backend::Metal,
        }
    }
}

macro_rules! dispatch {
    ($value:expr, $inner:ident => $body:expr) => {
        match $value {
            AnyDevice::Vulkan($inner) => $body,
            #[cfg(windows)]
            AnyDevice::D3d12($inner) => $body,
            #[cfg(target_vendor = "apple")]
            AnyDevice::Metal($inner) => $body,
        }
    };
}

macro_rules! dispatch_list {
    ($value:expr, $inner:ident => $body:expr) => {
        match $value {
            AnyCommandList::Vulkan($inner) => $body,
            #[cfg(windows)]
            AnyCommandList::D3d12($inner) => $body,
            #[cfg(target_vendor = "apple")]
            AnyCommandList::Metal($inner) => $body,
        }
    };
}

/// The command list of an [`AnyDevice`].
#[derive(Debug)]
// A command list lives for one frame on the stack.
#[allow(clippy::large_enum_variant)]
#[non_exhaustive]
pub enum AnyCommandList<'a> {
    /// A Vulkan command list.
    Vulkan(VulkanCommandList<'a>),
    /// A Direct3D 12 command list.
    #[cfg(windows)]
    D3d12(D3d12CommandList<'a>),
    /// A Metal command list.
    #[cfg(target_vendor = "apple")]
    Metal(MetalCommandList<'a>),
}

impl Device for AnyDevice {
    type CommandList<'a> = AnyCommandList<'a>;

    fn info(&self) -> &DeviceInfo {
        dispatch!(self, d => d.info())
    }

    fn gpu_timings(&self) -> &[GpuTiming] {
        dispatch!(self, d => d.gpu_timings())
    }

    fn create_buffer(&mut self, desc: &BufferDesc, label: &str) -> Result<Buffer> {
        dispatch!(self, d => d.create_buffer(desc, label))
    }

    fn create_texture(&mut self, desc: &TextureDesc, label: &str) -> Result<Texture> {
        dispatch!(self, d => d.create_texture(desc, label))
    }

    fn create_sampler(&mut self, desc: &SamplerDesc) -> Result<Sampler> {
        dispatch!(self, d => d.create_sampler(desc))
    }

    fn create_graphics_pipeline(&mut self, desc: &GraphicsPipelineDesc<'_>) -> Result<Pipeline> {
        dispatch!(self, d => d.create_graphics_pipeline(desc))
    }

    fn create_compute_pipeline(&mut self, desc: &ComputePipelineDesc<'_>) -> Result<Pipeline> {
        dispatch!(self, d => d.create_compute_pipeline(desc))
    }

    fn destroy_buffer(&mut self, buffer: Buffer) {
        dispatch!(self, d => d.destroy_buffer(buffer));
    }

    fn destroy_texture(&mut self, texture: Texture) {
        dispatch!(self, d => d.destroy_texture(texture));
    }

    fn destroy_sampler(&mut self, sampler: Sampler) {
        dispatch!(self, d => d.destroy_sampler(sampler));
    }

    fn destroy_pipeline(&mut self, pipeline: Pipeline) {
        dispatch!(self, d => d.destroy_pipeline(pipeline));
    }

    fn texture_desc(&self, texture: Texture) -> Option<TextureDesc> {
        dispatch!(self, d => d.texture_desc(texture))
    }

    fn texture_index(&self, texture: Texture) -> u32 {
        dispatch!(self, d => d.texture_index(texture))
    }

    fn sampler_index(&self, sampler: Sampler) -> u32 {
        dispatch!(self, d => d.sampler_index(sampler))
    }

    fn buffer_index(&self, buffer: Buffer) -> u32 {
        dispatch!(self, d => d.buffer_index(buffer))
    }

    fn write_buffer(&mut self, buffer: Buffer, offset: u64, data: &[u8]) -> Result<()> {
        dispatch!(self, d => d.write_buffer(buffer, offset, data))
    }

    fn upload_buffer(&mut self, buffer: Buffer, offset: u64, data: &[u8]) -> Result<()> {
        dispatch!(self, d => d.upload_buffer(buffer, offset, data))
    }

    fn upload_texture(
        &mut self,
        texture: Texture,
        data: &[u8],
        final_access: Access,
    ) -> Result<()> {
        dispatch!(self, d => d.upload_texture(texture, data, final_access))
    }

    fn read_texture(&mut self, texture: Texture, current: Access) -> Result<Vec<u8>> {
        dispatch!(self, d => d.read_texture(texture, current))
    }

    fn read_buffer(
        &mut self,
        buffer: Buffer,
        offset: u64,
        size: u64,
        current: Access,
    ) -> Result<Vec<u8>> {
        dispatch!(self, d => d.read_buffer(buffer, offset, size, current))
    }

    fn run_now(&mut self, record: &mut dyn FnMut(&mut dyn CommandList)) -> Result<()> {
        dispatch!(self, d => d.run_now(record))
    }

    fn begin_frame(&mut self) -> Result<Option<Frame>> {
        dispatch!(self, d => d.begin_frame())
    }

    fn command_list(&mut self) -> AnyCommandList<'_> {
        match self {
            Self::Vulkan(d) => AnyCommandList::Vulkan(d.command_list()),
            #[cfg(windows)]
            Self::D3d12(d) => AnyCommandList::D3d12(d.command_list()),
            #[cfg(target_vendor = "apple")]
            Self::Metal(d) => AnyCommandList::Metal(d.command_list()),
        }
    }

    fn end_frame(&mut self) -> Result<()> {
        dispatch!(self, d => d.end_frame())
    }

    fn resize(&mut self, width: u32, height: u32) {
        dispatch!(self, d => d.resize(width, height));
    }

    fn wait_idle(&mut self) -> Result<()> {
        dispatch!(self, d => d.wait_idle())
    }
}

impl CommandList for AnyCommandList<'_> {
    fn barriers(&mut self, textures: &[TextureBarrier], buffers: &[BufferBarrier]) {
        dispatch_list!(self, c => c.barriers(textures, buffers));
    }

    fn begin_rendering(&mut self, desc: &RenderingDesc<'_>) {
        dispatch_list!(self, c => c.begin_rendering(desc));
    }

    fn end_rendering(&mut self) {
        dispatch_list!(self, c => c.end_rendering());
    }

    fn set_viewport(&mut self, x: u32, y: u32, width: u32, height: u32) {
        dispatch_list!(self, c => c.set_viewport(x, y, width, height));
    }

    fn set_scissor(&mut self, x: u32, y: u32, width: u32, height: u32) {
        dispatch_list!(self, c => c.set_scissor(x, y, width, height));
    }

    fn bind_pipeline(&mut self, pipeline: Pipeline) {
        dispatch_list!(self, c => c.bind_pipeline(pipeline));
    }

    fn bind_vertex_buffer(&mut self, slot: u32, buffer: Buffer, offset: u64) {
        dispatch_list!(self, c => c.bind_vertex_buffer(slot, buffer, offset));
    }

    fn bind_index_buffer(&mut self, buffer: Buffer, offset: u64, format: IndexFormat) {
        dispatch_list!(self, c => c.bind_index_buffer(buffer, offset, format));
    }

    fn push_constants(&mut self, data: &[u8]) {
        dispatch_list!(self, c => c.push_constants(data));
    }

    fn draw(&mut self, vertices: Range<u32>, instances: Range<u32>) {
        dispatch_list!(self, c => c.draw(vertices, instances));
    }

    fn draw_indexed(&mut self, indices: Range<u32>, base_vertex: i32, instances: Range<u32>) {
        dispatch_list!(self, c => c.draw_indexed(indices, base_vertex, instances));
    }

    fn dispatch(&mut self, x: u32, y: u32, z: u32) {
        dispatch_list!(self, c => c.dispatch(x, y, z));
    }

    fn copy_buffer(
        &mut self,
        src: Buffer,
        src_offset: u64,
        dst: Buffer,
        dst_offset: u64,
        size: u64,
    ) {
        dispatch_list!(self, c => c.copy_buffer(src, src_offset, dst, dst_offset, size));
    }

    fn copy_buffer_to_texture(&mut self, src: Buffer, src_offset: u64, dst: Texture, mip: u32) {
        dispatch_list!(self, c => c.copy_buffer_to_texture(src, src_offset, dst, mip));
    }

    fn copy_texture_to_buffer(&mut self, src: Texture, mip: u32, dst: Buffer, dst_offset: u64) {
        dispatch_list!(self, c => c.copy_texture_to_buffer(src, mip, dst, dst_offset));
    }

    fn begin_debug_label(&mut self, name: &str) {
        dispatch_list!(self, c => c.begin_debug_label(name));
    }

    fn end_debug_label(&mut self) {
        dispatch_list!(self, c => c.end_debug_label());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backend_names() {
        assert_eq!(Backend::parse("D3D12"), Some(Backend::D3d12));
        assert_eq!(Backend::parse("vulkan"), Some(Backend::Vulkan));
        assert_eq!(Backend::parse("Metal"), Some(Backend::Metal));
        assert_eq!(Backend::parse("metal-ish"), None);
        let expected = if cfg!(target_vendor = "apple") {
            Backend::Metal
        } else {
            Backend::Vulkan
        };
        assert_eq!(Backend::Auto.resolve(), expected);
    }
}
