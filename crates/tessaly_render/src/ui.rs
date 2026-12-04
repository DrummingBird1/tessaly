//! Drawing in-game UI built with `tessaly_ui`.

use tessaly_rhi::{
    Access, BlendMode, Buffer, BufferDesc, BufferUsage, ColorTarget, CullMode, Device, Format,
    FrontFace, GraphicsPipelineDesc, IndexFormat, LoadOp, MemoryLocation, Pipeline,
    PrimitiveTopology, Result, Sampler, SamplerDesc, ShaderCode, StoreOp, Texture, TextureDesc,
    TextureUsage, VertexAttribute, VertexBufferLayout, VertexFormat, VertexStepMode,
};
use tessaly_ui::{ATLAS_SIZE, GlyphAtlas, UiOutput, UiVertex};

use crate::graph::{RenderGraph, TextureId};

const UI_SPV: &[u8] = include_bytes!("../shaders/spirv/ui.spv");

/// Vertex and index buffers for one frame slot, grown as needed.
#[derive(Default)]
struct FrameBuffers {
    vertices: Option<(Buffer, u64)>,
    indices: Option<(Buffer, u64)>,
}

/// Draws the output of a [`tessaly_ui::Ui`] over a render target.
pub struct UiRenderer {
    pipeline: Pipeline,
    output_format: Format,
    sampler: Sampler,
    atlas: Option<Texture>,
    frames: Vec<FrameBuffers>,
    next_frame: usize,
}

impl std::fmt::Debug for UiRenderer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("UiRenderer")
            .field("output_format", &self.output_format)
            .finish_non_exhaustive()
    }
}

impl UiRenderer {
    /// Creates a renderer that draws into targets of `output_format`.
    pub fn new<D: Device>(device: &mut D, output_format: Format) -> Result<Self> {
        let attributes = [
            (0, VertexFormat::Float32x2, 0),
            (1, VertexFormat::Float32x2, 8),
            (2, VertexFormat::Unorm8x4, 16),
        ]
        .map(|(location, format, offset)| VertexAttribute {
            location,
            format,
            offset,
        });
        let pipeline = device.create_graphics_pipeline(&GraphicsPipelineDesc {
            label: "ui",
            vertex: ShaderCode {
                bytes: UI_SPV,
                entry_point: "vs_main",
            },
            fragment: Some(ShaderCode {
                bytes: UI_SPV,
                entry_point: "fs_main",
            }),
            vertex_buffers: &[VertexBufferLayout {
                stride: UiVertex::SIZE as u32,
                step_mode: VertexStepMode::Vertex,
                attributes: &attributes,
            }],
            topology: PrimitiveTopology::TriangleList,
            cull_mode: CullMode::None,
            front_face: FrontFace::CounterClockwise,
            color_targets: &[ColorTarget {
                format: output_format,
                blend: Some(BlendMode::PremultipliedAlpha),
            }],
            depth: None,
        })?;
        // Glyphs are placed on whole pixels, so nearest filtering is exact.
        let sampler = match device.create_sampler(&SamplerDesc::NEAREST_CLAMP) {
            Ok(sampler) => sampler,
            Err(err) => {
                device.destroy_pipeline(pipeline);
                return Err(err);
            }
        };
        let slots = device.info().frames_in_flight as usize + 1;
        Ok(Self {
            pipeline,
            output_format,
            sampler,
            atlas: None,
            frames: (0..slots).map(|_| FrameBuffers::default()).collect(),
            next_frame: 0,
        })
    }

    /// Adds a pass that draws `output` over `target`, which is `width` by
    /// `height` pixels and keeps its contents. Uploads the atlas first if
    /// glyphs were added to it. Call once per frame.
    #[allow(clippy::too_many_arguments)]
    pub fn add_to_graph<D: Device>(
        &mut self,
        device: &mut D,
        graph: &mut RenderGraph<'_>,
        target: TextureId,
        width: u32,
        height: u32,
        output: &UiOutput,
        atlas: &mut GlyphAtlas,
    ) -> Result<()> {
        if atlas.is_dirty() || self.atlas.is_none() {
            // A new texture, so that frames in flight keep the old one; the
            // device destroys it when they are done.
            let texture = device.create_texture(
                &TextureDesc::new_2d(
                    ATLAS_SIZE,
                    ATLAS_SIZE,
                    Format::R8Unorm,
                    TextureUsage::SAMPLED | TextureUsage::TRANSFER_DST,
                ),
                "ui atlas",
            )?;
            if let Err(err) = device.upload_texture(texture, atlas.pixels(), Access::ShaderRead) {
                device.destroy_texture(texture);
                return Err(err);
            }
            if let Some(old) = self.atlas.replace(texture) {
                device.destroy_texture(old);
            }
            atlas.mark_clean();
        }
        if output.indices.is_empty() {
            return Ok(());
        }
        let slot = self.next_frame;
        self.next_frame = (self.next_frame + 1) % self.frames.len();
        let frame = &mut self.frames[slot];
        let vertices = ensure_buffer(
            device,
            &mut frame.vertices,
            &output.vertex_bytes(),
            BufferUsage::VERTEX,
            "ui vertices",
        )?;
        let indices = ensure_buffer(
            device,
            &mut frame.indices,
            &output.index_bytes(),
            BufferUsage::INDEX,
            "ui indices",
        )?;
        let mut push = Vec::with_capacity(32);
        for f in [width as f32, height as f32] {
            push.extend_from_slice(&f.to_le_bytes());
        }
        for u in [
            device.texture_index(self.atlas.expect("uploaded above")),
            device.sampler_index(self.sampler),
            u32::from(self.output_format.is_srgb()),
            0,
            0,
            0,
        ] {
            push.extend_from_slice(&u.to_le_bytes());
        }
        let (pipeline, count) = (self.pipeline, output.indices.len() as u32);
        graph
            .add_pass("ui")
            .color(target, LoadOp::Load, StoreOp::Store)
            .execute(move |cmd, _| {
                cmd.bind_pipeline(pipeline);
                cmd.bind_vertex_buffer(0, vertices, 0);
                cmd.bind_index_buffer(indices, 0, IndexFormat::U32);
                cmd.push_constants(&push);
                cmd.draw_indexed(0..count, 0, 0..1);
            });
        Ok(())
    }

    /// Destroys the renderer's resources.
    pub fn destroy<D: Device>(self, device: &mut D) {
        if let Some(atlas) = self.atlas {
            device.destroy_texture(atlas);
        }
        for frame in self.frames {
            for (buffer, _) in frame.vertices.into_iter().chain(frame.indices) {
                device.destroy_buffer(buffer);
            }
        }
        device.destroy_sampler(self.sampler);
        device.destroy_pipeline(self.pipeline);
    }
}

/// Writes `data` to the buffer in `slot`, replacing it with a larger one if
/// it is too small.
fn ensure_buffer<D: Device>(
    device: &mut D,
    slot: &mut Option<(Buffer, u64)>,
    data: &[u8],
    usage: BufferUsage,
    label: &str,
) -> Result<Buffer> {
    let needed = data.len() as u64;
    let buffer = match *slot {
        Some((buffer, capacity)) if capacity >= needed => buffer,
        old => {
            if let Some((buffer, _)) = old {
                device.destroy_buffer(buffer);
            }
            *slot = None;
            let capacity = needed.next_power_of_two().max(4096);
            let buffer = device.create_buffer(
                &BufferDesc {
                    size: capacity,
                    usage,
                    memory: MemoryLocation::CpuToGpu,
                },
                label,
            )?;
            *slot = Some((buffer, capacity));
            buffer
        }
    };
    device.write_buffer(buffer, 0, data)?;
    Ok(buffer)
}
