//! The Metal device.

use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::ptr::NonNull;
use std::sync::Arc;

use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2_core_foundation::CGSize;
use objc2_foundation::NSString;
use objc2_metal::*;
use objc2_quartz_core::{CAMetalDrawable, CAMetalLayer};
use raw_window_handle::{HasDisplayHandle, HasWindowHandle, RawWindowHandle};
use raw_window_metal::Layer;
use tessaly_rhi::{
    Access, Buffer, BufferDesc, BufferUsage, ComputePipelineDesc, DeviceInfo, Error as RhiError,
    Format, Frame, GpuTiming, GraphicsPipelineDesc, HandlePool, MemoryLocation, Pipeline, Result,
    Sampler, SamplerDesc, ShaderCode, Texture, TextureDesc, TextureUsage, markers,
};

use crate::command::MetalCommandList;
use crate::{convert, msl};

/// Number of frames the CPU may record ahead of the GPU.
pub const FRAMES_IN_FLIGHT: u32 = 2;

/// Sizes of the bindless arrays, as `bindless.slang` declares them for
/// Metal. The argument buffer holds the four arrays one after another, eight
/// bytes per element: a resource ID for textures and samplers, a GPU address
/// for buffers.
pub(crate) const MAX_TEXTURES: u32 = 16 * 1024;
pub(crate) const MAX_SAMPLERS: u32 = 1024;
pub(crate) const MAX_BUFFERS: u32 = 16 * 1024;
const SAMPLERS_OFFSET: usize = MAX_TEXTURES as usize * 8;
const BUFFERS_OFFSET: usize = SAMPLERS_OFFSET + MAX_SAMPLERS as usize * 8;
const RW_BUFFERS_OFFSET: usize = BUFFERS_OFFSET + MAX_BUFFERS as usize * 8;
const BINDLESS_SIZE: usize = RW_BUFFERS_OFFSET + MAX_BUFFERS as usize * 8;

/// Buffer index of the argument buffer in every shader stage.
pub(crate) const BINDLESS_INDEX: usize = 0;
/// Vertex buffer slot 0 is Metal buffer index 16, clear of the argument
/// buffer and the push constants.
pub(crate) const VERTEX_BUFFER_BASE: usize = 16;

pub(crate) type MtlDevice = ProtocolObject<dyn MTLDevice>;
pub(crate) type MtlBuffer = ProtocolObject<dyn MTLBuffer>;
pub(crate) type MtlTexture = ProtocolObject<dyn MTLTexture>;
pub(crate) type MtlCommandBuffer = ProtocolObject<dyn MTLCommandBuffer>;
pub(crate) type MtlResource = ProtocolObject<dyn MTLResource>;

/// A window the device can present to.
pub trait SurfaceTarget: HasDisplayHandle + HasWindowHandle + Send + Sync {}

impl<T: HasDisplayHandle + HasWindowHandle + Send + Sync> SurfaceTarget for T {}

/// Options for creating a [`MetalDevice`].
#[derive(Clone, Debug, Default)]
pub struct DeviceDesc {}

pub(crate) struct BufferEntry {
    pub buffer: Retained<MtlBuffer>,
    pub desc: BufferDesc,
}

pub(crate) struct TextureEntry {
    pub texture: Retained<MtlTexture>,
    pub desc: TextureDesc,
}

struct SamplerEntry {
    _sampler: Retained<ProtocolObject<dyn MTLSamplerState>>,
}

pub(crate) enum PipelineEntry {
    Graphics {
        state: Retained<ProtocolObject<dyn MTLRenderPipelineState>>,
        depth: Retained<ProtocolObject<dyn MTLDepthStencilState>>,
        primitive: MTLPrimitiveType,
        cull: MTLCullMode,
        winding: MTLWinding,
        /// Buffer index of the push constants in the vertex and fragment
        /// functions.
        push: [Option<usize>; 2],
    },
    Compute {
        state: Retained<ProtocolObject<dyn MTLComputePipelineState>>,
        threads: MTLSize,
        push: Option<usize>,
    },
}

enum Garbage {
    Buffer(Buffer),
    Texture(Texture),
    Sampler(Sampler),
    Pipeline(Pipeline),
}

struct Recording {
    command_buffer: Retained<MtlCommandBuffer>,
    drawable: Option<Retained<ProtocolObject<dyn CAMetalDrawable>>>,
    backbuffer: Option<Texture>,
    slot: usize,
}

/// A Metal device that implements [`tessaly_rhi::Device`].
pub struct MetalDevice {
    info: DeviceInfo,
    pub(crate) device: Retained<MtlDevice>,
    queue: Retained<ProtocolObject<dyn MTLCommandQueue>>,
    pub(crate) bindless: Retained<MtlBuffer>,
    pub(crate) buffers: HandlePool<markers::Buffer, BufferEntry>,
    pub(crate) textures: HandlePool<markers::Texture, TextureEntry>,
    samplers: HandlePool<markers::Sampler, SamplerEntry>,
    pub(crate) pipelines: HandlePool<markers::Pipeline, PipelineEntry>,
    libraries: HashMap<u64, Retained<ProtocolObject<dyn MTLLibrary>>>,
    /// The depth state of pipelines without depth.
    no_depth: Retained<ProtocolObject<dyn MTLDepthStencilState>>,
    /// Every resource that shaders reach through the argument buffer; each
    /// encoder makes them resident.
    resident: Vec<NonNull<MtlResource>>,
    resident_dirty: bool,
    layer: Option<Layer>,
    window_extent: (u32, u32),
    /// The command buffer each frame slot submitted last.
    frames: Vec<Option<Retained<MtlCommandBuffer>>>,
    frame_number: u64,
    completed_frames: u64,
    recording: Option<Recording>,
    garbage: Vec<(u64, Garbage)>,
    _window: Option<Arc<dyn SurfaceTarget>>,
}

impl std::fmt::Debug for MetalDevice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MetalDevice")
            .field("info", &self.info)
            .field("buffers", &self.buffers.len())
            .field("textures", &self.textures.len())
            .finish_non_exhaustive()
    }
}

fn ns(text: &str) -> Retained<NSString> {
    NSString::from_str(text)
}

fn backend(message: impl std::fmt::Display) -> RhiError {
    RhiError::Backend(message.to_string())
}

/// Turns a finished command buffer's error into an RHI error.
pub(crate) fn check(command_buffer: &MtlCommandBuffer) -> Result<()> {
    if command_buffer.status() == MTLCommandBufferStatus::Error {
        let message = command_buffer
            .error()
            .map(|error| error.localizedDescription().to_string())
            .unwrap_or_default();
        log::error!("[metal] command buffer failed: {message}");
        return Err(RhiError::Backend(format!(
            "command buffer failed: {message}"
        )));
    }
    Ok(())
}

fn hash_source(source: &str) -> u64 {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    source.hash(&mut hasher);
    hasher.finish()
}

impl MetalDevice {
    /// Creates a device that renders to `window`, whose size in physical
    /// pixels is `width` by `height`.
    pub fn new(
        window: Arc<dyn SurfaceTarget>,
        width: u32,
        height: u32,
        desc: &DeviceDesc,
    ) -> Result<Self> {
        let handle = window.window_handle().map_err(backend)?.as_raw();
        // SAFETY: The view pointers come from a live window, which the
        // device keeps alive for as long as it uses the layer.
        let layer = unsafe {
            match handle {
                RawWindowHandle::AppKit(handle) => Layer::from_ns_view(handle.ns_view),
                RawWindowHandle::UiKit(handle) => Layer::from_ui_view(handle.ui_view),
                other => {
                    return Err(RhiError::InvalidUsage(format!(
                        "Metal needs an AppKit or UIKit window, not {other:?}"
                    )));
                }
            }
        };
        let mut device = Self::create(desc, Some(window))?;
        {
            let ca_layer = layer_ref(&layer);
            ca_layer.setDevice(Some(&device.device));
            ca_layer.setPixelFormat(MTLPixelFormat::BGRA8Unorm_sRGB);
            // Screenshots copy from the window image.
            ca_layer.setFramebufferOnly(false);
            ca_layer.setDrawableSize(CGSize::new(f64::from(width), f64::from(height)));
        }
        device.layer = Some(layer);
        device.window_extent = (width, height);
        Ok(device)
    }

    /// Creates a device without a window, for offscreen rendering and tests.
    /// Its frames have no backbuffer.
    pub fn new_headless(desc: &DeviceDesc) -> Result<Self> {
        Self::create(desc, None)
    }

    fn create(_desc: &DeviceDesc, window: Option<Arc<dyn SurfaceTarget>>) -> Result<Self> {
        let device = MTLCreateSystemDefaultDevice()
            .ok_or_else(|| backend("this system has no Metal device"))?;
        let name = device.name().to_string();
        let tier2 = device.argumentBuffersSupport() == MTLArgumentBuffersTier::Tier2;
        if !device.supportsFamily(MTLGPUFamily::Metal3) || !tier2 {
            return Err(backend(format!(
                "{name} lacks Metal 3 or argument buffers tier 2, which Tessaly needs"
            )));
        }
        log::info!("Metal device: {name}");
        let queue = device
            .newCommandQueue()
            .ok_or_else(|| backend("could not create a command queue"))?;
        let bindless = device
            .newBufferWithLength_options(BINDLESS_SIZE, MTLResourceOptions::StorageModeShared)
            .ok_or_else(|| RhiError::OutOfMemory("argument buffer".to_owned()))?;
        bindless.setLabel(Some(&ns("bindless arguments")));
        let depth_desc = MTLDepthStencilDescriptor::new();
        let no_depth = device
            .newDepthStencilStateWithDescriptor(&depth_desc)
            .ok_or_else(|| backend("could not create a depth state"))?;
        let supports_bc = device.supportsBCTextureCompression();
        let supports_astc = device.supportsFamily(MTLGPUFamily::Apple2);
        Ok(Self {
            info: DeviceInfo {
                name,
                backend: "Metal",
                frames_in_flight: FRAMES_IN_FLIGHT,
                supports_bc,
                supports_astc,
            },
            device,
            queue,
            bindless,
            buffers: HandlePool::new(),
            textures: HandlePool::new(),
            samplers: HandlePool::new(),
            pipelines: HandlePool::new(),
            libraries: HashMap::new(),
            no_depth,
            resident: Vec::new(),
            resident_dirty: false,
            layer: None,
            window_extent: (0, 0),
            frames: (0..FRAMES_IN_FLIGHT).map(|_| None).collect(),
            frame_number: 0,
            completed_frames: 0,
            recording: None,
            garbage: Vec::new(),
            _window: window,
        })
    }

    /// The underlying Metal device.
    pub fn raw(&self) -> &ProtocolObject<dyn MTLDevice> {
        &self.device
    }

    pub(crate) fn new_command_buffer(&self) -> Result<Retained<MtlCommandBuffer>> {
        self.queue
            .commandBuffer()
            .ok_or_else(|| backend("could not create a command buffer"))
    }

    /// The resources that encoders make resident, rebuilt after resources
    /// were created or destroyed.
    pub(crate) fn resident(&mut self) -> &[NonNull<MtlResource>] {
        if self.resident_dirty {
            self.resident.clear();
            for (_, entry) in self.textures.iter() {
                if entry
                    .desc
                    .usage
                    .intersects(TextureUsage::SAMPLED | TextureUsage::STORAGE)
                {
                    let resource: &MtlResource = ProtocolObject::from_ref(&*entry.texture);
                    self.resident.push(NonNull::from(resource));
                }
            }
            for (_, entry) in self.buffers.iter() {
                if entry.desc.usage.contains(BufferUsage::STORAGE) {
                    let resource: &MtlResource = ProtocolObject::from_ref(&*entry.buffer);
                    self.resident.push(NonNull::from(resource));
                }
            }
            self.resident_dirty = false;
        }
        &self.resident
    }

    fn write_bindless(&mut self, offset: usize, value: u64) {
        let contents = self.bindless.contents().cast::<u8>();
        // SAFETY: Every offset the device writes lies inside the argument
        // buffer, and the GPU reads only slots of live resources, which are
        // never rewritten while in use.
        unsafe {
            contents.add(offset).cast::<u64>().write_unaligned(value);
        }
    }

    fn defer(&mut self, garbage: Garbage) {
        self.garbage.push((self.frame_number, garbage));
    }

    fn retire_garbage(&mut self) {
        let completed = self.completed_frames;
        let (done, kept): (Vec<_>, Vec<_>) = std::mem::take(&mut self.garbage)
            .into_iter()
            .partition(|(frame, _)| *frame < completed);
        self.garbage = kept;
        for (_, garbage) in done {
            match garbage {
                Garbage::Buffer(buffer) => {
                    self.buffers.remove(buffer);
                }
                Garbage::Texture(texture) => {
                    self.textures.remove(texture);
                }
                Garbage::Sampler(sampler) => {
                    self.samplers.remove(sampler);
                }
                Garbage::Pipeline(pipeline) => {
                    self.pipelines.remove(pipeline);
                }
            }
            self.resident_dirty = true;
        }
    }

    pub(crate) fn texture_entry(&self, texture: Texture) -> &TextureEntry {
        self.textures
            .get(texture)
            .unwrap_or_else(|| panic!("unknown texture {texture:?}"))
    }

    pub(crate) fn buffer_entry(&self, buffer: Buffer) -> &BufferEntry {
        self.buffers
            .get(buffer)
            .unwrap_or_else(|| panic!("unknown buffer {buffer:?}"))
    }

    /// Records commands with `record`, submits them and waits for them.
    fn immediate(&mut self, record: impl FnOnce(&mut MetalCommandList<'_>)) -> Result<()> {
        let command_buffer = self.new_command_buffer()?;
        {
            let mut cmd = MetalCommandList::new(self, command_buffer.clone());
            record(&mut cmd);
        }
        command_buffer.commit();
        command_buffer.waitUntilCompleted();
        check(&command_buffer)
    }

    fn wait_for_gpu(&mut self) -> Result<()> {
        let mut result = Ok(());
        for command_buffer in self.frames.iter().flatten() {
            command_buffer.waitUntilCompleted();
            if let Err(err) = check(command_buffer) {
                result = Err(err);
            }
        }
        self.completed_frames = self.frame_number;
        result
    }

    /// The library compiled from `source`, compiled now if it is new.
    fn library(
        &mut self,
        source: &str,
        label: &str,
    ) -> Result<Retained<ProtocolObject<dyn MTLLibrary>>> {
        let key = hash_source(source);
        if let Some(library) = self.libraries.get(&key) {
            return Ok(library.clone());
        }
        let options = MTLCompileOptions::new();
        options.setLanguageVersion(MTLLanguageVersion::Version3_0);
        // Match the other backends, which do not reorder floating-point math.
        #[expect(deprecated, reason = "setMathMode needs macOS 15 and iOS 18")]
        options.setFastMathEnabled(false);
        let library = self
            .device
            .newLibraryWithSource_options_error(&ns(source), Some(&options))
            .map_err(|err| {
                RhiError::InvalidUsage(format!(
                    "`{label}`: the Metal shader did not compile: {}",
                    err.localizedDescription()
                ))
            })?;
        self.libraries.insert(key, library.clone());
        Ok(library)
    }

    fn function(
        &mut self,
        code: &ShaderCode<'_>,
        label: &str,
    ) -> Result<Retained<ProtocolObject<dyn MTLFunction>>> {
        if code.module.msl.is_empty() {
            return Err(RhiError::InvalidUsage(format!(
                "`{label}` has no Metal shader; rebuild the shaders with tessaly-shaderc"
            )));
        }
        let library = self.library(code.module.msl, label)?;
        library
            .newFunctionWithName(&ns(code.entry_point))
            .ok_or_else(|| {
                RhiError::InvalidUsage(format!(
                    "`{label}`: the Metal shader has no entry point `{}`",
                    code.entry_point
                ))
            })
    }

    fn create_raw_buffer(&mut self, desc: &BufferDesc, label: &str) -> Result<BufferEntry> {
        let storage = match desc.memory {
            MemoryLocation::GpuOnly => MTLResourceOptions::StorageModePrivate,
            MemoryLocation::CpuToGpu => {
                MTLResourceOptions::StorageModeShared
                    | MTLResourceOptions::CPUCacheModeWriteCombined
            }
            MemoryLocation::GpuToCpu => MTLResourceOptions::StorageModeShared,
        };
        let buffer = self
            .device
            .newBufferWithLength_options(desc.size.max(4) as usize, storage)
            .ok_or_else(|| RhiError::OutOfMemory(format!("buffer `{label}`")))?;
        buffer.setLabel(Some(&ns(label)));
        Ok(BufferEntry {
            buffer,
            desc: *desc,
        })
    }

    fn insert_buffer(&mut self, entry: BufferEntry) -> Buffer {
        self.resident_dirty |= entry.desc.usage.contains(BufferUsage::STORAGE);
        self.buffers.insert(entry)
    }

    fn remove_buffer(&mut self, buffer: Buffer) {
        self.buffers.remove(buffer);
        self.resident_dirty = true;
    }

    fn insert_texture(&mut self, entry: TextureEntry) -> Texture {
        self.resident_dirty |= entry
            .desc
            .usage
            .intersects(TextureUsage::SAMPLED | TextureUsage::STORAGE);
        self.textures.insert(entry)
    }

    fn layer(&self) -> Option<&CAMetalLayer> {
        self.layer.as_ref().map(layer_ref)
    }

    /// A staging buffer holding `data`, for one copy.
    fn staging(&mut self, data: &[u8], label: &str) -> Result<Buffer> {
        let staging = tessaly_rhi::Device::create_buffer(
            self,
            &BufferDesc {
                size: data.len() as u64,
                usage: BufferUsage::TRANSFER_SRC,
                memory: MemoryLocation::CpuToGpu,
            },
            label,
        )?;
        tessaly_rhi::Device::write_buffer(self, staging, 0, data)?;
        Ok(staging)
    }
}

fn layer_ref(layer: &Layer) -> &CAMetalLayer {
    // SAFETY: `Layer` holds a retained `CAMetalLayer` for as long as it
    // lives, and the reference does not outlive it.
    unsafe { layer.as_ptr().cast::<CAMetalLayer>().as_ref() }
}

/// Bytes per row of a tightly packed mip level.
pub(crate) fn row_bytes(format: Format, width: u32) -> usize {
    let (block_width, _) = format.block_extent();
    width.div_ceil(block_width) as usize * format.bytes_per_block() as usize
}

impl tessaly_rhi::Device for MetalDevice {
    type CommandList<'a> = MetalCommandList<'a>;

    fn info(&self) -> &DeviceInfo {
        &self.info
    }

    fn gpu_timings(&self) -> &[GpuTiming] {
        &[]
    }

    fn create_buffer(&mut self, desc: &BufferDesc, label: &str) -> Result<Buffer> {
        let index = self.buffers.next_index();
        let storage = desc.usage.contains(BufferUsage::STORAGE);
        if storage && index >= MAX_BUFFERS {
            return Err(RhiError::InvalidUsage(format!(
                "more than {MAX_BUFFERS} storage buffers"
            )));
        }
        let entry = self.create_raw_buffer(desc, label)?;
        if storage {
            let address = entry.buffer.gpuAddress();
            let slot = index as usize * 8;
            self.write_bindless(BUFFERS_OFFSET + slot, address);
            self.write_bindless(RW_BUFFERS_OFFSET + slot, address);
        }
        Ok(self.insert_buffer(entry))
    }

    fn create_texture(&mut self, desc: &TextureDesc, label: &str) -> Result<Texture> {
        let index = self.textures.next_index();
        if index >= MAX_TEXTURES {
            return Err(RhiError::InvalidUsage(format!(
                "more than {MAX_TEXTURES} textures"
            )));
        }
        let descriptor = MTLTextureDescriptor::new();
        descriptor.setTextureType(MTLTextureType::Type2D);
        descriptor.setPixelFormat(convert::pixel_format(desc.format)?);
        let mut usage = MTLTextureUsage::empty();
        if desc.usage.contains(TextureUsage::SAMPLED) {
            usage |= MTLTextureUsage::ShaderRead;
        }
        if desc.usage.contains(TextureUsage::STORAGE) {
            usage |= MTLTextureUsage::ShaderRead | MTLTextureUsage::ShaderWrite;
        }
        if desc
            .usage
            .intersects(TextureUsage::COLOR_ATTACHMENT | TextureUsage::DEPTH_ATTACHMENT)
        {
            usage |= MTLTextureUsage::RenderTarget;
        }
        // SAFETY: The sizes and mip count are those the RHI validated for
        // every backend; Metal checks them against the device's limits.
        unsafe {
            descriptor.setWidth(desc.width as usize);
            descriptor.setHeight(desc.height as usize);
            descriptor.setMipmapLevelCount(desc.mip_levels as usize);
        }
        descriptor.setUsage(usage);
        descriptor.setStorageMode(MTLStorageMode::Private);
        let texture = self
            .device
            .newTextureWithDescriptor(&descriptor)
            .ok_or_else(|| RhiError::OutOfMemory(format!("texture `{label}`")))?;
        texture.setLabel(Some(&ns(label)));
        if desc.usage.contains(TextureUsage::SAMPLED) {
            let id = texture.gpuResourceID();
            self.write_bindless(index as usize * 8, resource_id(id));
        }
        Ok(self.insert_texture(TextureEntry {
            texture,
            desc: *desc,
        }))
    }

    fn create_sampler(&mut self, desc: &SamplerDesc) -> Result<Sampler> {
        let index = self.samplers.next_index();
        if index >= MAX_SAMPLERS {
            return Err(RhiError::InvalidUsage(format!(
                "more than {MAX_SAMPLERS} samplers"
            )));
        }
        let descriptor = MTLSamplerDescriptor::new();
        descriptor.setMinFilter(convert::min_mag_filter(desc.min_filter));
        descriptor.setMagFilter(convert::min_mag_filter(desc.mag_filter));
        descriptor.setMipFilter(convert::mip_filter(desc.mip_filter));
        let address = convert::address_mode(desc.address_mode);
        descriptor.setSAddressMode(address);
        descriptor.setTAddressMode(address);
        descriptor.setRAddressMode(address);
        descriptor.setSupportArgumentBuffers(true);
        let sampler = self
            .device
            .newSamplerStateWithDescriptor(&descriptor)
            .ok_or_else(|| backend("could not create a sampler"))?;
        let id = sampler.gpuResourceID();
        self.write_bindless(SAMPLERS_OFFSET + index as usize * 8, resource_id(id));
        Ok(self.samplers.insert(SamplerEntry { _sampler: sampler }))
    }

    fn create_graphics_pipeline(&mut self, desc: &GraphicsPipelineDesc<'_>) -> Result<Pipeline> {
        let vertex = self.function(&desc.vertex, desc.label)?;
        let fragment = desc
            .fragment
            .as_ref()
            .map(|code| self.function(code, desc.label))
            .transpose()?;
        let descriptor = MTLRenderPipelineDescriptor::new();
        descriptor.setLabel(Some(&ns(desc.label)));
        descriptor.setVertexFunction(Some(&vertex));
        descriptor.setFragmentFunction(fragment.as_deref());
        // SAFETY: The topology class matches the pipeline's primitive type.
        unsafe { descriptor.setInputPrimitiveTopology(convert::topology_class(desc.topology)) };

        let vertex_descriptor = MTLVertexDescriptor::new();
        for (slot, layout) in desc.vertex_buffers.iter().enumerate() {
            let index = VERTEX_BUFFER_BASE + slot;
            // SAFETY: Metal has 31 buffer slots, and the RHI's few vertex
            // buffers from slot 16 stay below that; attribute locations are
            // below Metal's 31 attributes.
            unsafe {
                let buffer_layout = vertex_descriptor.layouts().objectAtIndexedSubscript(index);
                buffer_layout.setStride(layout.stride as usize);
                buffer_layout.setStepFunction(convert::step_function(layout.step_mode));
                buffer_layout.setStepRate(1);
                for attribute in layout.attributes {
                    let element = vertex_descriptor
                        .attributes()
                        .objectAtIndexedSubscript(attribute.location as usize);
                    element.setFormat(convert::vertex_format(attribute.format));
                    element.setOffset(attribute.offset as usize);
                    element.setBufferIndex(index);
                }
            }
        }
        descriptor.setVertexDescriptor(Some(&vertex_descriptor));

        for (i, target) in desc.color_targets.iter().enumerate() {
            // SAFETY: Metal has 8 color attachments; the RHI uses fewer.
            let attachment = unsafe { descriptor.colorAttachments().objectAtIndexedSubscript(i) };
            attachment.setPixelFormat(convert::pixel_format(target.format)?);
            if let Some(mode) = target.blend {
                let [src, dst, src_alpha, dst_alpha] = convert::blend_factors(mode);
                attachment.setBlendingEnabled(true);
                attachment.setSourceRGBBlendFactor(src);
                attachment.setDestinationRGBBlendFactor(dst);
                attachment.setSourceAlphaBlendFactor(src_alpha);
                attachment.setDestinationAlphaBlendFactor(dst_alpha);
            }
        }
        let depth = match desc.depth {
            Some(depth) => {
                descriptor.setDepthAttachmentPixelFormat(convert::pixel_format(depth.format)?);
                let depth_desc = MTLDepthStencilDescriptor::new();
                depth_desc.setDepthCompareFunction(convert::compare(depth.compare));
                depth_desc.setDepthWriteEnabled(depth.write);
                self.device
                    .newDepthStencilStateWithDescriptor(&depth_desc)
                    .ok_or_else(|| backend("could not create a depth state"))?
            }
            None => self.no_depth.clone(),
        };
        let state = self
            .device
            .newRenderPipelineStateWithDescriptor_error(&descriptor)
            .map_err(|err| {
                RhiError::InvalidUsage(format!("`{}`: {}", desc.label, err.localizedDescription()))
            })?;
        let push = [
            msl::push_constant_index(desc.vertex.module.msl, desc.vertex.entry_point)
                .map(|index| index as usize),
            desc.fragment.as_ref().and_then(|code| {
                msl::push_constant_index(code.module.msl, code.entry_point)
                    .map(|index| index as usize)
            }),
        ];
        Ok(self.pipelines.insert(PipelineEntry::Graphics {
            state,
            depth,
            primitive: convert::primitive(desc.topology),
            cull: convert::cull_mode(desc.cull_mode),
            winding: convert::winding(desc.front_face),
            push,
        }))
    }

    fn create_compute_pipeline(&mut self, desc: &ComputePipelineDesc<'_>) -> Result<Pipeline> {
        let function = self.function(&desc.shader, desc.label)?;
        let [x, y, z] = msl::thread_group_size(desc.shader.module.msl, desc.shader.entry_point)
            .ok_or_else(|| {
                RhiError::InvalidUsage(format!(
                    "`{}`: the Metal shader does not record the threadgroup size of `{}`; \
                     rebuild the shaders with tessaly-shaderc",
                    desc.label, desc.shader.entry_point
                ))
            })?;
        let state = self
            .device
            .newComputePipelineStateWithFunction_error(&function)
            .map_err(|err| {
                RhiError::InvalidUsage(format!("`{}`: {}", desc.label, err.localizedDescription()))
            })?;
        Ok(self.pipelines.insert(PipelineEntry::Compute {
            state,
            threads: MTLSize {
                width: x as usize,
                height: y as usize,
                depth: z as usize,
            },
            push: msl::push_constant_index(desc.shader.module.msl, desc.shader.entry_point)
                .map(|index| index as usize),
        }))
    }

    fn destroy_buffer(&mut self, buffer: Buffer) {
        self.defer(Garbage::Buffer(buffer));
    }

    fn destroy_texture(&mut self, texture: Texture) {
        self.defer(Garbage::Texture(texture));
    }

    fn destroy_sampler(&mut self, sampler: Sampler) {
        self.defer(Garbage::Sampler(sampler));
    }

    fn destroy_pipeline(&mut self, pipeline: Pipeline) {
        self.defer(Garbage::Pipeline(pipeline));
    }

    fn texture_desc(&self, texture: Texture) -> Option<TextureDesc> {
        self.textures.get(texture).map(|entry| entry.desc)
    }

    fn texture_index(&self, texture: Texture) -> u32 {
        let entry = self.texture_entry(texture);
        assert!(
            entry.desc.usage.contains(TextureUsage::SAMPLED),
            "{texture:?} was not created with TextureUsage::SAMPLED"
        );
        texture.index()
    }

    fn sampler_index(&self, sampler: Sampler) -> u32 {
        assert!(
            self.samplers.get(sampler).is_some(),
            "unknown sampler {sampler:?}"
        );
        sampler.index()
    }

    fn buffer_index(&self, buffer: Buffer) -> u32 {
        let entry = self.buffer_entry(buffer);
        assert!(
            entry.desc.usage.contains(BufferUsage::STORAGE),
            "{buffer:?} was not created with BufferUsage::STORAGE"
        );
        buffer.index()
    }

    fn write_buffer(&mut self, buffer: Buffer, offset: u64, data: &[u8]) -> Result<()> {
        let entry = self
            .buffers
            .get(buffer)
            .ok_or_else(|| RhiError::InvalidUsage(format!("unknown buffer {buffer:?}")))?;
        if offset + data.len() as u64 > entry.desc.size {
            return Err(RhiError::InvalidUsage(format!(
                "write of {} bytes at {offset} exceeds {buffer:?} ({} bytes)",
                data.len(),
                entry.desc.size
            )));
        }
        if entry.desc.memory != MemoryLocation::CpuToGpu {
            return Err(RhiError::InvalidUsage(format!(
                "{buffer:?} is not mapped (use CpuToGpu memory)"
            )));
        }
        let contents = entry.buffer.contents().cast::<u8>();
        // SAFETY: The range was checked against the buffer's size, and shared
        // buffers stay mapped for their whole life.
        unsafe {
            std::ptr::copy_nonoverlapping(
                data.as_ptr(),
                contents.as_ptr().add(offset as usize),
                data.len(),
            );
        }
        Ok(())
    }

    fn upload_buffer(&mut self, buffer: Buffer, offset: u64, data: &[u8]) -> Result<()> {
        if offset + data.len() as u64 > self.buffer_entry(buffer).desc.size {
            return Err(RhiError::InvalidUsage(format!(
                "upload of {} bytes at {offset} exceeds {buffer:?}",
                data.len()
            )));
        }
        if data.is_empty() {
            return Ok(());
        }
        let staging = self.staging(data, "upload staging")?;
        let size = data.len() as u64;
        let result = self.immediate(|cmd| {
            tessaly_rhi::CommandList::copy_buffer(cmd, staging, 0, buffer, offset, size);
        });
        self.remove_buffer(staging);
        result
    }

    fn upload_texture(
        &mut self,
        texture: Texture,
        data: &[u8],
        _final_access: Access,
    ) -> Result<()> {
        let desc = self.texture_entry(texture).desc;
        let mut offsets = Vec::new();
        let mut total = 0u64;
        for mip in 0..desc.mip_levels {
            offsets.push(total);
            total += desc
                .format
                .level_size((desc.width >> mip).max(1), (desc.height >> mip).max(1));
        }
        if data.len() as u64 != total {
            return Err(RhiError::InvalidUsage(format!(
                "texture upload has {} bytes, {texture:?} needs {total}",
                data.len()
            )));
        }
        let staging = self.staging(data, "texture staging")?;
        let result = self.immediate(|cmd| {
            for (mip, offset) in (0u32..).zip(offsets) {
                tessaly_rhi::CommandList::copy_buffer_to_texture(
                    cmd, staging, offset, texture, mip,
                );
            }
        });
        self.remove_buffer(staging);
        result
    }

    fn read_texture(&mut self, texture: Texture, current: Access) -> Result<Vec<u8>> {
        if current == Access::Undefined {
            return Err(RhiError::InvalidUsage(
                "cannot read a texture whose contents are undefined".to_owned(),
            ));
        }
        let desc = self.texture_entry(texture).desc;
        let size = desc.format.level_size(desc.width, desc.height);
        let readback = self.create_buffer(
            &BufferDesc {
                size,
                usage: BufferUsage::TRANSFER_DST,
                memory: MemoryLocation::GpuToCpu,
            },
            "texture read-back",
        )?;
        let result = self.immediate(|cmd| {
            tessaly_rhi::CommandList::copy_texture_to_buffer(cmd, texture, 0, readback, 0);
        });
        let pixels = result.map(|()| self.read_shared(readback, 0, size as usize));
        self.remove_buffer(readback);
        pixels
    }

    fn read_buffer(
        &mut self,
        buffer: Buffer,
        offset: u64,
        size: u64,
        _current: Access,
    ) -> Result<Vec<u8>> {
        if offset + size > self.buffer_entry(buffer).desc.size {
            return Err(RhiError::InvalidUsage(format!(
                "read of {size} bytes at {offset} exceeds {buffer:?}"
            )));
        }
        let readback = self.create_buffer(
            &BufferDesc {
                size: size.max(4),
                usage: BufferUsage::TRANSFER_DST,
                memory: MemoryLocation::GpuToCpu,
            },
            "buffer read-back",
        )?;
        let result = self.immediate(|cmd| {
            tessaly_rhi::CommandList::copy_buffer(cmd, buffer, offset, readback, 0, size);
        });
        let bytes = result.map(|()| self.read_shared(readback, 0, size as usize));
        self.remove_buffer(readback);
        bytes
    }

    fn run_now(&mut self, record: &mut dyn FnMut(&mut dyn tessaly_rhi::CommandList)) -> Result<()> {
        self.immediate(|cmd| record(cmd))
    }

    fn begin_frame(&mut self) -> Result<Option<Frame>> {
        assert!(
            self.recording.is_none(),
            "begin_frame called while a frame is being recorded"
        );
        if self.layer.is_some() && (self.window_extent.0 == 0 || self.window_extent.1 == 0) {
            return Ok(None);
        }
        let n = u64::from(FRAMES_IN_FLIGHT);
        let slot = (self.frame_number % n) as usize;
        if let Some(previous) = &self.frames[slot] {
            previous.waitUntilCompleted();
            check(previous)?;
        }
        if self.frame_number >= n {
            self.completed_frames = self.completed_frames.max(self.frame_number + 1 - n);
        }
        self.retire_garbage();

        let drawable = match self.layer() {
            Some(layer) => match layer.nextDrawable() {
                Some(drawable) => Some(drawable),
                None => return Ok(None),
            },
            None => None,
        };
        let backbuffer = drawable.as_ref().map(|drawable| {
            let texture = drawable.texture();
            let desc = TextureDesc::new_2d(
                texture.width() as u32,
                texture.height() as u32,
                Format::Bgra8Srgb,
                TextureUsage::COLOR_ATTACHMENT
                    | TextureUsage::TRANSFER_SRC
                    | TextureUsage::TRANSFER_DST,
            );
            self.insert_texture(TextureEntry { texture, desc })
        });
        let command_buffer = self.new_command_buffer()?;
        command_buffer.setLabel(Some(&ns("frame")));
        self.recording = Some(Recording {
            command_buffer,
            drawable,
            backbuffer,
            slot,
        });
        Ok(Some(Frame {
            number: self.frame_number,
            backbuffer,
        }))
    }

    fn command_list(&mut self) -> MetalCommandList<'_> {
        let command_buffer = self
            .recording
            .as_ref()
            .expect("command_list called outside begin_frame/end_frame")
            .command_buffer
            .clone();
        MetalCommandList::new(self, command_buffer)
    }

    fn end_frame(&mut self) -> Result<()> {
        let Recording {
            command_buffer,
            drawable,
            backbuffer,
            slot,
        } = self
            .recording
            .take()
            .expect("end_frame called without begin_frame");
        if let Some(drawable) = &drawable {
            let drawable: &ProtocolObject<dyn MTLDrawable> = ProtocolObject::from_ref(&**drawable);
            command_buffer.presentDrawable(drawable);
        }
        command_buffer.commit();
        self.frames[slot] = Some(command_buffer);
        self.frame_number += 1;
        // The window image is a new texture every frame; the command buffer
        // keeps this one alive until the GPU is done with it.
        if let Some(texture) = backbuffer {
            self.textures.remove(texture);
        }
        Ok(())
    }

    fn resize(&mut self, width: u32, height: u32) {
        if (width, height) != self.window_extent {
            self.window_extent = (width, height);
            if let Some(layer) = self.layer()
                && width > 0
                && height > 0
            {
                layer.setDrawableSize(CGSize::new(f64::from(width), f64::from(height)));
            }
        }
    }

    fn wait_idle(&mut self) -> Result<()> {
        self.wait_for_gpu()
    }
}

impl MetalDevice {
    fn read_shared(&self, buffer: Buffer, offset: usize, len: usize) -> Vec<u8> {
        let contents = self.buffer_entry(buffer).buffer.contents().cast::<u8>();
        // SAFETY: The buffer is shared, holds at least `offset + len` bytes,
        // and the GPU finished writing it.
        unsafe { std::slice::from_raw_parts(contents.as_ptr().add(offset), len) }.to_vec()
    }
}

/// The 64-bit value that a resource ID takes in an argument buffer.
fn resource_id(id: MTLResourceID) -> u64 {
    // SAFETY: `MTLResourceID` is a 64-bit handle, laid out as one `u64`.
    unsafe { std::mem::transmute::<MTLResourceID, u64>(id) }
}

impl Drop for MetalDevice {
    fn drop(&mut self) {
        if let Err(err) = self.wait_for_gpu() {
            log::error!("waiting for the GPU failed: {err}");
        }
        self.garbage.clear();
    }
}
