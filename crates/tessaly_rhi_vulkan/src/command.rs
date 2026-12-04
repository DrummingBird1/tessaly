//! The Vulkan implementation of [`tessaly_rhi::CommandList`].

use std::ffi::CString;
use std::ops::Range;

use ash::vk;
use tessaly_rhi::{
    Access, Buffer, BufferBarrier, ColorAttachment, CommandList, IndexFormat, LoadOp,
    PUSH_CONSTANT_SIZE, Pipeline, RenderingDesc, StoreOp, Texture, TextureBarrier,
};

use crate::convert;
use crate::device::{BufferEntry, TextureEntry, VulkanDevice};
use crate::timing::FrameQueries;

/// Records commands into a Vulkan command buffer.
pub struct VulkanCommandList<'a> {
    device: &'a VulkanDevice,
    cmd: vk::CommandBuffer,
    /// Where named regions are timed: set for frame command buffers.
    timing: Option<&'a FrameQueries>,
}

impl std::fmt::Debug for VulkanCommandList<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("VulkanCommandList")
            .field("cmd", &self.cmd)
            .finish_non_exhaustive()
    }
}

impl<'a> VulkanCommandList<'a> {
    pub(crate) fn new(device: &'a VulkanDevice, cmd: vk::CommandBuffer) -> Self {
        Self {
            device,
            cmd,
            timing: None,
        }
    }

    /// A command list whose named regions write timestamps to `timing`.
    pub(crate) fn with_timing(
        device: &'a VulkanDevice,
        cmd: vk::CommandBuffer,
        timing: Option<&'a FrameQueries>,
    ) -> Self {
        Self {
            device,
            cmd,
            timing,
        }
    }

    fn write_timestamp(&self, query: Option<u32>) {
        if let (Some(timing), Some(query)) = (self.timing, query) {
            // SAFETY: The pool was reset at the start of the frame, and each
            // query is written once per frame.
            unsafe {
                self.raw_device().cmd_write_timestamp2(
                    self.cmd,
                    vk::PipelineStageFlags2::ALL_COMMANDS,
                    timing.pool,
                    query,
                );
            }
        }
    }

    /// The raw command buffer, for recording Vulkan commands the RHI does not
    /// cover yet.
    pub fn raw(&self) -> vk::CommandBuffer {
        self.cmd
    }

    fn texture(&self, texture: Texture) -> &'a TextureEntry {
        self.device
            .textures
            .get(texture)
            .unwrap_or_else(|| panic!("unknown or destroyed texture {texture:?}"))
    }

    fn buffer(&self, buffer: Buffer) -> &'a BufferEntry {
        self.device
            .buffers
            .get(buffer)
            .unwrap_or_else(|| panic!("unknown or destroyed buffer {buffer:?}"))
    }

    fn raw_device(&self) -> &'a ash::Device {
        self.device.context.device()
    }

    pub(crate) fn copy_buffer_raw(
        &mut self,
        src: Buffer,
        src_offset: u64,
        dst: Buffer,
        dst_offset: u64,
        size: u64,
    ) {
        let region = [vk::BufferCopy {
            src_offset,
            dst_offset,
            size,
        }];
        // SAFETY: Both buffers are live buffers of this device, and the
        // caller checked the ranges.
        unsafe {
            self.raw_device().cmd_copy_buffer(
                self.cmd,
                self.buffer(src).buffer,
                self.buffer(dst).buffer,
                &region,
            );
        }
    }

    /// Makes transfer writes visible to every later command.
    pub(crate) fn transfer_write_barrier(&mut self) {
        let barrier = [vk::MemoryBarrier2::default()
            .src_stage_mask(vk::PipelineStageFlags2::ALL_TRANSFER)
            .src_access_mask(vk::AccessFlags2::TRANSFER_WRITE)
            .dst_stage_mask(vk::PipelineStageFlags2::ALL_COMMANDS)
            .dst_access_mask(vk::AccessFlags2::MEMORY_READ | vk::AccessFlags2::MEMORY_WRITE)];
        // SAFETY: A global memory barrier has no resource preconditions.
        unsafe {
            self.raw_device().cmd_pipeline_barrier2(
                self.cmd,
                &vk::DependencyInfo::default().memory_barriers(&barrier),
            );
        }
    }

    /// Moves `texture` out of the transfer-destination layout after an upload
    /// with a Vulkan 1.0 `vkCmdPipelineBarrier`. Drivers that emulate
    /// compressed formats the GPU lacks, such as the Android emulator's
    /// (gfxstream) for ASTC on desktop GPUs, decompress at this transition
    /// but do not recognize the synchronization2 form.
    pub(crate) fn legacy_upload_transition(&mut self, texture: Texture, after: Access) {
        let entry = self.texture(texture);
        let after = convert::access(after);
        // Only bits that exist in the Vulkan 1.0 flags may be passed on.
        let access = vk::AccessFlags::from_raw(
            u32::try_from(after.access.as_raw()).expect("access flag beyond Vulkan 1.0"),
        );
        let barrier = [vk::ImageMemoryBarrier::default()
            .src_access_mask(vk::AccessFlags::TRANSFER_WRITE)
            .dst_access_mask(access)
            .old_layout(vk::ImageLayout::TRANSFER_DST_OPTIMAL)
            .new_layout(after.layout)
            .src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
            .dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
            .image(entry.image)
            .subresource_range(vk::ImageSubresourceRange {
                aspect_mask: convert::aspect(entry.desc.format),
                base_mip_level: 0,
                level_count: vk::REMAINING_MIP_LEVELS,
                base_array_layer: 0,
                layer_count: vk::REMAINING_ARRAY_LAYERS,
            })];
        // SAFETY: The texture is live and, as the caller guarantees, in the
        // transfer-destination layout after the copies recorded before.
        unsafe {
            self.raw_device().cmd_pipeline_barrier(
                self.cmd,
                vk::PipelineStageFlags::TRANSFER,
                vk::PipelineStageFlags::ALL_COMMANDS,
                vk::DependencyFlags::empty(),
                &[],
                &[],
                &barrier,
            );
        }
    }

    /// Makes transfer writes visible to the host.
    pub(crate) fn host_read_barrier(&mut self) {
        let barrier = [vk::MemoryBarrier2::default()
            .src_stage_mask(vk::PipelineStageFlags2::ALL_TRANSFER)
            .src_access_mask(vk::AccessFlags2::TRANSFER_WRITE)
            .dst_stage_mask(vk::PipelineStageFlags2::HOST)
            .dst_access_mask(vk::AccessFlags2::HOST_READ)];
        // SAFETY: A global memory barrier has no resource preconditions.
        unsafe {
            self.raw_device().cmd_pipeline_barrier2(
                self.cmd,
                &vk::DependencyInfo::default().memory_barriers(&barrier),
            );
        }
    }

    fn color_attachment(&self, attachment: &ColorAttachment) -> vk::RenderingAttachmentInfo<'a> {
        let (load_op, clear) = match attachment.load {
            LoadOp::Load => (vk::AttachmentLoadOp::LOAD, [0.0; 4]),
            LoadOp::Clear(color) => (vk::AttachmentLoadOp::CLEAR, color),
            LoadOp::DontCare => (vk::AttachmentLoadOp::DONT_CARE, [0.0; 4]),
        };
        vk::RenderingAttachmentInfo::default()
            .image_view(self.texture(attachment.texture).view)
            .image_layout(vk::ImageLayout::ATTACHMENT_OPTIMAL)
            .load_op(load_op)
            .store_op(store_op(attachment.store))
            .clear_value(vk::ClearValue {
                color: vk::ClearColorValue { float32: clear },
            })
    }
}

fn store_op(op: StoreOp) -> vk::AttachmentStoreOp {
    match op {
        StoreOp::Store => vk::AttachmentStoreOp::STORE,
        StoreOp::DontCare => vk::AttachmentStoreOp::DONT_CARE,
    }
}

fn mip_extent(size: u32, mip: u32) -> u32 {
    (size >> mip).max(1)
}

impl CommandList for VulkanCommandList<'_> {
    fn barriers(&mut self, textures: &[TextureBarrier], buffers: &[BufferBarrier]) {
        let image_barriers: Vec<_> = textures
            .iter()
            .map(|barrier| {
                let entry = self.texture(barrier.texture);
                let before = convert::access(barrier.before);
                let after = convert::access(barrier.after);
                vk::ImageMemoryBarrier2::default()
                    .src_stage_mask(before.stages)
                    .src_access_mask(convert::write_access(before.access))
                    .dst_stage_mask(after.stages)
                    .dst_access_mask(after.access)
                    .old_layout(before.layout)
                    .new_layout(after.layout)
                    .image(entry.image)
                    .subresource_range(vk::ImageSubresourceRange {
                        aspect_mask: convert::aspect(entry.desc.format),
                        base_mip_level: 0,
                        level_count: vk::REMAINING_MIP_LEVELS,
                        base_array_layer: 0,
                        layer_count: 1,
                    })
            })
            .collect();
        let buffer_barriers: Vec<_> = buffers
            .iter()
            .map(|barrier| {
                let before = convert::access(barrier.before);
                let after = convert::access(barrier.after);
                vk::BufferMemoryBarrier2::default()
                    .src_stage_mask(before.stages)
                    .src_access_mask(convert::write_access(before.access))
                    .dst_stage_mask(after.stages)
                    .dst_access_mask(after.access)
                    .buffer(self.buffer(barrier.buffer).buffer)
                    .offset(0)
                    .size(vk::WHOLE_SIZE)
            })
            .collect();
        if image_barriers.is_empty() && buffer_barriers.is_empty() {
            return;
        }
        let info = vk::DependencyInfo::default()
            .image_memory_barriers(&image_barriers)
            .buffer_memory_barriers(&buffer_barriers);
        // SAFETY: Every barrier names a live resource of this device, and the
        // caller states the resources' current accesses.
        unsafe { self.raw_device().cmd_pipeline_barrier2(self.cmd, &info) };
    }

    fn begin_rendering(&mut self, desc: &RenderingDesc<'_>) {
        let colors: Vec<_> = desc
            .color
            .iter()
            .map(|attachment| self.color_attachment(attachment))
            .collect();
        let depth = desc.depth.map(|attachment| {
            let (load_op, clear) = match attachment.load {
                LoadOp::Load => (vk::AttachmentLoadOp::LOAD, 1.0),
                LoadOp::Clear(depth) => (vk::AttachmentLoadOp::CLEAR, depth),
                LoadOp::DontCare => (vk::AttachmentLoadOp::DONT_CARE, 1.0),
            };
            vk::RenderingAttachmentInfo::default()
                .image_view(self.texture(attachment.texture).view)
                .image_layout(vk::ImageLayout::ATTACHMENT_OPTIMAL)
                .load_op(load_op)
                .store_op(store_op(attachment.store))
                .clear_value(vk::ClearValue {
                    depth_stencil: vk::ClearDepthStencilValue {
                        depth: clear,
                        stencil: 0,
                    },
                })
        });
        let first = desc
            .color
            .first()
            .map(|attachment| attachment.texture)
            .or(desc.depth.map(|attachment| attachment.texture))
            .expect("begin_rendering needs at least one attachment");
        let size = self.texture(first).desc;
        let extent = vk::Extent2D {
            width: size.width,
            height: size.height,
        };
        let mut info = vk::RenderingInfo::default()
            .render_area(vk::Rect2D {
                offset: vk::Offset2D::default(),
                extent,
            })
            .layer_count(1)
            .color_attachments(&colors);
        if let Some(depth) = &depth {
            info = info.depth_attachment(depth);
        }
        // Clip space is y-up: the negative height flips Vulkan's y-down
        // viewport (core since Vulkan 1.1).
        let viewport = vk::Viewport {
            x: 0.0,
            y: extent.height as f32,
            width: extent.width as f32,
            height: -(extent.height as f32),
            min_depth: 0.0,
            max_depth: 1.0,
        };
        let device = self.raw_device();
        // SAFETY: The attachments are live textures of this device in the
        // attachment layout, which the render graph guarantees.
        unsafe {
            device.cmd_begin_rendering(self.cmd, &info);
            device.cmd_set_viewport(self.cmd, 0, &[viewport]);
            device.cmd_set_scissor(
                self.cmd,
                0,
                &[vk::Rect2D {
                    offset: vk::Offset2D::default(),
                    extent,
                }],
            );
        }
    }

    fn set_viewport(&mut self, x: u32, y: u32, width: u32, height: u32) {
        // Flipped like the viewport set by `begin_rendering`, so clip space
        // stays y-up inside the rectangle.
        let viewport = vk::Viewport {
            x: x as f32,
            y: (y + height) as f32,
            width: width as f32,
            height: -(height as f32),
            min_depth: 0.0,
            max_depth: 1.0,
        };
        let scissor = vk::Rect2D {
            offset: vk::Offset2D {
                x: x as i32,
                y: y as i32,
            },
            extent: vk::Extent2D { width, height },
        };
        let device = self.raw_device();
        // SAFETY: Viewport and scissor are dynamic states of every pipeline
        // this device creates; setting them has no other requirements.
        unsafe {
            device.cmd_set_viewport(self.cmd, 0, &[viewport]);
            device.cmd_set_scissor(self.cmd, 0, &[scissor]);
        }
    }

    fn set_scissor(&mut self, x: u32, y: u32, width: u32, height: u32) {
        let scissor = vk::Rect2D {
            offset: vk::Offset2D {
                x: x.min(i32::MAX as u32) as i32,
                y: y.min(i32::MAX as u32) as i32,
            },
            extent: vk::Extent2D { width, height },
        };
        // SAFETY: The scissor is a dynamic state of every pipeline this
        // device creates; a non-negative offset is all Vulkan requires.
        unsafe { self.raw_device().cmd_set_scissor(self.cmd, 0, &[scissor]) };
    }

    fn end_rendering(&mut self) {
        // SAFETY: Rendering was begun on this command buffer.
        unsafe { self.raw_device().cmd_end_rendering(self.cmd) };
    }

    fn bind_pipeline(&mut self, pipeline: Pipeline) {
        let (raw, bind_point) = *self
            .device
            .pipelines
            .get(pipeline)
            .unwrap_or_else(|| panic!("unknown or destroyed pipeline {pipeline:?}"));
        // SAFETY: `raw` is a live pipeline of this device with this bind
        // point.
        unsafe {
            self.raw_device()
                .cmd_bind_pipeline(self.cmd, bind_point, raw);
        }
    }

    fn bind_vertex_buffer(&mut self, slot: u32, buffer: Buffer, offset: u64) {
        let raw = self.buffer(buffer).buffer;
        // SAFETY: `raw` is a live buffer of this device.
        unsafe {
            self.raw_device()
                .cmd_bind_vertex_buffers(self.cmd, slot, &[raw], &[offset]);
        }
    }

    fn bind_index_buffer(&mut self, buffer: Buffer, offset: u64, format: IndexFormat) {
        let raw = self.buffer(buffer).buffer;
        // SAFETY: `raw` is a live buffer of this device.
        unsafe {
            self.raw_device().cmd_bind_index_buffer(
                self.cmd,
                raw,
                offset,
                convert::index_type(format),
            );
        }
    }

    fn push_constants(&mut self, data: &[u8]) {
        assert!(
            data.len() as u32 <= PUSH_CONSTANT_SIZE && data.len().is_multiple_of(4),
            "push constants must be at most {PUSH_CONSTANT_SIZE} bytes and a multiple of 4"
        );
        // SAFETY: The range lies within the layout's push-constant range.
        unsafe {
            self.raw_device().cmd_push_constants(
                self.cmd,
                self.device.bindless.pipeline_layout,
                vk::ShaderStageFlags::ALL,
                0,
                data,
            );
        }
    }

    fn draw(&mut self, vertices: Range<u32>, instances: Range<u32>) {
        // SAFETY: Recording a draw has no memory-safety preconditions; the
        // validation layers check the bound state.
        unsafe {
            self.raw_device().cmd_draw(
                self.cmd,
                vertices.len() as u32,
                instances.len() as u32,
                vertices.start,
                instances.start,
            );
        }
    }

    fn draw_indexed(&mut self, indices: Range<u32>, base_vertex: i32, instances: Range<u32>) {
        // SAFETY: As in `draw`.
        unsafe {
            self.raw_device().cmd_draw_indexed(
                self.cmd,
                indices.len() as u32,
                instances.len() as u32,
                indices.start,
                base_vertex,
                instances.start,
            );
        }
    }

    fn dispatch(&mut self, x: u32, y: u32, z: u32) {
        // SAFETY: The caller bound a compute pipeline; the bindless
        // descriptor set is bound to the compute bind point for every frame.
        unsafe { self.raw_device().cmd_dispatch(self.cmd, x, y, z) };
    }

    fn copy_buffer(
        &mut self,
        src: Buffer,
        src_offset: u64,
        dst: Buffer,
        dst_offset: u64,
        size: u64,
    ) {
        assert!(
            src_offset + size <= self.buffer(src).desc.size
                && dst_offset + size <= self.buffer(dst).desc.size,
            "copy_buffer out of range"
        );
        self.copy_buffer_raw(src, src_offset, dst, dst_offset, size);
    }

    fn copy_buffer_to_texture(&mut self, src: Buffer, src_offset: u64, dst: Texture, mip: u32) {
        let texture = self.texture(dst);
        let region = [vk::BufferImageCopy::default()
            .buffer_offset(src_offset)
            .image_subresource(vk::ImageSubresourceLayers {
                aspect_mask: convert::aspect(texture.desc.format),
                mip_level: mip,
                base_array_layer: 0,
                layer_count: 1,
            })
            .image_extent(vk::Extent3D {
                width: mip_extent(texture.desc.width, mip),
                height: mip_extent(texture.desc.height, mip),
                depth: 1,
            })];
        // SAFETY: Both resources are live, and the texture is in the
        // transfer-destination layout as documented.
        unsafe {
            self.raw_device().cmd_copy_buffer_to_image(
                self.cmd,
                self.buffer(src).buffer,
                texture.image,
                vk::ImageLayout::TRANSFER_DST_OPTIMAL,
                &region,
            );
        }
    }

    fn copy_texture_to_buffer(&mut self, src: Texture, mip: u32, dst: Buffer, dst_offset: u64) {
        let texture = self.texture(src);
        let region = [vk::BufferImageCopy::default()
            .buffer_offset(dst_offset)
            .image_subresource(vk::ImageSubresourceLayers {
                aspect_mask: convert::aspect(texture.desc.format),
                mip_level: mip,
                base_array_layer: 0,
                layer_count: 1,
            })
            .image_extent(vk::Extent3D {
                width: mip_extent(texture.desc.width, mip),
                height: mip_extent(texture.desc.height, mip),
                depth: 1,
            })];
        // SAFETY: Both resources are live, and the texture is in the
        // transfer-source layout as documented.
        unsafe {
            self.raw_device().cmd_copy_image_to_buffer(
                self.cmd,
                texture.image,
                vk::ImageLayout::TRANSFER_SRC_OPTIMAL,
                self.buffer(dst).buffer,
                &region,
            );
        }
    }

    fn begin_debug_label(&mut self, name: &str) {
        let query = self
            .timing
            .and_then(|timing| timing.regions.borrow_mut().begin(name));
        self.write_timestamp(query);
        let Some(debug_utils) = self.device.context.debug_utils() else {
            return;
        };
        let Ok(name) = CString::new(name.replace('\0', "")) else {
            return;
        };
        let label = vk::DebugUtilsLabelEXT::default().label_name(&name);
        // SAFETY: The debug-utils extension is enabled when the loader exists.
        unsafe { debug_utils.cmd_begin_debug_utils_label(self.cmd, &label) };
    }

    fn end_debug_label(&mut self) {
        let query = self
            .timing
            .and_then(|timing| timing.regions.borrow_mut().end());
        self.write_timestamp(query);
        if let Some(debug_utils) = self.device.context.debug_utils() {
            // SAFETY: Paired with `begin_debug_label`.
            unsafe { debug_utils.cmd_end_debug_utils_label(self.cmd) };
        }
    }
}
