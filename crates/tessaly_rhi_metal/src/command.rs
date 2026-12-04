//! Command recording.
//!
//! A command list records into one Metal command buffer and opens encoders
//! as commands need them: a render encoder for each rendering pass, and
//! compute and blit encoders on demand outside rendering. Resources are
//! created with Metal's hazard tracking, so the RHI's barriers need no
//! commands; each encoder declares the resources that shaders reach through
//! the argument buffer with `useResources`, which also lets Metal track them.

use std::ffi::c_void;
use std::ops::Range;
use std::ptr::NonNull;

use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2_foundation::NSString;
use objc2_metal::*;
use tessaly_rhi::{
    Buffer, BufferBarrier, CommandList, IndexFormat, LoadOp, PUSH_CONSTANT_SIZE, Pipeline,
    RenderingDesc, StoreOp, Texture, TextureBarrier,
};

use crate::device::{
    BINDLESS_INDEX, MetalDevice, MtlBuffer, MtlCommandBuffer, PipelineEntry, VERTEX_BUFFER_BASE,
    row_bytes,
};

type RenderEncoder = ProtocolObject<dyn MTLRenderCommandEncoder>;
type ComputeEncoder = ProtocolObject<dyn MTLComputeCommandEncoder>;
type BlitEncoder = ProtocolObject<dyn MTLBlitCommandEncoder>;

enum Encoder {
    None,
    Render(Retained<RenderEncoder>),
    Compute(Retained<ComputeEncoder>),
    Blit(Retained<BlitEncoder>),
}

impl Encoder {
    fn as_command_encoder(&self) -> Option<&ProtocolObject<dyn MTLCommandEncoder>> {
        match self {
            Self::None => None,
            Self::Render(encoder) => Some(ProtocolObject::from_ref(&**encoder)),
            Self::Compute(encoder) => Some(ProtocolObject::from_ref(&**encoder)),
            Self::Blit(encoder) => Some(ProtocolObject::from_ref(&**encoder)),
        }
    }
}

struct IndexBinding {
    buffer: Retained<MtlBuffer>,
    offset: usize,
    format: MTLIndexType,
    size: usize,
}

/// Records commands into a Metal command buffer. Implements
/// [`tessaly_rhi::CommandList`].
pub struct MetalCommandList<'a> {
    device: &'a mut MetalDevice,
    command_buffer: Retained<MtlCommandBuffer>,
    encoder: Encoder,
    /// Debug labels pushed on the open encoder.
    encoder_labels: usize,
    labels: Vec<String>,
    pipeline: Option<Pipeline>,
    push: [u8; PUSH_CONSTANT_SIZE as usize],
    has_push: bool,
    index: Option<IndexBinding>,
    /// Size of the first attachment of the current rendering pass.
    target: (u32, u32),
}

impl std::fmt::Debug for MetalCommandList<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MetalCommandList")
            .field("pipeline", &self.pipeline)
            .finish_non_exhaustive()
    }
}

fn ns(text: &str) -> Retained<NSString> {
    NSString::from_str(text)
}

impl<'a> MetalCommandList<'a> {
    pub(crate) fn new(
        device: &'a mut MetalDevice,
        command_buffer: Retained<MtlCommandBuffer>,
    ) -> Self {
        Self {
            device,
            command_buffer,
            encoder: Encoder::None,
            encoder_labels: 0,
            labels: Vec::new(),
            pipeline: None,
            push: [0; PUSH_CONSTANT_SIZE as usize],
            has_push: false,
            index: None,
            target: (0, 0),
        }
    }

    /// The command buffer being recorded.
    pub fn raw(&self) -> &ProtocolObject<dyn MTLCommandBuffer> {
        &self.command_buffer
    }

    fn end_encoder(&mut self) {
        if let Some(encoder) = self.encoder.as_command_encoder() {
            for _ in 0..self.encoder_labels {
                encoder.popDebugGroup();
            }
            encoder.endEncoding();
        }
        self.encoder = Encoder::None;
        self.encoder_labels = 0;
    }

    /// Pushes the open debug labels on a new encoder.
    fn push_labels(&mut self) {
        if let Some(encoder) = self.encoder.as_command_encoder() {
            for label in &self.labels {
                encoder.pushDebugGroup(&ns(label));
            }
            self.encoder_labels = self.labels.len();
        }
    }

    fn resident(&mut self) -> (NonNull<NonNull<ProtocolObject<dyn MTLResource>>>, usize) {
        let resident = self.device.resident();
        let pointer = NonNull::new(resident.as_ptr().cast_mut()).unwrap_or(NonNull::dangling());
        (pointer, resident.len())
    }

    fn compute_encoder(&mut self) -> Retained<ComputeEncoder> {
        if let Encoder::Compute(encoder) = &self.encoder {
            return encoder.clone();
        }
        self.end_encoder();
        let encoder = self
            .command_buffer
            .computeCommandEncoder()
            .expect("could not create a compute encoder");
        let (resources, count) = self.resident();
        // SAFETY: The argument buffer and the resident resources belong to
        // the device and live while the command buffer runs; the resource
        // array holds `count` valid pointers.
        unsafe {
            encoder.setBuffer_offset_atIndex(Some(&self.device.bindless), 0, BINDLESS_INDEX);
            if count > 0 {
                encoder.useResources_count_usage(
                    resources,
                    count,
                    MTLResourceUsage::Read | MTLResourceUsage::Write,
                );
            }
        }
        self.encoder = Encoder::Compute(encoder.clone());
        self.push_labels();
        encoder
    }

    fn blit_encoder(&mut self) -> Retained<BlitEncoder> {
        if let Encoder::Blit(encoder) = &self.encoder {
            return encoder.clone();
        }
        self.end_encoder();
        let encoder = self
            .command_buffer
            .blitCommandEncoder()
            .expect("could not create a blit encoder");
        self.encoder = Encoder::Blit(encoder.clone());
        self.push_labels();
        encoder
    }

    fn render_encoder(&self) -> &RenderEncoder {
        match &self.encoder {
            Encoder::Render(encoder) => encoder,
            _ => panic!("draw commands must be recorded between begin_rendering and end_rendering"),
        }
    }

    /// Sets the bound graphics pipeline's state on the render encoder.
    fn apply_graphics_pipeline(&self) {
        let (Some(pipeline), Encoder::Render(encoder)) = (self.pipeline, &self.encoder) else {
            return;
        };
        if let Some(PipelineEntry::Graphics {
            state,
            depth,
            cull,
            winding,
            ..
        }) = self.device.pipelines.get(pipeline)
        {
            encoder.setRenderPipelineState(state);
            encoder.setDepthStencilState(Some(depth));
            encoder.setCullMode(*cull);
            encoder.setFrontFacingWinding(*winding);
        }
    }

    fn push_bytes(&self) -> NonNull<c_void> {
        NonNull::from(&self.push).cast()
    }

    /// Sets the push constants for a draw.
    fn apply_render_push(&self) {
        if !self.has_push {
            return;
        }
        let Some(PipelineEntry::Graphics { push, .. }) = self
            .pipeline
            .and_then(|pipeline| self.device.pipelines.get(pipeline))
        else {
            return;
        };
        let encoder = self.render_encoder();
        // SAFETY: `setBytes` copies the push constant array, which is as
        // long as the length given.
        unsafe {
            if let Some(index) = push[0] {
                encoder.setVertexBytes_length_atIndex(self.push_bytes(), self.push.len(), index);
            }
            if let Some(index) = push[1] {
                encoder.setFragmentBytes_length_atIndex(self.push_bytes(), self.push.len(), index);
            }
        }
    }

    fn primitive(&self) -> MTLPrimitiveType {
        match self
            .pipeline
            .and_then(|pipeline| self.device.pipelines.get(pipeline))
        {
            Some(PipelineEntry::Graphics { primitive, .. }) => *primitive,
            _ => panic!("draw without a graphics pipeline"),
        }
    }

    fn mip_size(&self, texture: Texture, mip: u32) -> (u32, u32, tessaly_rhi::Format) {
        let desc = self.device.texture_entry(texture).desc;
        (
            (desc.width >> mip).max(1),
            (desc.height >> mip).max(1),
            desc.format,
        )
    }
}

impl Drop for MetalCommandList<'_> {
    fn drop(&mut self) {
        self.end_encoder();
    }
}

impl CommandList for MetalCommandList<'_> {
    fn barriers(&mut self, _textures: &[TextureBarrier], _buffers: &[BufferBarrier]) {
        // Metal tracks hazards of these resources itself, and has no
        // layouts to change.
    }

    fn begin_rendering(&mut self, desc: &RenderingDesc<'_>) {
        self.end_encoder();
        let pass = MTLRenderPassDescriptor::new();
        let mut size = None;
        for (i, attachment) in desc.color.iter().enumerate() {
            let entry = self.device.texture_entry(attachment.texture);
            size.get_or_insert((entry.desc.width, entry.desc.height));
            // SAFETY: Metal has 8 color attachments; the RHI uses fewer.
            let color = unsafe { pass.colorAttachments().objectAtIndexedSubscript(i) };
            color.setTexture(Some(&entry.texture));
            match attachment.load {
                LoadOp::Load => color.setLoadAction(MTLLoadAction::Load),
                LoadOp::Clear([r, g, b, a]) => {
                    color.setLoadAction(MTLLoadAction::Clear);
                    color.setClearColor(MTLClearColor {
                        red: f64::from(r),
                        green: f64::from(g),
                        blue: f64::from(b),
                        alpha: f64::from(a),
                    });
                }
                LoadOp::DontCare => color.setLoadAction(MTLLoadAction::DontCare),
            }
            color.setStoreAction(match attachment.store {
                StoreOp::Store => MTLStoreAction::Store,
                StoreOp::DontCare => MTLStoreAction::DontCare,
            });
        }
        if let Some(attachment) = desc.depth {
            let entry = self.device.texture_entry(attachment.texture);
            size.get_or_insert((entry.desc.width, entry.desc.height));
            let depth = pass.depthAttachment();
            depth.setTexture(Some(&entry.texture));
            match attachment.load {
                LoadOp::Load => depth.setLoadAction(MTLLoadAction::Load),
                LoadOp::Clear(value) => {
                    depth.setLoadAction(MTLLoadAction::Clear);
                    depth.setClearDepth(f64::from(value));
                }
                LoadOp::DontCare => depth.setLoadAction(MTLLoadAction::DontCare),
            }
            depth.setStoreAction(match attachment.store {
                StoreOp::Store => MTLStoreAction::Store,
                StoreOp::DontCare => MTLStoreAction::DontCare,
            });
        }
        let encoder = self
            .command_buffer
            .renderCommandEncoderWithDescriptor(&pass)
            .expect("could not create a render encoder");
        let (resources, count) = self.resident();
        // SAFETY: The argument buffer and the resident resources belong to
        // the device and live while the command buffer runs; the resource
        // array holds `count` valid pointers.
        unsafe {
            encoder.setVertexBuffer_offset_atIndex(Some(&self.device.bindless), 0, BINDLESS_INDEX);
            encoder.setFragmentBuffer_offset_atIndex(
                Some(&self.device.bindless),
                0,
                BINDLESS_INDEX,
            );
            if count > 0 {
                encoder.useResources_count_usage_stages(
                    resources,
                    count,
                    MTLResourceUsage::Read | MTLResourceUsage::Write,
                    MTLRenderStages::Vertex | MTLRenderStages::Fragment,
                );
            }
        }
        self.encoder = Encoder::Render(encoder);
        self.push_labels();
        self.target = size.unwrap_or((1, 1));
        self.apply_graphics_pipeline();
        let (width, height) = self.target;
        self.set_viewport(0, 0, width, height);
    }

    fn end_rendering(&mut self) {
        self.end_encoder();
    }

    fn set_viewport(&mut self, x: u32, y: u32, width: u32, height: u32) {
        let encoder = self.render_encoder();
        encoder.setViewport(MTLViewport {
            originX: f64::from(x),
            originY: f64::from(y),
            width: f64::from(width),
            height: f64::from(height),
            znear: 0.0,
            zfar: 1.0,
        });
        self.set_scissor(x, y, width, height);
    }

    fn set_scissor(&mut self, x: u32, y: u32, width: u32, height: u32) {
        // Metal rejects scissors that leave the attachment.
        let (target_width, target_height) = self.target;
        let x = x.min(target_width);
        let y = y.min(target_height);
        let rect = MTLScissorRect {
            x: x as usize,
            y: y as usize,
            width: width.min(target_width - x) as usize,
            height: height.min(target_height - y) as usize,
        };
        self.render_encoder().setScissorRect(rect);
    }

    fn bind_pipeline(&mut self, pipeline: Pipeline) {
        self.pipeline = Some(pipeline);
        match self.device.pipelines.get(pipeline) {
            Some(PipelineEntry::Graphics { .. }) => self.apply_graphics_pipeline(),
            Some(PipelineEntry::Compute { .. }) => {}
            None => panic!("unknown pipeline {pipeline:?}"),
        }
    }

    fn bind_vertex_buffer(&mut self, slot: u32, buffer: Buffer, offset: u64) {
        let entry = self.device.buffer_entry(buffer);
        // SAFETY: The buffer belongs to the device and the offset lies in it;
        // the slot stays within Metal's 31 buffer indices.
        unsafe {
            self.render_encoder().setVertexBuffer_offset_atIndex(
                Some(&entry.buffer),
                offset as usize,
                VERTEX_BUFFER_BASE + slot as usize,
            );
        }
    }

    fn bind_index_buffer(&mut self, buffer: Buffer, offset: u64, format: IndexFormat) {
        let entry = self.device.buffer_entry(buffer);
        let (format, size) = match format {
            IndexFormat::U16 => (MTLIndexType::UInt16, 2),
            IndexFormat::U32 => (MTLIndexType::UInt32, 4),
        };
        self.index = Some(IndexBinding {
            buffer: entry.buffer.clone(),
            offset: offset as usize,
            format,
            size,
        });
    }

    fn push_constants(&mut self, data: &[u8]) {
        assert!(
            data.len() <= self.push.len() && data.len().is_multiple_of(4),
            "push constants must be at most {PUSH_CONSTANT_SIZE} bytes, in 4-byte words"
        );
        self.push[..data.len()].copy_from_slice(data);
        self.has_push = true;
    }

    fn draw(&mut self, vertices: Range<u32>, instances: Range<u32>) {
        self.apply_render_push();
        let primitive = self.primitive();
        // SAFETY: The pipeline, vertex buffers and push constants were set,
        // and the ranges are the caller's.
        unsafe {
            self.render_encoder()
                .drawPrimitives_vertexStart_vertexCount_instanceCount_baseInstance(
                    primitive,
                    vertices.start as usize,
                    vertices.len(),
                    instances.len(),
                    instances.start as usize,
                );
        }
    }

    fn draw_indexed(&mut self, indices: Range<u32>, base_vertex: i32, instances: Range<u32>) {
        self.apply_render_push();
        let primitive = self.primitive();
        let index = self
            .index
            .as_ref()
            .expect("draw_indexed without an index buffer");
        // SAFETY: The index buffer belongs to the device, and the range of
        // indices is the caller's.
        unsafe {
            self.render_encoder()
                .drawIndexedPrimitives_indexCount_indexType_indexBuffer_indexBufferOffset_instanceCount_baseVertex_baseInstance(
                    primitive,
                    indices.len(),
                    index.format,
                    &index.buffer,
                    index.offset + indices.start as usize * index.size,
                    instances.len(),
                    base_vertex as isize,
                    instances.start as usize,
                );
        }
    }

    fn dispatch(&mut self, x: u32, y: u32, z: u32) {
        let pipeline = self.pipeline.expect("dispatch without a pipeline");
        let encoder = self.compute_encoder();
        let Some(PipelineEntry::Compute {
            state,
            threads,
            push,
        }) = self.device.pipelines.get(pipeline)
        else {
            panic!("dispatch with a graphics pipeline bound");
        };
        encoder.setComputePipelineState(state);
        // SAFETY: `setBytes` copies the push constant array, which is as long
        // as the length given; the grid size is the caller's.
        unsafe {
            if let (true, Some(index)) = (self.has_push, push) {
                encoder.setBytes_length_atIndex(self.push_bytes(), self.push.len(), *index);
            }
            encoder.dispatchThreadgroups_threadsPerThreadgroup(
                MTLSize {
                    width: x as usize,
                    height: y as usize,
                    depth: z as usize,
                },
                *threads,
            );
        }
    }

    fn copy_buffer(
        &mut self,
        src: Buffer,
        src_offset: u64,
        dst: Buffer,
        dst_offset: u64,
        size: u64,
    ) {
        let encoder = self.blit_encoder();
        let src = &self.device.buffer_entry(src).buffer;
        let dst = &self.device.buffer_entry(dst).buffer;
        // SAFETY: Both buffers belong to the device; the ranges are the
        // caller's, as with every backend.
        unsafe {
            encoder.copyFromBuffer_sourceOffset_toBuffer_destinationOffset_size(
                src,
                src_offset as usize,
                dst,
                dst_offset as usize,
                size as usize,
            );
        }
    }

    fn copy_buffer_to_texture(&mut self, src: Buffer, src_offset: u64, dst: Texture, mip: u32) {
        let (width, height, format) = self.mip_size(dst, mip);
        let encoder = self.blit_encoder();
        let row = row_bytes(format, width);
        let rows = height.div_ceil(format.block_extent().1) as usize;
        let src = &self.device.buffer_entry(src).buffer;
        let dst = &self.device.texture_entry(dst).texture;
        // SAFETY: The buffer holds the tightly packed level at `src_offset`,
        // as the RHI requires, and the level exists in the texture.
        unsafe {
            encoder.copyFromBuffer_sourceOffset_sourceBytesPerRow_sourceBytesPerImage_sourceSize_toTexture_destinationSlice_destinationLevel_destinationOrigin(
                src,
                src_offset as usize,
                row,
                row * rows,
                MTLSize {
                    width: width as usize,
                    height: height as usize,
                    depth: 1,
                },
                dst,
                0,
                mip as usize,
                MTLOrigin { x: 0, y: 0, z: 0 },
            );
        }
    }

    fn copy_texture_to_buffer(&mut self, src: Texture, mip: u32, dst: Buffer, dst_offset: u64) {
        let (width, height, format) = self.mip_size(src, mip);
        let encoder = self.blit_encoder();
        let row = row_bytes(format, width);
        let rows = height.div_ceil(format.block_extent().1) as usize;
        let src = &self.device.texture_entry(src).texture;
        let dst = &self.device.buffer_entry(dst).buffer;
        // SAFETY: The level exists in the texture, and the buffer has room
        // for it tightly packed at `dst_offset`, as the RHI requires.
        unsafe {
            encoder.copyFromTexture_sourceSlice_sourceLevel_sourceOrigin_sourceSize_toBuffer_destinationOffset_destinationBytesPerRow_destinationBytesPerImage(
                src,
                0,
                mip as usize,
                MTLOrigin { x: 0, y: 0, z: 0 },
                MTLSize {
                    width: width as usize,
                    height: height as usize,
                    depth: 1,
                },
                dst,
                dst_offset as usize,
                row,
                row * rows,
            );
        }
    }

    fn begin_debug_label(&mut self, name: &str) {
        self.labels.push(name.to_owned());
        if let Some(encoder) = self.encoder.as_command_encoder() {
            encoder.pushDebugGroup(&ns(name));
            self.encoder_labels += 1;
        }
    }

    fn end_debug_label(&mut self) {
        self.labels.pop();
        if self.encoder_labels > 0
            && let Some(encoder) = self.encoder.as_command_encoder()
        {
            encoder.popDebugGroup();
            self.encoder_labels -= 1;
        }
    }
}
