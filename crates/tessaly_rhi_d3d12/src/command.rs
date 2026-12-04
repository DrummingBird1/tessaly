//! Command recording.

use std::mem::ManuallyDrop;
use std::ops::Range;

use tessaly_rhi::{
    Buffer, BufferBarrier, CommandList, IndexFormat, LoadOp, Pipeline, RenderingDesc, Texture,
    TextureBarrier,
};
use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;

use crate::convert;
use crate::device::{D3d12Device, FRAMES_IN_FLIGHT, PipelineEntry, borrowed};

const MAX_VERTEX_BUFFERS: usize = 8;

/// Records commands into a Direct3D 12 command list.
pub struct D3d12CommandList<'a> {
    device: &'a mut D3d12Device,
    list: ID3D12GraphicsCommandList,
    /// The frame slot whose timestamp queries debug labels write, if any.
    slot: Option<usize>,
    pipeline: Option<Pipeline>,
    vertex_buffers: [Option<(Buffer, u64)>; MAX_VERTEX_BUFFERS],
    vertex_buffers_dirty: bool,
    viewport: (u32, u32, u32, u32),
}

impl std::fmt::Debug for D3d12CommandList<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("D3d12CommandList")
            .field("slot", &self.slot)
            .finish_non_exhaustive()
    }
}

fn transition(
    resource: &ID3D12Resource,
    before: D3D12_RESOURCE_STATES,
    after: D3D12_RESOURCE_STATES,
) -> D3D12_RESOURCE_BARRIER {
    D3D12_RESOURCE_BARRIER {
        Type: D3D12_RESOURCE_BARRIER_TYPE_TRANSITION,
        Flags: D3D12_RESOURCE_BARRIER_FLAG_NONE,
        Anonymous: D3D12_RESOURCE_BARRIER_0 {
            Transition: ManuallyDrop::new(D3D12_RESOURCE_TRANSITION_BARRIER {
                pResource: borrowed(resource),
                Subresource: D3D12_RESOURCE_BARRIER_ALL_SUBRESOURCES,
                StateBefore: before,
                StateAfter: after,
            }),
        },
    }
}

fn uav_barrier(resource: &ID3D12Resource) -> D3D12_RESOURCE_BARRIER {
    D3D12_RESOURCE_BARRIER {
        Type: D3D12_RESOURCE_BARRIER_TYPE_UAV,
        Flags: D3D12_RESOURCE_BARRIER_FLAG_NONE,
        Anonymous: D3D12_RESOURCE_BARRIER_0 {
            UAV: ManuallyDrop::new(D3D12_RESOURCE_UAV_BARRIER {
                pResource: borrowed(resource),
            }),
        },
    }
}

/// The barrier that moves a resource from `current` to `next`, if any.
fn barrier_for(
    resource: &ID3D12Resource,
    current: D3D12_RESOURCE_STATES,
    next: D3D12_RESOURCE_STATES,
) -> Option<D3D12_RESOURCE_BARRIER> {
    if current == next {
        // Two shader writes in a row must not overlap.
        (next == D3D12_RESOURCE_STATE_UNORDERED_ACCESS).then(|| uav_barrier(resource))
    } else {
        Some(transition(resource, current, next))
    }
}

fn texture_location(resource: &ID3D12Resource, mip: u32) -> D3D12_TEXTURE_COPY_LOCATION {
    D3D12_TEXTURE_COPY_LOCATION {
        pResource: borrowed(resource),
        Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
        Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 {
            SubresourceIndex: mip,
        },
    }
}

fn buffer_location(
    resource: &ID3D12Resource,
    layout: D3D12_PLACED_SUBRESOURCE_FOOTPRINT,
) -> D3D12_TEXTURE_COPY_LOCATION {
    D3D12_TEXTURE_COPY_LOCATION {
        pResource: borrowed(resource),
        Type: D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT,
        Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 {
            PlacedFootprint: layout,
        },
    }
}

impl<'a> D3d12CommandList<'a> {
    pub(crate) fn new(
        device: &'a mut D3d12Device,
        list: ID3D12GraphicsCommandList,
        slot: Option<usize>,
    ) -> Self {
        debug_assert!(slot.is_none_or(|slot| slot < FRAMES_IN_FLIGHT as usize));
        Self {
            device,
            list,
            slot,
            pipeline: None,
            vertex_buffers: [None; MAX_VERTEX_BUFFERS],
            vertex_buffers_dirty: false,
            viewport: (0, 0, 0, 0),
        }
    }

    /// The Direct3D 12 command list, for tools that record raw commands.
    pub fn raw(&self) -> &ID3D12GraphicsCommandList {
        &self.list
    }

    fn resource_barriers(&self, barriers: &[D3D12_RESOURCE_BARRIER]) {
        if !barriers.is_empty() {
            // SAFETY: The barriers refer to live resources of this device.
            unsafe { self.list.ResourceBarrier(barriers) };
        }
    }

    pub(crate) fn texture_state(&self, texture: Texture) -> D3D12_RESOURCE_STATES {
        self.device.texture_entry(texture).state
    }

    pub(crate) fn set_texture_state(&mut self, texture: Texture, state: D3D12_RESOURCE_STATES) {
        if let Some(entry) = self.device.textures.get_mut(texture) {
            entry.state = state;
        }
    }

    pub(crate) fn buffer_state(&self, buffer: Buffer) -> D3D12_RESOURCE_STATES {
        self.device.buffer_entry(buffer).state
    }

    pub(crate) fn set_buffer_state(&mut self, buffer: Buffer, state: D3D12_RESOURCE_STATES) {
        if let Some(entry) = self.device.buffers.get_mut(buffer)
            && !entry.fixed_state
        {
            entry.state = state;
        }
    }

    pub(crate) fn transition_texture(&mut self, texture: Texture, state: D3D12_RESOURCE_STATES) {
        let entry = self.device.texture_entry(texture);
        let barrier = barrier_for(&entry.resource, entry.state, state);
        if let Some(barrier) = barrier {
            self.resource_barriers(&[barrier]);
        }
        self.set_texture_state(texture, state);
    }

    pub(crate) fn transition_buffer(&mut self, buffer: Buffer, state: D3D12_RESOURCE_STATES) {
        let entry = self.device.buffer_entry(buffer);
        if entry.fixed_state {
            return;
        }
        if let Some(barrier) = barrier_for(&entry.resource, entry.state, state) {
            self.resource_barriers(&[barrier]);
        }
        self.set_buffer_state(buffer, state);
    }

    pub(crate) fn raw_copy_buffer(
        &self,
        src: Buffer,
        src_offset: u64,
        dst: Buffer,
        dst_offset: u64,
        size: u64,
    ) {
        let src = &self.device.buffer_entry(src).resource;
        let dst = &self.device.buffer_entry(dst).resource;
        // SAFETY: Both buffers are live; the ranges are the caller's.
        unsafe {
            self.list
                .CopyBufferRegion(dst, dst_offset, src, src_offset, size)
        };
    }

    /// Copies a buffer laid out as `layout` into mip `mip` of a texture.
    pub(crate) fn raw_copy_to_texture(
        &self,
        src: Buffer,
        layout: D3D12_PLACED_SUBRESOURCE_FOOTPRINT,
        dst: Texture,
        mip: u32,
    ) {
        let src = buffer_location(&self.device.buffer_entry(src).resource, layout);
        let dst = texture_location(&self.device.texture_entry(dst).resource, mip);
        // SAFETY: The locations refer to live resources, and the footprint
        // matches the texture's mip level.
        unsafe { self.list.CopyTextureRegion(&dst, 0, 0, 0, &src, None) };
    }

    /// Copies mip `mip` of a texture into a buffer laid out as `layout`.
    pub(crate) fn raw_copy_from_texture(
        &self,
        src: Texture,
        mip: u32,
        dst: Buffer,
        layout: D3D12_PLACED_SUBRESOURCE_FOOTPRINT,
    ) {
        let src = texture_location(&self.device.texture_entry(src).resource, mip);
        let dst = buffer_location(&self.device.buffer_entry(dst).resource, layout);
        // SAFETY: As in `raw_copy_to_texture`.
        unsafe { self.list.CopyTextureRegion(&dst, 0, 0, 0, &src, None) };
    }

    /// A GPU buffer for one copy, freed once the frame is done with it.
    fn scratch_buffer(&mut self, size: u64) -> Option<ID3D12Resource> {
        let buffer = D3d12Device::committed_buffer(
            &self.device.device,
            size,
            D3D12_HEAP_TYPE_DEFAULT,
            D3D12_RESOURCE_FLAG_NONE,
            D3D12_RESOURCE_STATE_COPY_DEST,
        )
        .map_err(|err| log::error!("scratch buffer of {size} bytes: {err}"))
        .ok()?;
        self.device.defer_resource(buffer.clone());
        Some(buffer)
    }

    fn texture_desc(&self, texture: Texture) -> D3D12_RESOURCE_DESC {
        // SAFETY: Reading the description of a live resource.
        unsafe { self.device.texture_entry(texture).resource.GetDesc() }
    }

    fn flush_vertex_buffers(&mut self) {
        if !self.vertex_buffers_dirty {
            return;
        }
        self.vertex_buffers_dirty = false;
        let strides = match self.pipeline.and_then(|p| self.device.pipelines.get(p)) {
            Some(PipelineEntry::Graphics { strides, .. }) => strides.clone(),
            _ => return,
        };
        for (slot, binding) in self.vertex_buffers.iter().enumerate() {
            let Some((buffer, offset)) = *binding else {
                continue;
            };
            let entry = self.device.buffer_entry(buffer);
            // SAFETY: Reading the address of a live buffer.
            let address = unsafe { entry.resource.GetGPUVirtualAddress() };
            let view = D3D12_VERTEX_BUFFER_VIEW {
                BufferLocation: address + offset,
                SizeInBytes: (entry.desc.size.saturating_sub(offset)) as u32,
                StrideInBytes: strides.get(slot).copied().unwrap_or(0),
            };
            // SAFETY: The view describes a live buffer.
            unsafe { self.list.IASetVertexBuffers(slot as u32, Some(&[view])) };
        }
    }

    fn write_timestamp(&mut self, query: Option<u32>) {
        if let (Some(slot), Some(query)) = (self.slot, query)
            && let Some(queries) = &self.device.frames[slot].queries
        {
            // SAFETY: The query index is within the slot's heap.
            unsafe {
                self.list
                    .EndQuery(&queries.heap, D3D12_QUERY_TYPE_TIMESTAMP, query)
            };
        }
    }
}

impl CommandList for D3d12CommandList<'_> {
    fn barriers(&mut self, textures: &[TextureBarrier], buffers: &[BufferBarrier]) {
        let mut barriers = Vec::new();
        let mut texture_states = Vec::new();
        for barrier in textures {
            let Some(after) = convert::state(barrier.after, true) else {
                continue;
            };
            let entry = self.device.texture_entry(barrier.texture);
            barriers.extend(barrier_for(&entry.resource, entry.state, after));
            texture_states.push((barrier.texture, after));
        }
        let mut buffer_states = Vec::new();
        for barrier in buffers {
            let Some(after) = convert::state(barrier.after, false) else {
                continue;
            };
            let entry = self.device.buffer_entry(barrier.buffer);
            if entry.fixed_state {
                continue;
            }
            barriers.extend(barrier_for(&entry.resource, entry.state, after));
            buffer_states.push((barrier.buffer, after));
        }
        self.resource_barriers(&barriers);
        for (texture, state) in texture_states {
            self.set_texture_state(texture, state);
        }
        for (buffer, state) in buffer_states {
            self.set_buffer_state(buffer, state);
        }
    }

    fn begin_rendering(&mut self, desc: &RenderingDesc<'_>) {
        let mut rtvs = Vec::new();
        let mut size = None;
        for attachment in desc.color {
            let entry = self.device.texture_entry(attachment.texture);
            let rtv = entry.rtv.unwrap_or_else(|| {
                panic!(
                    "{:?} was not created with TextureUsage::COLOR_ATTACHMENT",
                    attachment.texture
                )
            });
            size.get_or_insert((entry.desc.width, entry.desc.height));
            rtvs.push(rtv);
            if let LoadOp::Clear(color) = attachment.load {
                // SAFETY: The view belongs to a live render target in the
                // RENDER_TARGET state, as the caller's barriers arranged.
                unsafe { self.list.ClearRenderTargetView(rtv, &color, None) };
            }
        }
        let dsv = desc.depth.map(|attachment| {
            let entry = self.device.texture_entry(attachment.texture);
            let dsv = entry.dsv.unwrap_or_else(|| {
                panic!(
                    "{:?} was not created with TextureUsage::DEPTH_ATTACHMENT",
                    attachment.texture
                )
            });
            size.get_or_insert((entry.desc.width, entry.desc.height));
            if let LoadOp::Clear(depth) = attachment.load {
                // SAFETY: The view belongs to a live depth target in a
                // depth-write state.
                unsafe {
                    self.list
                        .ClearDepthStencilView(dsv, D3D12_CLEAR_FLAG_DEPTH, depth, 0, None)
                };
            }
            dsv
        });
        // SAFETY: The views live in the device's descriptor heaps.
        unsafe {
            self.list.OMSetRenderTargets(
                rtvs.len() as u32,
                (!rtvs.is_empty()).then_some(rtvs.as_ptr()),
                false,
                dsv.as_ref().map(std::ptr::from_ref),
            );
        }
        let (width, height) = size.unwrap_or((1, 1));
        self.set_viewport(0, 0, width, height);
    }

    fn end_rendering(&mut self) {}

    fn set_viewport(&mut self, x: u32, y: u32, width: u32, height: u32) {
        self.viewport = (x, y, width, height);
        let viewport = D3D12_VIEWPORT {
            TopLeftX: x as f32,
            TopLeftY: y as f32,
            Width: width as f32,
            Height: height as f32,
            MinDepth: 0.0,
            MaxDepth: 1.0,
        };
        // SAFETY: Setting fixed-function state on an open list.
        unsafe { self.list.RSSetViewports(&[viewport]) };
        self.set_scissor(x, y, width, height);
    }

    fn set_scissor(&mut self, x: u32, y: u32, width: u32, height: u32) {
        let rect = RECT {
            left: x as i32,
            top: y as i32,
            right: (x + width) as i32,
            bottom: (y + height) as i32,
        };
        // SAFETY: Setting fixed-function state on an open list.
        unsafe { self.list.RSSetScissorRects(&[rect]) };
    }

    fn bind_pipeline(&mut self, pipeline: Pipeline) {
        let entry = self
            .device
            .pipelines
            .get(pipeline)
            .unwrap_or_else(|| panic!("unknown pipeline {pipeline:?}"));
        // SAFETY: The pipeline state belongs to this device.
        unsafe {
            match entry {
                PipelineEntry::Graphics { pso, topology, .. } => {
                    self.list.SetPipelineState(pso);
                    self.list.IASetPrimitiveTopology(*topology);
                }
                PipelineEntry::Compute { pso } => self.list.SetPipelineState(pso),
            }
        }
        self.pipeline = Some(pipeline);
        self.vertex_buffers_dirty = true;
    }

    fn bind_vertex_buffer(&mut self, slot: u32, buffer: Buffer, offset: u64) {
        self.vertex_buffers[slot as usize] = Some((buffer, offset));
        self.vertex_buffers_dirty = true;
    }

    fn bind_index_buffer(&mut self, buffer: Buffer, offset: u64, format: IndexFormat) {
        let entry = self.device.buffer_entry(buffer);
        // SAFETY: Reading the address of a live buffer, then binding a view
        // of it.
        unsafe {
            let view = D3D12_INDEX_BUFFER_VIEW {
                BufferLocation: entry.resource.GetGPUVirtualAddress() + offset,
                SizeInBytes: entry.desc.size.saturating_sub(offset) as u32,
                Format: match format {
                    IndexFormat::U16 => DXGI_FORMAT_R16_UINT,
                    IndexFormat::U32 => DXGI_FORMAT_R32_UINT,
                },
            };
            self.list.IASetIndexBuffer(Some(&view));
        }
    }

    fn push_constants(&mut self, data: &[u8]) {
        assert!(
            data.len() <= tessaly_rhi::PUSH_CONSTANT_SIZE as usize && data.len().is_multiple_of(4),
            "push constants must be at most {} bytes and a multiple of 4",
            tessaly_rhi::PUSH_CONSTANT_SIZE
        );
        let mut words = [0u32; tessaly_rhi::PUSH_CONSTANT_SIZE as usize / 4];
        for (word, bytes) in words.iter_mut().zip(data.as_chunks::<4>().0) {
            *word = u32::from_le_bytes(*bytes);
        }
        let count = (data.len() / 4) as u32;
        // SAFETY: `words` holds `count` values; the root signature has 32
        // constants at parameter 0. Like Vulkan's push constants, they apply
        // to graphics and compute alike.
        unsafe {
            self.list.SetGraphicsRoot32BitConstants(
                crate::device::ROOT_CONSTANTS,
                count,
                words.as_ptr().cast(),
                0,
            );
            self.list.SetComputeRoot32BitConstants(
                crate::device::ROOT_CONSTANTS,
                count,
                words.as_ptr().cast(),
                0,
            );
        }
    }

    fn draw(&mut self, vertices: Range<u32>, instances: Range<u32>) {
        self.flush_vertex_buffers();
        // SAFETY: A graphics pipeline and render targets are bound.
        unsafe {
            self.list.DrawInstanced(
                vertices.len() as u32,
                instances.len() as u32,
                vertices.start,
                instances.start,
            )
        };
    }

    fn draw_indexed(&mut self, indices: Range<u32>, base_vertex: i32, instances: Range<u32>) {
        self.flush_vertex_buffers();
        // SAFETY: A graphics pipeline, an index buffer and render targets are
        // bound.
        unsafe {
            self.list.DrawIndexedInstanced(
                indices.len() as u32,
                instances.len() as u32,
                indices.start,
                base_vertex,
                instances.start,
            )
        };
    }

    fn dispatch(&mut self, x: u32, y: u32, z: u32) {
        // SAFETY: A compute pipeline is bound.
        unsafe { self.list.Dispatch(x, y, z) };
    }

    fn copy_buffer(
        &mut self,
        src: Buffer,
        src_offset: u64,
        dst: Buffer,
        dst_offset: u64,
        size: u64,
    ) {
        self.raw_copy_buffer(src, src_offset, dst, dst_offset, size);
    }

    fn copy_buffer_to_texture(&mut self, src: Buffer, src_offset: u64, dst: Texture, mip: u32) {
        let desc = self.texture_desc(dst);
        let footprint = self.device.footprint(&desc, mip, 0);
        let pitch = u64::from(footprint.layout.Footprint.RowPitch);
        if src_offset.is_multiple_of(512) && pitch == footprint.row_size {
            let mut layout = footprint.layout;
            layout.Offset = src_offset;
            self.raw_copy_to_texture(src, layout, dst, mip);
            return;
        }
        // Direct3D 12 needs rows 256-byte aligned; the RHI's are tightly
        // packed. Copy row by row into a scratch buffer laid out as needed.
        let Some(scratch) = self.scratch_buffer(footprint.total) else {
            return;
        };
        let src_resource = self.device.buffer_entry(src).resource.clone();
        // SAFETY: The rows lie inside both buffers: the source holds the
        // tightly packed mip, as the RHI requires, and the scratch buffer is
        // as large as the footprint.
        unsafe {
            for row in 0..u64::from(footprint.rows) {
                self.list.CopyBufferRegion(
                    &scratch,
                    row * pitch,
                    &src_resource,
                    src_offset + row * footprint.row_size,
                    footprint.row_size,
                );
            }
            self.list.ResourceBarrier(&[transition(
                &scratch,
                D3D12_RESOURCE_STATE_COPY_DEST,
                D3D12_RESOURCE_STATE_COPY_SOURCE,
            )]);
            let src = buffer_location(&scratch, footprint.layout);
            let dst = texture_location(&self.device.texture_entry(dst).resource, mip);
            self.list.CopyTextureRegion(&dst, 0, 0, 0, &src, None);
        }
    }

    fn copy_texture_to_buffer(&mut self, src: Texture, mip: u32, dst: Buffer, dst_offset: u64) {
        let desc = self.texture_desc(src);
        let footprint = self.device.footprint(&desc, mip, 0);
        let pitch = u64::from(footprint.layout.Footprint.RowPitch);
        if dst_offset.is_multiple_of(512) && pitch == footprint.row_size {
            let mut layout = footprint.layout;
            layout.Offset = dst_offset;
            self.raw_copy_from_texture(src, mip, dst, layout);
            return;
        }
        let Some(scratch) = self.scratch_buffer(footprint.total) else {
            return;
        };
        let dst_resource = self.device.buffer_entry(dst).resource.clone();
        // SAFETY: As in `copy_buffer_to_texture`, in the other direction.
        unsafe {
            let from = texture_location(&self.device.texture_entry(src).resource, mip);
            let to = buffer_location(&scratch, footprint.layout);
            self.list.CopyTextureRegion(&to, 0, 0, 0, &from, None);
            self.list.ResourceBarrier(&[transition(
                &scratch,
                D3D12_RESOURCE_STATE_COPY_DEST,
                D3D12_RESOURCE_STATE_COPY_SOURCE,
            )]);
            for row in 0..u64::from(footprint.rows) {
                self.list.CopyBufferRegion(
                    &dst_resource,
                    dst_offset + row * footprint.row_size,
                    &scratch,
                    row * pitch,
                    footprint.row_size,
                );
            }
        }
    }

    fn begin_debug_label(&mut self, name: &str) {
        let text: Vec<u16> = name.encode_utf16().chain(std::iter::once(0)).collect();
        // SAFETY: Metadata 0 marks a null-terminated UTF-16 string, which
        // `text` is, and PIX copies it.
        unsafe {
            self.list
                .BeginEvent(0, Some(text.as_ptr().cast()), (text.len() * 2) as u32)
        };
        let query = self.slot.and_then(|slot| {
            self.device.frames[slot]
                .queries
                .as_mut()
                .and_then(|queries| queries.regions.begin(name))
        });
        self.write_timestamp(query);
    }

    fn end_debug_label(&mut self) {
        let query = self.slot.and_then(|slot| {
            self.device.frames[slot]
                .queries
                .as_mut()
                .and_then(|queries| queries.regions.end())
        });
        self.write_timestamp(query);
        // SAFETY: Closes the event opened by `begin_debug_label`.
        unsafe { self.list.EndEvent() };
    }
}
