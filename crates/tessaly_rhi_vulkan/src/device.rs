//! The Vulkan implementation of [`tessaly_rhi::Device`].

use std::cell::RefCell;
use std::ffi::CString;
use std::io::Cursor;
use std::sync::Arc;

use ash::vk;
use gpu_allocator::MemoryLocation as GpuMemoryLocation;
use gpu_allocator::vulkan::{
    Allocation, AllocationCreateDesc, AllocationScheme, Allocator, AllocatorCreateDesc,
};
use tessaly_rhi::{
    Access, Buffer, BufferDesc, BufferUsage, ComputePipelineDesc, DeviceInfo, Error as RhiError,
    Frame, GpuTiming, GraphicsPipelineDesc, HandlePool, MemoryLocation, Pipeline, Result, Sampler,
    SamplerDesc, Texture, TextureDesc, TextureUsage, VertexStepMode, markers,
};

use crate::bindless::Bindless;
use crate::command::VulkanCommandList;
use crate::context::{Context, ContextDesc, SurfaceTarget};
use crate::convert;
use crate::swapchain::{AcquiredImage, Swapchain};
use crate::timing::{FrameQueries, MAX_QUERIES, Regions};

/// Number of frames the CPU may record ahead of the GPU.
pub const FRAMES_IN_FLIGHT: u32 = 2;

pub(crate) struct BufferEntry {
    pub buffer: vk::Buffer,
    pub allocation: Option<Allocation>,
    pub desc: BufferDesc,
}

pub(crate) struct TextureEntry {
    pub image: vk::Image,
    pub view: vk::ImageView,
    /// `None` for swapchain images, which the swapchain owns.
    pub allocation: Option<Allocation>,
    pub desc: TextureDesc,
}

enum Garbage {
    Buffer(Buffer),
    Texture(Texture),
    Sampler(Sampler),
    Pipeline(Pipeline),
}

struct FrameSlot {
    pool: vk::CommandPool,
    cmd: vk::CommandBuffer,
    image_available: vk::Semaphore,
    /// Timestamp queries, on queues that can write timestamps.
    queries: Option<FrameQueries>,
}

struct Recording {
    slot: usize,
    image: Option<AcquiredImage>,
}

struct Immediate {
    pool: vk::CommandPool,
    cmd: vk::CommandBuffer,
    fence: vk::Fence,
}

/// A Vulkan 1.3 device that implements [`tessaly_rhi::Device`].
pub struct VulkanDevice {
    info: DeviceInfo,
    pub(crate) buffers: HandlePool<markers::Buffer, BufferEntry>,
    pub(crate) textures: HandlePool<markers::Texture, TextureEntry>,
    samplers: HandlePool<markers::Sampler, vk::Sampler>,
    pub(crate) pipelines: HandlePool<markers::Pipeline, (vk::Pipeline, vk::PipelineBindPoint)>,
    pub(crate) bindless: Bindless,
    allocator: Option<Allocator>,
    swapchain: Option<Swapchain>,
    window_extent: vk::Extent2D,
    swapchain_dirty: bool,
    backbuffers: Vec<Texture>,
    frames: Vec<FrameSlot>,
    timeline: vk::Semaphore,
    /// Number of frames submitted so far. Frame `n` signals `n + 1` on the
    /// timeline semaphore when the GPU finished it.
    frame_number: u64,
    recording: Option<Recording>,
    garbage: Vec<(u64, Garbage)>,
    /// Timings of the most recent finished frame.
    gpu_timings: Vec<GpuTiming>,
    immediate: Immediate,
    pub(crate) context: Arc<Context>,
}

impl std::fmt::Debug for VulkanDevice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("VulkanDevice")
            .field("info", &self.info)
            .field("buffers", &self.buffers.len())
            .field("textures", &self.textures.len())
            .finish_non_exhaustive()
    }
}

impl VulkanDevice {
    /// Creates a device that renders to `window`, whose size in physical
    /// pixels is `width` by `height`.
    pub fn new(
        window: Arc<dyn SurfaceTarget>,
        width: u32,
        height: u32,
        desc: &ContextDesc,
    ) -> Result<Self> {
        let context = Arc::new(Context::new(window, desc)?);
        let extent = vk::Extent2D { width, height };
        let swapchain = Swapchain::new(Arc::clone(&context), extent)?;
        let mut device = Self::from_context(context, Some(swapchain), extent)?;
        device.register_backbuffers();
        Ok(device)
    }

    /// Creates a device without a window, for offscreen rendering and tests.
    /// Its frames have no backbuffer.
    pub fn new_headless(desc: &ContextDesc) -> Result<Self> {
        let context = Arc::new(Context::new_headless(desc)?);
        Self::from_context(context, None, vk::Extent2D::default())
    }

    fn from_context(
        context: Arc<Context>,
        swapchain: Option<Swapchain>,
        window_extent: vk::Extent2D,
    ) -> Result<Self> {
        let allocator = Allocator::new(&AllocatorCreateDesc {
            instance: context.instance().clone(),
            device: context.device().clone(),
            physical_device: context.physical_device(),
            debug_settings: Default::default(),
            buffer_device_address: false,
            allocation_sizes: Default::default(),
        })
        .map_err(crate::Error::from)?;
        let bindless = Bindless::new(&context)?;
        let device = context.device();

        let mut frames = Vec::new();
        for i in 0..FRAMES_IN_FLIGHT {
            let (pool, cmd) = create_command_buffer(&context)?;
            // SAFETY: Creating a binary semaphore has no preconditions.
            let image_available =
                unsafe { device.create_semaphore(&vk::SemaphoreCreateInfo::default(), None) }
                    .map_err(crate::Error::from)?;
            context.set_object_name(cmd, &format!("frame {i} commands"));
            let queries = if context.timestamp_valid_bits() > 0 {
                let info = vk::QueryPoolCreateInfo::default()
                    .query_type(vk::QueryType::TIMESTAMP)
                    .query_count(MAX_QUERIES);
                // SAFETY: Creating a query pool has no preconditions.
                let pool =
                    unsafe { device.create_query_pool(&info, None) }.map_err(crate::Error::from)?;
                Some(FrameQueries {
                    pool,
                    regions: RefCell::new(Regions::default()),
                })
            } else {
                None
            };
            frames.push(FrameSlot {
                pool,
                cmd,
                image_available,
                queries,
            });
        }

        let mut timeline_info = vk::SemaphoreTypeCreateInfo::default()
            .semaphore_type(vk::SemaphoreType::TIMELINE)
            .initial_value(0);
        // SAFETY: Timeline semaphores are enabled on the device.
        let timeline = unsafe {
            device.create_semaphore(
                &vk::SemaphoreCreateInfo::default().push_next(&mut timeline_info),
                None,
            )
        }
        .map_err(crate::Error::from)?;
        context.set_object_name(timeline, "frame timeline");

        let (pool, cmd) = create_command_buffer(&context)?;
        // SAFETY: Creating a fence has no preconditions.
        let fence = unsafe { device.create_fence(&vk::FenceCreateInfo::default(), None) }
            .map_err(crate::Error::from)?;
        context.set_object_name(cmd, "immediate commands");

        let info = DeviceInfo {
            name: context.device_name().to_owned(),
            backend: "Vulkan",
            frames_in_flight: FRAMES_IN_FLIGHT,
            supports_bc: context.supports_bc(),
            supports_astc: context.supports_astc(),
        };

        Ok(Self {
            info,
            buffers: HandlePool::new(),
            textures: HandlePool::new(),
            samplers: HandlePool::new(),
            pipelines: HandlePool::new(),
            bindless,
            allocator: Some(allocator),
            swapchain,
            window_extent,
            swapchain_dirty: false,
            backbuffers: Vec::new(),
            frames,
            timeline,
            frame_number: 0,
            recording: None,
            garbage: Vec::new(),
            gpu_timings: Vec::new(),
            immediate: Immediate { pool, cmd, fence },
            context,
        })
    }

    /// The underlying Vulkan context.
    pub fn context(&self) -> &Arc<Context> {
        &self.context
    }

    fn allocator(&mut self) -> &mut Allocator {
        self.allocator
            .as_mut()
            .expect("the allocator lives as long as the device")
    }

    fn register_backbuffers(&mut self) {
        for texture in self.backbuffers.drain(..) {
            self.textures.remove(texture);
        }
        let Some(swapchain) = &self.swapchain else {
            return;
        };
        let extent = swapchain.extent();
        let vk_format = swapchain.format().format;
        let format = convert::format_from_vk(vk_format).unwrap_or_else(|| {
            log::warn!("swapchain format {vk_format:?} has no RHI equivalent");
            tessaly_rhi::Format::Bgra8Unorm
        });
        let desc = TextureDesc::new_2d(
            extent.width,
            extent.height,
            format,
            TextureUsage::COLOR_ATTACHMENT | TextureUsage::TRANSFER_DST,
        );
        let images: Vec<_> = swapchain.images().collect();
        for (i, (image, view)) in images.into_iter().enumerate() {
            self.context
                .set_object_name(image, &format!("swapchain image {i}"));
            let handle = self.textures.insert(TextureEntry {
                image,
                view,
                allocation: None,
                desc,
            });
            self.backbuffers.push(handle);
        }
    }

    fn recreate_swapchain(&mut self) -> Result<()> {
        if let Some(swapchain) = &mut self.swapchain {
            swapchain.recreate(self.window_extent)?;
        }
        self.swapchain_dirty = false;
        self.register_backbuffers();
        Ok(())
    }

    fn create_raw_buffer(&mut self, desc: &BufferDesc, label: &str) -> Result<BufferEntry> {
        if desc.size == 0 {
            return Err(RhiError::InvalidUsage(format!(
                "buffer `{label}` has size 0"
            )));
        }
        let info = vk::BufferCreateInfo::default()
            .size(desc.size)
            .usage(convert::buffer_usage(desc.usage))
            .sharing_mode(vk::SharingMode::EXCLUSIVE);
        let device = self.context.device().clone();
        // SAFETY: `info` describes a non-empty exclusive buffer.
        let buffer = unsafe { device.create_buffer(&info, None) }.map_err(crate::Error::from)?;
        // SAFETY: `buffer` was just created on this device.
        let requirements = unsafe { device.get_buffer_memory_requirements(buffer) };
        let location = match desc.memory {
            MemoryLocation::GpuOnly => GpuMemoryLocation::GpuOnly,
            MemoryLocation::CpuToGpu => GpuMemoryLocation::CpuToGpu,
            MemoryLocation::GpuToCpu => GpuMemoryLocation::GpuToCpu,
        };
        let allocation = match self.allocator().allocate(&AllocationCreateDesc {
            name: label,
            requirements,
            location,
            linear: true,
            allocation_scheme: AllocationScheme::GpuAllocatorManaged,
        }) {
            Ok(allocation) => allocation,
            Err(err) => {
                // SAFETY: The buffer was never used.
                unsafe { device.destroy_buffer(buffer, None) };
                return Err(crate::Error::from(err).into());
            }
        };
        // SAFETY: The allocation satisfies the buffer's requirements and is
        // bound exactly once.
        unsafe { device.bind_buffer_memory(buffer, allocation.memory(), allocation.offset()) }
            .map_err(crate::Error::from)?;
        self.context.set_object_name(buffer, label);
        Ok(BufferEntry {
            buffer,
            allocation: Some(allocation),
            desc: *desc,
        })
    }

    fn free_buffer_entry(&mut self, mut entry: BufferEntry) {
        if let Some(allocation) = entry.allocation.take()
            && let Err(err) = self.allocator().free(allocation)
        {
            log::error!("failed to free buffer memory: {err}");
        }
        // SAFETY: Callers only free buffers the GPU no longer uses.
        unsafe { self.context.device().destroy_buffer(entry.buffer, None) };
    }

    fn free_texture_entry(&mut self, mut entry: TextureEntry) {
        let Some(allocation) = entry.allocation.take() else {
            return; // A swapchain image: the swapchain owns it.
        };
        if let Err(err) = self.allocator().free(allocation) {
            log::error!("failed to free texture memory: {err}");
        }
        let device = self.context.device();
        // SAFETY: Callers only free textures the GPU no longer uses.
        unsafe {
            device.destroy_image_view(entry.view, None);
            device.destroy_image(entry.image, None);
        }
    }

    fn free_garbage(&mut self, garbage: Garbage) {
        match garbage {
            Garbage::Buffer(handle) => {
                if let Some(entry) = self.buffers.remove(handle) {
                    self.free_buffer_entry(entry);
                }
            }
            Garbage::Texture(handle) => {
                if let Some(entry) = self.textures.remove(handle) {
                    self.free_texture_entry(entry);
                }
            }
            Garbage::Sampler(handle) => {
                if let Some(sampler) = self.samplers.remove(handle) {
                    // SAFETY: The GPU finished every frame that used it.
                    unsafe { self.context.device().destroy_sampler(sampler, None) };
                }
            }
            Garbage::Pipeline(handle) => {
                if let Some((pipeline, _)) = self.pipelines.remove(handle) {
                    // SAFETY: The GPU finished every frame that used it.
                    unsafe { self.context.device().destroy_pipeline(pipeline, None) };
                }
            }
        }
    }

    fn defer(&mut self, garbage: Garbage) {
        // The frame being recorded, or the next one, signals this value. Once
        // it is reached, no frame can use the object anymore.
        self.garbage.push((self.frame_number + 1, garbage));
    }

    fn retire_garbage(&mut self) -> Result<()> {
        // SAFETY: The semaphore is a timeline semaphore of this device.
        let completed = unsafe {
            self.context
                .device()
                .get_semaphore_counter_value(self.timeline)
        }
        .map_err(crate::Error::from)?;
        let (done, pending): (Vec<_>, Vec<_>) = std::mem::take(&mut self.garbage)
            .into_iter()
            .partition(|(value, _)| *value <= completed);
        self.garbage = pending;
        for (_, garbage) in done {
            self.free_garbage(garbage);
        }
        Ok(())
    }

    fn wait_timeline(&self, value: u64) -> Result<()> {
        let semaphores = [self.timeline];
        let values = [value];
        let info = vk::SemaphoreWaitInfo::default()
            .semaphores(&semaphores)
            .values(&values);
        // SAFETY: The semaphore is a timeline semaphore of this device.
        unsafe { self.context.device().wait_semaphores(&info, u64::MAX) }
            .map_err(crate::Error::from)?;
        Ok(())
    }

    /// Records commands into a separate command buffer, submits them and
    /// waits until the GPU finished them.
    fn immediate(&mut self, record: impl FnOnce(&mut VulkanCommandList<'_>)) -> Result<()> {
        let device = self.context.device();
        let Immediate { pool, cmd, fence } = self.immediate;
        // SAFETY: The previous immediate submission was waited for, so the
        // pool's command buffer and the fence are not in use.
        unsafe {
            device
                .reset_command_pool(pool, vk::CommandPoolResetFlags::empty())
                .map_err(crate::Error::from)?;
            device.reset_fences(&[fence]).map_err(crate::Error::from)?;
            device
                .begin_command_buffer(
                    cmd,
                    &vk::CommandBufferBeginInfo::default()
                        .flags(vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT),
                )
                .map_err(crate::Error::from)?;
            // Work recorded through `run_now` reads bindless resources.
            for bind_point in [
                vk::PipelineBindPoint::GRAPHICS,
                vk::PipelineBindPoint::COMPUTE,
            ] {
                device.cmd_bind_descriptor_sets(
                    cmd,
                    bind_point,
                    self.bindless.pipeline_layout,
                    0,
                    &[self.bindless.set],
                    &[],
                );
            }
        }
        {
            let mut list = VulkanCommandList::new(self, cmd);
            record(&mut list);
        }
        let cmds = [vk::CommandBufferSubmitInfo::default().command_buffer(cmd)];
        let submit = vk::SubmitInfo2::default().command_buffer_infos(&cmds);
        // SAFETY: The command buffer was fully recorded and only uses live
        // resources of this device.
        unsafe {
            device.end_command_buffer(cmd).map_err(crate::Error::from)?;
            device
                .queue_submit2(self.context.queue(), &[submit], fence)
                .map_err(crate::Error::from)?;
            device
                .wait_for_fences(&[fence], true, u64::MAX)
                .map_err(crate::Error::from)?;
        }
        Ok(())
    }

    /// Reads the timestamps of the frame that last used `slot`, which the
    /// GPU has finished, into [`gpu_timings`](tessaly_rhi::Device::gpu_timings).
    fn resolve_timings(&mut self, slot: usize) -> Result<()> {
        let Some(queries) = &self.frames[slot].queries else {
            return Ok(());
        };
        let mut regions = queries.regions.borrow_mut();
        let count = regions.query_count();
        if count == 0 {
            return Ok(());
        }
        let mut timestamps = vec![0u64; count as usize];
        // SAFETY: The queries were written by a frame the GPU has finished
        // (the caller waited for it), so their results are available.
        unsafe {
            self.context.device().get_query_pool_results(
                queries.pool,
                0,
                &mut timestamps,
                vk::QueryResultFlags::TYPE_64,
            )
        }
        .map_err(crate::Error::from)?;
        self.gpu_timings = regions.resolve(
            &timestamps,
            self.context.properties().limits.timestamp_period,
            self.context.timestamp_valid_bits(),
        );
        Ok(())
    }

    fn texture_entry(&self, texture: Texture) -> Result<&TextureEntry> {
        self.textures
            .get(texture)
            .ok_or_else(|| RhiError::InvalidUsage(format!("unknown texture {texture:?}")))
    }

    fn buffer_entry(&self, buffer: Buffer) -> Result<&BufferEntry> {
        self.buffers
            .get(buffer)
            .ok_or_else(|| RhiError::InvalidUsage(format!("unknown buffer {buffer:?}")))
    }
}

impl tessaly_rhi::Device for VulkanDevice {
    type CommandList<'a> = VulkanCommandList<'a>;

    fn info(&self) -> &DeviceInfo {
        &self.info
    }

    fn gpu_timings(&self) -> &[GpuTiming] {
        &self.gpu_timings
    }

    fn create_buffer(&mut self, desc: &BufferDesc, label: &str) -> Result<Buffer> {
        let storage = desc.usage.contains(BufferUsage::STORAGE);
        if storage && self.buffers.next_index() >= self.bindless.buffer_capacity {
            return Err(RhiError::InvalidUsage(format!(
                "more than {} buffers",
                self.bindless.buffer_capacity
            )));
        }
        let entry = self.create_raw_buffer(desc, label)?;
        let raw = entry.buffer;
        let handle = self.buffers.insert(entry);
        if storage {
            self.bindless
                .write_buffer(&self.context, handle.index(), raw);
        }
        Ok(handle)
    }

    fn create_texture(&mut self, desc: &TextureDesc, label: &str) -> Result<Texture> {
        if desc.width == 0 || desc.height == 0 || desc.mip_levels == 0 {
            return Err(RhiError::InvalidUsage(format!(
                "texture `{label}` has a zero size or no mip levels"
            )));
        }
        let sampled = desc.usage.contains(TextureUsage::SAMPLED);
        if sampled && self.textures.next_index() >= self.bindless.texture_capacity {
            return Err(RhiError::InvalidUsage(format!(
                "more than {} textures",
                self.bindless.texture_capacity
            )));
        }
        let format = convert::format(desc.format);
        let info = vk::ImageCreateInfo::default()
            .image_type(vk::ImageType::TYPE_2D)
            .format(format)
            .extent(vk::Extent3D {
                width: desc.width,
                height: desc.height,
                depth: 1,
            })
            .mip_levels(desc.mip_levels)
            .array_layers(1)
            .samples(vk::SampleCountFlags::TYPE_1)
            .tiling(vk::ImageTiling::OPTIMAL)
            .usage(convert::texture_usage(desc.usage))
            .sharing_mode(vk::SharingMode::EXCLUSIVE)
            .initial_layout(vk::ImageLayout::UNDEFINED);
        let device = self.context.device().clone();
        // SAFETY: `info` describes a valid 2D image.
        let image = unsafe { device.create_image(&info, None) }.map_err(crate::Error::from)?;
        // SAFETY: `image` was just created on this device.
        let requirements = unsafe { device.get_image_memory_requirements(image) };
        let allocation = match self.allocator().allocate(&AllocationCreateDesc {
            name: label,
            requirements,
            location: GpuMemoryLocation::GpuOnly,
            linear: false,
            allocation_scheme: AllocationScheme::GpuAllocatorManaged,
        }) {
            Ok(allocation) => allocation,
            Err(err) => {
                // SAFETY: The image was never used.
                unsafe { device.destroy_image(image, None) };
                return Err(crate::Error::from(err).into());
            }
        };
        // SAFETY: The allocation satisfies the image's requirements and is
        // bound exactly once.
        unsafe { device.bind_image_memory(image, allocation.memory(), allocation.offset()) }
            .map_err(crate::Error::from)?;
        let view_info = vk::ImageViewCreateInfo::default()
            .image(image)
            .view_type(vk::ImageViewType::TYPE_2D)
            .format(format)
            .subresource_range(vk::ImageSubresourceRange {
                aspect_mask: convert::aspect(desc.format),
                base_mip_level: 0,
                level_count: desc.mip_levels,
                base_array_layer: 0,
                layer_count: 1,
            });
        // SAFETY: The view covers the whole image with its own format.
        let view =
            unsafe { device.create_image_view(&view_info, None) }.map_err(crate::Error::from)?;
        self.context.set_object_name(image, label);
        self.context.set_object_name(view, label);

        let handle = self.textures.insert(TextureEntry {
            image,
            view,
            allocation: Some(allocation),
            desc: *desc,
        });
        if sampled {
            self.bindless
                .write_texture(&self.context, handle.index(), view);
        }
        Ok(handle)
    }

    fn create_sampler(&mut self, desc: &SamplerDesc) -> Result<Sampler> {
        if self.samplers.next_index() >= self.bindless.sampler_capacity {
            return Err(RhiError::InvalidUsage(format!(
                "more than {} samplers",
                self.bindless.sampler_capacity
            )));
        }
        let address = convert::address_mode(desc.address_mode);
        let info = vk::SamplerCreateInfo::default()
            .mag_filter(convert::filter(desc.mag_filter))
            .min_filter(convert::filter(desc.min_filter))
            .mipmap_mode(convert::mipmap_mode(desc.mip_filter))
            .address_mode_u(address)
            .address_mode_v(address)
            .address_mode_w(address)
            .max_lod(vk::LOD_CLAMP_NONE);
        // SAFETY: `info` is a valid sampler description without anisotropy.
        let sampler = unsafe { self.context.device().create_sampler(&info, None) }
            .map_err(crate::Error::from)?;
        let handle = self.samplers.insert(sampler);
        self.bindless
            .write_sampler(&self.context, handle.index(), sampler);
        Ok(handle)
    }

    fn create_graphics_pipeline(&mut self, desc: &GraphicsPipelineDesc<'_>) -> Result<Pipeline> {
        let device = self.context.device();
        let mut modules = Vec::new();
        let mut entry_names = Vec::new();
        let shaders = std::iter::once((vk::ShaderStageFlags::VERTEX, &desc.vertex)).chain(
            desc.fragment
                .as_ref()
                .map(|code| (vk::ShaderStageFlags::FRAGMENT, code)),
        );
        let create_modules = || -> Result<()> {
            for (stage, code) in shaders {
                let words =
                    ash::util::read_spv(&mut Cursor::new(code.module.spirv)).map_err(|err| {
                        RhiError::InvalidUsage(format!("`{}`: invalid SPIR-V: {err}", desc.label))
                    })?;
                let info = vk::ShaderModuleCreateInfo::default().code(&words);
                // SAFETY: `words` is SPIR-V with a valid header; the driver
                // validates the rest.
                let module = unsafe { device.create_shader_module(&info, None) }
                    .map_err(crate::Error::from)?;
                modules.push((stage, module));
                entry_names.push(CString::new(code.entry_point).map_err(|_| {
                    RhiError::InvalidUsage("entry point name contains NUL".to_owned())
                })?);
            }
            Ok(())
        };
        let created = create_modules();
        let destroy_modules = |modules: &[(vk::ShaderStageFlags, vk::ShaderModule)]| {
            for &(_, module) in modules {
                // SAFETY: Modules are only needed while creating the pipeline.
                unsafe { device.destroy_shader_module(module, None) };
            }
        };
        if let Err(err) = created {
            destroy_modules(&modules);
            return Err(err);
        }

        let stages: Vec<_> = modules
            .iter()
            .zip(&entry_names)
            .map(|(&(stage, module), name)| {
                vk::PipelineShaderStageCreateInfo::default()
                    .stage(stage)
                    .module(module)
                    .name(name)
            })
            .collect();

        let mut bindings = Vec::new();
        let mut attributes = Vec::new();
        for (slot, layout) in (0u32..).zip(desc.vertex_buffers) {
            bindings.push(
                vk::VertexInputBindingDescription::default()
                    .binding(slot)
                    .stride(layout.stride)
                    .input_rate(match layout.step_mode {
                        VertexStepMode::Vertex => vk::VertexInputRate::VERTEX,
                        VertexStepMode::Instance => vk::VertexInputRate::INSTANCE,
                    }),
            );
            for attribute in layout.attributes {
                attributes.push(
                    vk::VertexInputAttributeDescription::default()
                        .location(attribute.location)
                        .binding(slot)
                        .format(convert::vertex_format(attribute.format))
                        .offset(attribute.offset),
                );
            }
        }
        let vertex_input = vk::PipelineVertexInputStateCreateInfo::default()
            .vertex_binding_descriptions(&bindings)
            .vertex_attribute_descriptions(&attributes);
        let input_assembly = vk::PipelineInputAssemblyStateCreateInfo::default()
            .topology(convert::topology(desc.topology));
        let viewport = vk::PipelineViewportStateCreateInfo::default()
            .viewport_count(1)
            .scissor_count(1);
        let rasterization = vk::PipelineRasterizationStateCreateInfo::default()
            .polygon_mode(vk::PolygonMode::FILL)
            .cull_mode(convert::cull_mode(desc.cull_mode))
            .front_face(convert::front_face(desc.front_face))
            .line_width(1.0);
        let multisample = vk::PipelineMultisampleStateCreateInfo::default()
            .rasterization_samples(vk::SampleCountFlags::TYPE_1);
        let depth_state = desc.depth.map(|depth| {
            vk::PipelineDepthStencilStateCreateInfo::default()
                .depth_test_enable(true)
                .depth_write_enable(depth.write)
                .depth_compare_op(convert::compare_op(depth.compare))
        });
        let blend_attachments: Vec<_> = desc
            .color_targets
            .iter()
            .map(|target| convert::blend(target.blend))
            .collect();
        let blend =
            vk::PipelineColorBlendStateCreateInfo::default().attachments(&blend_attachments);
        let dynamic_states = [vk::DynamicState::VIEWPORT, vk::DynamicState::SCISSOR];
        let dynamic = vk::PipelineDynamicStateCreateInfo::default().dynamic_states(&dynamic_states);
        let color_formats: Vec<_> = desc
            .color_targets
            .iter()
            .map(|target| convert::format(target.format))
            .collect();
        let mut rendering = vk::PipelineRenderingCreateInfo::default()
            .color_attachment_formats(&color_formats)
            .depth_attachment_format(
                desc.depth
                    .map_or(vk::Format::UNDEFINED, |depth| convert::format(depth.format)),
            );

        let mut info = vk::GraphicsPipelineCreateInfo::default()
            .stages(&stages)
            .vertex_input_state(&vertex_input)
            .input_assembly_state(&input_assembly)
            .viewport_state(&viewport)
            .rasterization_state(&rasterization)
            .multisample_state(&multisample)
            .color_blend_state(&blend)
            .dynamic_state(&dynamic)
            .layout(self.bindless.pipeline_layout)
            .push_next(&mut rendering);
        if let Some(depth_state) = &depth_state {
            info = info.depth_stencil_state(depth_state);
        }
        // SAFETY: Every pointer in `info` refers to data that lives until the
        // end of this call, and the layout is the device's bindless layout.
        let result =
            unsafe { device.create_graphics_pipelines(vk::PipelineCache::null(), &[info], None) };
        destroy_modules(&modules);
        let pipeline = result.map_err(|(_, err)| crate::Error::from(err))?[0];
        self.context.set_object_name(pipeline, desc.label);
        Ok(self
            .pipelines
            .insert((pipeline, vk::PipelineBindPoint::GRAPHICS)))
    }

    fn create_compute_pipeline(&mut self, desc: &ComputePipelineDesc<'_>) -> Result<Pipeline> {
        let device = self.context.device();
        let words =
            ash::util::read_spv(&mut Cursor::new(desc.shader.module.spirv)).map_err(|err| {
                RhiError::InvalidUsage(format!("`{}`: invalid SPIR-V: {err}", desc.label))
            })?;
        let name = CString::new(desc.shader.entry_point)
            .map_err(|_| RhiError::InvalidUsage("entry point name contains NUL".to_owned()))?;
        let info = vk::ShaderModuleCreateInfo::default().code(&words);
        // SAFETY: `words` is SPIR-V with a valid header; the driver validates
        // the rest.
        let module =
            unsafe { device.create_shader_module(&info, None) }.map_err(crate::Error::from)?;
        let info = vk::ComputePipelineCreateInfo::default()
            .stage(
                vk::PipelineShaderStageCreateInfo::default()
                    .stage(vk::ShaderStageFlags::COMPUTE)
                    .module(module)
                    .name(&name),
            )
            .layout(self.bindless.pipeline_layout);
        // SAFETY: Every pointer in `info` refers to data that lives until the
        // end of this call, and the layout is the device's bindless layout.
        let result =
            unsafe { device.create_compute_pipelines(vk::PipelineCache::null(), &[info], None) };
        // SAFETY: The module is only needed while creating the pipeline.
        unsafe { device.destroy_shader_module(module, None) };
        let pipeline = result.map_err(|(_, err)| crate::Error::from(err))?[0];
        self.context.set_object_name(pipeline, desc.label);
        Ok(self
            .pipelines
            .insert((pipeline, vk::PipelineBindPoint::COMPUTE)))
    }

    fn destroy_buffer(&mut self, buffer: Buffer) {
        self.defer(Garbage::Buffer(buffer));
    }

    fn destroy_texture(&mut self, texture: Texture) {
        if self.backbuffers.contains(&texture) {
            log::warn!("ignoring destroy_texture on a swapchain image");
            return;
        }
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
        let entry = self
            .textures
            .get(texture)
            .unwrap_or_else(|| panic!("unknown texture {texture:?}"));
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
        let entry = self
            .buffers
            .get(buffer)
            .unwrap_or_else(|| panic!("unknown buffer {buffer:?}"));
        assert!(
            entry.desc.usage.contains(BufferUsage::STORAGE),
            "{buffer:?} was not created with BufferUsage::STORAGE"
        );
        buffer.index()
    }

    fn write_buffer(&mut self, buffer: Buffer, offset: u64, data: &[u8]) -> Result<()> {
        let entry = self
            .buffers
            .get_mut(buffer)
            .ok_or_else(|| RhiError::InvalidUsage(format!("unknown buffer {buffer:?}")))?;
        let size = entry.desc.size;
        let mapped = entry
            .allocation
            .as_mut()
            .and_then(|allocation| allocation.mapped_slice_mut())
            .ok_or_else(|| {
                RhiError::InvalidUsage(format!("{buffer:?} is not mapped (use CpuToGpu memory)"))
            })?;
        let start = usize::try_from(offset)
            .ok()
            .filter(|start| offset + data.len() as u64 <= size && *start <= mapped.len())
            .ok_or_else(|| {
                RhiError::InvalidUsage(format!(
                    "write of {} bytes at {offset} exceeds {buffer:?} ({size} bytes)",
                    data.len()
                ))
            })?;
        mapped[start..start + data.len()].copy_from_slice(data);
        Ok(())
    }

    fn upload_buffer(&mut self, buffer: Buffer, offset: u64, data: &[u8]) -> Result<()> {
        let dst = self.buffer_entry(buffer)?;
        if offset + data.len() as u64 > dst.desc.size {
            return Err(RhiError::InvalidUsage(format!(
                "upload of {} bytes at {offset} exceeds {buffer:?}",
                data.len()
            )));
        }
        if data.is_empty() {
            return Ok(());
        }
        let staging_desc = BufferDesc {
            size: data.len() as u64,
            usage: BufferUsage::TRANSFER_SRC,
            memory: MemoryLocation::CpuToGpu,
        };
        let staging = self.create_buffer(&staging_desc, "upload staging")?;
        let result = self.write_buffer(staging, 0, data).and_then(|()| {
            self.immediate(|cmd| {
                cmd.copy_buffer_raw(staging, 0, buffer, offset, data.len() as u64);
                cmd.transfer_write_barrier();
            })
        });
        if let Some(entry) = self.buffers.remove(staging) {
            self.free_buffer_entry(entry);
        }
        result
    }

    fn upload_texture(
        &mut self,
        texture: Texture,
        data: &[u8],
        final_access: Access,
    ) -> Result<()> {
        let desc = self.texture_entry(texture)?.desc;
        let mut offsets = Vec::new();
        let mut total = 0u64;
        for mip in 0..desc.mip_levels {
            offsets.push(total);
            let width = (desc.width >> mip).max(1);
            let height = (desc.height >> mip).max(1);
            total += desc.format.level_size(width, height);
        }
        if data.len() as u64 != total {
            return Err(RhiError::InvalidUsage(format!(
                "texture upload has {} bytes, {texture:?} needs {total}",
                data.len()
            )));
        }
        let staging_desc = BufferDesc {
            size: total,
            usage: BufferUsage::TRANSFER_SRC,
            memory: MemoryLocation::CpuToGpu,
        };
        let staging = self.create_buffer(&staging_desc, "texture staging")?;
        let result = self.write_buffer(staging, 0, data).and_then(|()| {
            self.immediate(|cmd| {
                use tessaly_rhi::CommandList;
                cmd.barriers(
                    &[tessaly_rhi::TextureBarrier {
                        texture,
                        before: Access::Undefined,
                        after: Access::TransferDst,
                    }],
                    &[],
                );
                for (mip, &offset) in (0u32..).zip(&offsets) {
                    cmd.copy_buffer_to_texture(staging, offset, texture, mip);
                }
                if desc.format.is_compressed()
                    && !matches!(final_access, Access::TransferDst | Access::Undefined)
                {
                    cmd.legacy_upload_transition(texture, final_access);
                    return;
                }
                cmd.barriers(
                    &[tessaly_rhi::TextureBarrier {
                        texture,
                        before: Access::TransferDst,
                        after: final_access,
                    }],
                    &[],
                );
            })
        });
        if let Some(entry) = self.buffers.remove(staging) {
            self.free_buffer_entry(entry);
        }
        result
    }

    fn read_texture(&mut self, texture: Texture, current: Access) -> Result<Vec<u8>> {
        if current == Access::Undefined {
            return Err(RhiError::InvalidUsage(
                "cannot read a texture whose contents are undefined".to_owned(),
            ));
        }
        let desc = self.texture_entry(texture)?.desc;
        if desc.format.is_compressed() {
            return Err(RhiError::InvalidUsage(format!(
                "cannot read back {texture:?}: {:?} is compressed",
                desc.format
            )));
        }
        let size = desc.format.level_size(desc.width, desc.height);
        let readback_desc = BufferDesc {
            size,
            usage: BufferUsage::TRANSFER_DST,
            memory: MemoryLocation::GpuToCpu,
        };
        let readback = self.create_buffer(&readback_desc, "texture readback")?;
        let result = self.immediate(|cmd| {
            use tessaly_rhi::CommandList;
            cmd.barriers(
                &[tessaly_rhi::TextureBarrier {
                    texture,
                    before: current,
                    after: Access::TransferSrc,
                }],
                &[],
            );
            cmd.copy_texture_to_buffer(texture, 0, readback, 0);
            cmd.barriers(
                &[tessaly_rhi::TextureBarrier {
                    texture,
                    before: Access::TransferSrc,
                    after: current,
                }],
                &[],
            );
            cmd.host_read_barrier();
        });
        let data = result.and_then(|()| {
            self.buffers
                .get(readback)
                .and_then(|entry| entry.allocation.as_ref())
                .and_then(|allocation| allocation.mapped_slice())
                .map(|mapped| mapped[..size as usize].to_vec())
                .ok_or_else(|| RhiError::Backend("readback buffer is not mapped".to_owned()))
        });
        if let Some(entry) = self.buffers.remove(readback) {
            self.free_buffer_entry(entry);
        }
        data
    }

    fn read_buffer(
        &mut self,
        buffer: Buffer,
        offset: u64,
        size: u64,
        current: Access,
    ) -> Result<Vec<u8>> {
        let entry = self
            .buffers
            .get(buffer)
            .ok_or_else(|| RhiError::InvalidUsage(format!("unknown buffer {buffer:?}")))?;
        if offset
            .checked_add(size)
            .is_none_or(|end| end > entry.desc.size)
        {
            return Err(RhiError::InvalidUsage(format!(
                "read of {size} bytes at {offset} exceeds {buffer:?} ({} bytes)",
                entry.desc.size
            )));
        }
        if size == 0 {
            return Ok(Vec::new());
        }
        let readback_desc = BufferDesc {
            size,
            usage: BufferUsage::TRANSFER_DST,
            memory: MemoryLocation::GpuToCpu,
        };
        let readback = self.create_buffer(&readback_desc, "buffer readback")?;
        let result = self.immediate(|cmd| {
            use tessaly_rhi::CommandList;
            let barrier = |before, after| tessaly_rhi::BufferBarrier {
                buffer,
                before,
                after,
            };
            cmd.barriers(&[], &[barrier(current, Access::TransferSrc)]);
            cmd.copy_buffer(buffer, offset, readback, 0, size);
            cmd.barriers(&[], &[barrier(Access::TransferSrc, current)]);
            cmd.host_read_barrier();
        });
        let data = result.and_then(|()| {
            self.buffers
                .get(readback)
                .and_then(|entry| entry.allocation.as_ref())
                .and_then(|allocation| allocation.mapped_slice())
                .map(|mapped| mapped[..size as usize].to_vec())
                .ok_or_else(|| RhiError::Backend("readback buffer is not mapped".to_owned()))
        });
        if let Some(entry) = self.buffers.remove(readback) {
            self.free_buffer_entry(entry);
        }
        data
    }

    fn run_now(&mut self, record: &mut dyn FnMut(&mut dyn tessaly_rhi::CommandList)) -> Result<()> {
        self.immediate(|cmd| record(cmd))
    }

    fn begin_frame(&mut self) -> Result<Option<Frame>> {
        assert!(
            self.recording.is_none(),
            "begin_frame called while a frame is being recorded"
        );
        if self.swapchain.is_some()
            && (self.window_extent.width == 0 || self.window_extent.height == 0)
        {
            return Ok(None);
        }

        let n = u64::from(FRAMES_IN_FLIGHT);
        let slot = (self.frame_number % n) as usize;
        if self.frame_number >= n {
            // Wait until the GPU finished the frame that last used this slot.
            self.wait_timeline(self.frame_number + 1 - n)?;
        }
        self.retire_garbage()?;
        self.resolve_timings(slot)?;

        let image_available = self.frames[slot].image_available;
        let image = if self.swapchain.is_some() {
            if self.swapchain_dirty {
                self.recreate_swapchain()?;
            }
            let mut image = self.swapchain.as_ref().and_then(|swapchain| {
                swapchain
                    .acquire(image_available)
                    .map_err(|err| log::error!("acquire failed: {err}"))
                    .ok()
                    .flatten()
            });
            if image.is_none() {
                self.recreate_swapchain()?;
                image = self
                    .swapchain
                    .as_ref()
                    .map(|swapchain| swapchain.acquire(image_available))
                    .transpose()?
                    .flatten();
            }
            match image {
                Some(image) => Some(image),
                None => return Ok(None),
            }
        } else {
            None
        };

        let FrameSlot { pool, cmd, .. } = self.frames[slot];
        let device = self.context.device();
        // SAFETY: The timeline wait above guarantees that the GPU finished
        // the previous use of this slot's command buffer.
        unsafe {
            device
                .reset_command_pool(pool, vk::CommandPoolResetFlags::empty())
                .map_err(crate::Error::from)?;
            device
                .begin_command_buffer(
                    cmd,
                    &vk::CommandBufferBeginInfo::default()
                        .flags(vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT),
                )
                .map_err(crate::Error::from)?;
            for bind_point in [
                vk::PipelineBindPoint::GRAPHICS,
                vk::PipelineBindPoint::COMPUTE,
            ] {
                device.cmd_bind_descriptor_sets(
                    cmd,
                    bind_point,
                    self.bindless.pipeline_layout,
                    0,
                    &[self.bindless.set],
                    &[],
                );
            }
        }
        if let Some(queries) = &self.frames[slot].queries {
            // SAFETY: The pool belongs to this slot, whose previous frame the
            // GPU has finished, and no rendering is in progress.
            unsafe {
                device.cmd_reset_query_pool(cmd, queries.pool, 0, MAX_QUERIES);
                if let Some(query) = queries.regions.borrow_mut().begin("frame") {
                    device.cmd_write_timestamp2(
                        cmd,
                        vk::PipelineStageFlags2::ALL_COMMANDS,
                        queries.pool,
                        query,
                    );
                }
            }
        }

        let backbuffer = image.map(|image| self.backbuffers[image.index as usize]);
        self.recording = Some(Recording { slot, image });
        Ok(Some(Frame {
            number: self.frame_number,
            backbuffer,
        }))
    }

    fn command_list(&mut self) -> VulkanCommandList<'_> {
        let slot = self
            .recording
            .as_ref()
            .expect("command_list called outside begin_frame/end_frame")
            .slot;
        let cmd = self.frames[slot].cmd;
        VulkanCommandList::with_timing(self, cmd, self.frames[slot].queries.as_ref())
    }

    fn end_frame(&mut self) -> Result<()> {
        let recording = self
            .recording
            .take()
            .expect("end_frame called without begin_frame");
        let slot = &self.frames[recording.slot];
        let device = self.context.device();
        let signal_value = self.frame_number + 1;

        let mut waits = Vec::new();
        let mut signals = vec![
            vk::SemaphoreSubmitInfo::default()
                .semaphore(self.timeline)
                .value(signal_value)
                .stage_mask(vk::PipelineStageFlags2::ALL_COMMANDS),
        ];
        if let Some(image) = &recording.image {
            waits.push(
                vk::SemaphoreSubmitInfo::default()
                    .semaphore(slot.image_available)
                    .stage_mask(vk::PipelineStageFlags2::ALL_COMMANDS),
            );
            signals.push(
                vk::SemaphoreSubmitInfo::default()
                    .semaphore(image.render_finished)
                    .stage_mask(vk::PipelineStageFlags2::ALL_COMMANDS),
            );
        }
        let cmds = [vk::CommandBufferSubmitInfo::default().command_buffer(slot.cmd)];
        let submit = vk::SubmitInfo2::default()
            .wait_semaphore_infos(&waits)
            .command_buffer_infos(&cmds)
            .signal_semaphore_infos(&signals);
        if let Some(queries) = &slot.queries {
            // Close the frame and any region left open.
            while let Some(query) = queries.regions.borrow_mut().end() {
                // SAFETY: The query was reset at the start of the frame and
                // is written once.
                unsafe {
                    device.cmd_write_timestamp2(
                        slot.cmd,
                        vk::PipelineStageFlags2::ALL_COMMANDS,
                        queries.pool,
                        query,
                    );
                }
            }
        }
        // SAFETY: The command buffer was recorded in this frame, the acquire
        // semaphore is signaled by the acquire in `begin_frame`, and the
        // timeline value increases monotonically.
        unsafe {
            device
                .end_command_buffer(slot.cmd)
                .map_err(crate::Error::from)?;
            device
                .queue_submit2(self.context.queue(), &[submit], vk::Fence::null())
                .map_err(crate::Error::from)?;
        }
        self.frame_number = signal_value;

        if let (Some(image), Some(swapchain)) = (&recording.image, &self.swapchain)
            && swapchain.present(image)?
        {
            self.swapchain_dirty = true;
        }
        Ok(())
    }

    fn resize(&mut self, width: u32, height: u32) {
        let extent = vk::Extent2D { width, height };
        if extent != self.window_extent {
            self.window_extent = extent;
            self.swapchain_dirty = true;
        }
    }

    fn wait_idle(&mut self) -> Result<()> {
        // SAFETY: Waiting for idle has no preconditions on a valid device.
        unsafe { self.context.device().device_wait_idle() }.map_err(crate::Error::from)?;
        Ok(())
    }
}

impl Drop for VulkanDevice {
    fn drop(&mut self) {
        // SAFETY: Waiting for idle has no preconditions on a valid device.
        if let Err(err) = unsafe { self.context.device().device_wait_idle() } {
            log::error!("device_wait_idle failed during shutdown: {err}");
        }
        for (_, garbage) in std::mem::take(&mut self.garbage) {
            self.free_garbage(garbage);
        }
        self.backbuffers.clear();
        for entry in self.textures.drain() {
            self.free_texture_entry(entry);
        }
        for entry in self.buffers.drain() {
            self.free_buffer_entry(entry);
        }
        let device = self.context.device().clone();
        // SAFETY: The device is idle, so none of these objects is in use.
        unsafe {
            for sampler in self.samplers.drain() {
                device.destroy_sampler(sampler, None);
            }
            for (pipeline, _) in self.pipelines.drain() {
                device.destroy_pipeline(pipeline, None);
            }
            for frame in self.frames.drain(..) {
                device.destroy_semaphore(frame.image_available, None);
                if let Some(queries) = frame.queries {
                    device.destroy_query_pool(queries.pool, None);
                }
                device.destroy_command_pool(frame.pool, None);
            }
            device.destroy_semaphore(self.timeline, None);
            device.destroy_fence(self.immediate.fence, None);
            device.destroy_command_pool(self.immediate.pool, None);
        }
        self.bindless.destroy(&self.context);
        // The swapchain and allocator must go before the context destroys
        // the device.
        self.swapchain = None;
        self.allocator = None;
    }
}

fn create_command_buffer(context: &Context) -> Result<(vk::CommandPool, vk::CommandBuffer)> {
    let device = context.device();
    let pool_info = vk::CommandPoolCreateInfo::default()
        .flags(vk::CommandPoolCreateFlags::TRANSIENT)
        .queue_family_index(context.queue_family());
    // SAFETY: The queue family index comes from the context.
    let pool =
        unsafe { device.create_command_pool(&pool_info, None) }.map_err(crate::Error::from)?;
    let alloc_info = vk::CommandBufferAllocateInfo::default()
        .command_pool(pool)
        .level(vk::CommandBufferLevel::PRIMARY)
        .command_buffer_count(1);
    // SAFETY: `pool` was just created on this device.
    let cmd =
        unsafe { device.allocate_command_buffers(&alloc_info) }.map_err(crate::Error::from)?[0];
    Ok((pool, cmd))
}
