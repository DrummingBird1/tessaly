//! Command recording.

use std::ops::Range;

use crate::access::{BufferBarrier, TextureBarrier};
use crate::handle::{Buffer, Pipeline, Texture};

/// What happens to an attachment's contents when rendering begins.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum LoadOp<T> {
    /// Keep the previous contents.
    Load,
    /// Clear to a value.
    Clear(T),
    /// The previous contents are not needed.
    DontCare,
}

/// What happens to an attachment's contents when rendering ends.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StoreOp {
    /// Write the results to memory.
    Store,
    /// The results are not needed after the pass.
    DontCare,
}

/// A color attachment of a rendering pass.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct ColorAttachment {
    /// The texture, in [`Access::ColorAttachment`](crate::Access::ColorAttachment).
    pub texture: Texture,
    /// Load behavior; clear values are linear RGBA.
    pub load: LoadOp<[f32; 4]>,
    /// Store behavior.
    pub store: StoreOp,
}

/// The depth attachment of a rendering pass.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct DepthAttachment {
    /// The texture, in [`Access::DepthAttachment`](crate::Access::DepthAttachment)
    /// or [`Access::DepthRead`](crate::Access::DepthRead).
    pub texture: Texture,
    /// Load behavior.
    pub load: LoadOp<f32>,
    /// Store behavior.
    pub store: StoreOp,
}

/// The attachments of a rendering pass.
///
/// The render area, viewport and scissor cover the whole first attachment.
#[derive(Clone, Copy, Debug)]
#[non_exhaustive]
pub struct RenderingDesc<'a> {
    /// Color attachments, in pipeline output order.
    pub color: &'a [ColorAttachment],
    /// Optional depth attachment.
    pub depth: Option<DepthAttachment>,
}

impl ColorAttachment {
    /// Renders to `texture`, loading and storing as given.
    pub const fn new(texture: Texture, load: LoadOp<[f32; 4]>, store: StoreOp) -> Self {
        Self {
            texture,
            load,
            store,
        }
    }
}

impl DepthAttachment {
    /// Tests depth against `texture`, loading and storing as given.
    pub const fn new(texture: Texture, load: LoadOp<f32>, store: StoreOp) -> Self {
        Self {
            texture,
            load,
            store,
        }
    }
}

impl<'a> RenderingDesc<'a> {
    /// A pass that renders to `color` and tests against `depth`.
    pub const fn new(color: &'a [ColorAttachment], depth: Option<DepthAttachment>) -> Self {
        Self { color, depth }
    }
}

/// Size of the indices in an index buffer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum IndexFormat {
    /// 16-bit indices.
    U16,
    /// 32-bit indices.
    U32,
}

/// Records GPU commands for the current frame.
///
/// Handles that do not belong to the device, or that were destroyed, are a
/// programming error and make backends panic.
pub trait CommandList {
    /// Records barriers that move resources between accesses.
    fn barriers(&mut self, textures: &[TextureBarrier], buffers: &[BufferBarrier]);

    /// Begins rendering to the given attachments.
    fn begin_rendering(&mut self, desc: &RenderingDesc<'_>);

    /// Ends the rendering begun by [`begin_rendering`](Self::begin_rendering).
    fn end_rendering(&mut self);

    /// Restricts the following draws to a rectangle of the attachments, in
    /// pixels from the top-left corner. [`begin_rendering`](Self::begin_rendering)
    /// resets it to the whole attachment. Used to draw into parts of an
    /// atlas, such as the cascades of a shadow map.
    fn set_viewport(&mut self, x: u32, y: u32, width: u32, height: u32);

    /// Clips the following draws to a rectangle, in pixels from the
    /// top-left corner, without changing the viewport. [`set_viewport`]
    /// and [`begin_rendering`] reset it to the viewport. Used to clip user
    /// interface widgets.
    ///
    /// [`set_viewport`]: Self::set_viewport
    /// [`begin_rendering`]: Self::begin_rendering
    fn set_scissor(&mut self, x: u32, y: u32, width: u32, height: u32);

    /// Binds a graphics pipeline for the following draws, or a compute
    /// pipeline for the following dispatches.
    fn bind_pipeline(&mut self, pipeline: Pipeline);

    /// Binds a vertex buffer to `slot`.
    fn bind_vertex_buffer(&mut self, slot: u32, buffer: Buffer, offset: u64);

    /// Binds an index buffer.
    fn bind_index_buffer(&mut self, buffer: Buffer, offset: u64, format: IndexFormat);

    /// Sets push constants starting at offset 0. `data` must not be longer
    /// than [`PUSH_CONSTANT_SIZE`](crate::PUSH_CONSTANT_SIZE) bytes and its
    /// length must be a multiple of 4.
    fn push_constants(&mut self, data: &[u8]);

    /// Draws non-indexed primitives.
    fn draw(&mut self, vertices: Range<u32>, instances: Range<u32>);

    /// Draws indexed primitives.
    fn draw_indexed(&mut self, indices: Range<u32>, base_vertex: i32, instances: Range<u32>);

    /// Runs the bound compute pipeline over a grid of workgroups. Must not be
    /// called between [`begin_rendering`](Self::begin_rendering) and
    /// [`end_rendering`](Self::end_rendering).
    fn dispatch(&mut self, x: u32, y: u32, z: u32);

    /// Copies `size` bytes between buffers.
    fn copy_buffer(
        &mut self,
        src: Buffer,
        src_offset: u64,
        dst: Buffer,
        dst_offset: u64,
        size: u64,
    );

    /// Copies tightly packed pixels from a buffer into one mip level of a
    /// texture in [`Access::TransferDst`](crate::Access::TransferDst).
    fn copy_buffer_to_texture(&mut self, src: Buffer, src_offset: u64, dst: Texture, mip: u32);

    /// Copies one mip level of a texture in
    /// [`Access::TransferSrc`](crate::Access::TransferSrc) into a buffer,
    /// tightly packed.
    fn copy_texture_to_buffer(&mut self, src: Texture, mip: u32, dst: Buffer, dst_offset: u64);

    /// Opens a named region that shows up in GPU debuggers and profilers.
    fn begin_debug_label(&mut self, name: &str);

    /// Closes the region opened by
    /// [`begin_debug_label`](Self::begin_debug_label).
    fn end_debug_label(&mut self);
}
