//! Drawing [egui](https://github.com/emilk/egui) user interfaces with the
//! render graph (feature `egui`).
//!
//! [`EguiRenderer`] takes what `egui::Context::run` produces: texture
//! changes and tessellated meshes. Input is not handled here; desktop
//! applications typically use `egui-winit`.

use std::collections::HashMap;

use egui::epaint::{ClippedPrimitive, ImageDelta, Primitive};
use egui::{TextureFilter, TextureId as EguiTextureId, TextureWrapMode, TexturesDelta};
use tessaly_rhi::{
    Access, AddressMode, BlendMode, Buffer, BufferDesc, BufferUsage, ColorTarget, CullMode, Device,
    Filter, Format, FrontFace, GraphicsPipelineDesc, IndexFormat, LoadOp, MemoryLocation, Pipeline,
    PrimitiveTopology, Result, Sampler, SamplerDesc, ShaderCode, StoreOp, Texture, TextureDesc,
    TextureUsage, VertexAttribute, VertexBufferLayout, VertexFormat, VertexStepMode,
};

use crate::graph::{RenderGraph, TextureId};

const EGUI_SPV: &[u8] = include_bytes!("../shaders/spirv/egui.spv");

#[repr(C)]
#[derive(Clone, Copy)]
struct Vertex {
    position: [f32; 2],
    uv: [f32; 2],
    color: [u8; 4],
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Push {
    screen_size: [f32; 2],
    texture: u32,
    sampler: u32,
    srgb_target: u32,
    linear_texture: u32,
}

fn bytes_of<T: Copy>(values: &[T]) -> &[u8] {
    // SAFETY: Only called with `Vertex`, `Push` and `u32`, which are
    // `#[repr(C)]` plain data without padding or invalid bit patterns.
    unsafe { std::slice::from_raw_parts(values.as_ptr().cast(), std::mem::size_of_val(values)) }
}

/// A texture egui manages, such as the font atlas.
struct ManagedTexture {
    texture: Texture,
    /// The pixels, kept to apply partial updates.
    pixels: Vec<u8>,
    size: [usize; 2],
    sampler: usize,
}

/// Vertex and index buffers for one frame slot, grown as needed.
#[derive(Default)]
struct FrameBuffers {
    vertices: Option<(Buffer, u64)>,
    indices: Option<(Buffer, u64)>,
}

/// One draw: a range of indices with a texture and a clip rectangle.
struct Draw {
    texture: DrawTexture,
    sampler: usize,
    /// Clip rectangle in pixels: x, y, width, height.
    clip: [u32; 4],
    indices: std::ops::Range<u32>,
    base_vertex: i32,
}

#[derive(Clone, Copy)]
enum DrawTexture {
    Managed(Texture),
    User(TextureId),
}

/// Draws egui output into a render graph.
///
/// Each frame, pass the frame's [`TexturesDelta`] to
/// [`update_textures`](Self::update_textures) and its tessellated
/// primitives to [`add_to_graph`](Self::add_to_graph). Textures of the
/// graph, such as a 3D viewport rendered earlier in the frame, can be shown
/// as `egui::TextureId::User` images.
pub struct EguiRenderer {
    pipeline: Pipeline,
    output_format: Format,
    /// Linear and nearest filtering, each clamped, repeated and mirrored.
    samplers: Vec<Sampler>,
    textures: HashMap<EguiTextureId, ManagedTexture>,
    frames: Vec<FrameBuffers>,
    next_frame: usize,
}

impl std::fmt::Debug for EguiRenderer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("EguiRenderer")
            .field("output_format", &self.output_format)
            .field("textures", &self.textures.len())
            .finish_non_exhaustive()
    }
}

fn sampler_slot(filter: TextureFilter, wrap: TextureWrapMode) -> usize {
    let filter = match filter {
        TextureFilter::Linear => 0,
        TextureFilter::Nearest => 3,
    };
    let wrap = match wrap {
        TextureWrapMode::ClampToEdge => 0,
        TextureWrapMode::Repeat => 1,
        TextureWrapMode::MirroredRepeat => 2,
    };
    filter + wrap
}

impl EguiRenderer {
    /// Creates a renderer that draws into targets of `output_format`.
    pub fn new<D: Device>(device: &mut D, output_format: Format) -> Result<Self> {
        let attributes = [
            VertexAttribute {
                location: 0,
                format: VertexFormat::Float32x2,
                offset: 0,
            },
            VertexAttribute {
                location: 1,
                format: VertexFormat::Float32x2,
                offset: 8,
            },
            VertexAttribute {
                location: 2,
                format: VertexFormat::Unorm8x4,
                offset: 16,
            },
        ];
        let pipeline = device.create_graphics_pipeline(&GraphicsPipelineDesc {
            label: "egui",
            vertex: ShaderCode {
                bytes: EGUI_SPV,
                entry_point: "vs_main",
            },
            fragment: Some(ShaderCode {
                bytes: EGUI_SPV,
                entry_point: "fs_main",
            }),
            vertex_buffers: &[VertexBufferLayout {
                stride: std::mem::size_of::<Vertex>() as u32,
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
        let mut samplers = Vec::new();
        for filter in [Filter::Linear, Filter::Nearest] {
            for address_mode in [
                AddressMode::ClampToEdge,
                AddressMode::Repeat,
                AddressMode::MirroredRepeat,
            ] {
                let desc = SamplerDesc {
                    mag_filter: filter,
                    min_filter: filter,
                    mip_filter: filter,
                    address_mode,
                };
                match device.create_sampler(&desc) {
                    Ok(sampler) => samplers.push(sampler),
                    Err(err) => {
                        for sampler in samplers {
                            device.destroy_sampler(sampler);
                        }
                        device.destroy_pipeline(pipeline);
                        return Err(err);
                    }
                }
            }
        }
        let slots = device.info().frames_in_flight as usize + 1;
        Ok(Self {
            pipeline,
            output_format,
            samplers,
            textures: HashMap::new(),
            frames: (0..slots).map(|_| FrameBuffers::default()).collect(),
            next_frame: 0,
        })
    }

    /// The number of textures egui has created and not yet freed.
    pub fn texture_count(&self) -> usize {
        self.textures.len()
    }

    /// Creates and updates egui's textures, taking the changes out of
    /// `delta`. Call before [`add_to_graph`](Self::add_to_graph) with the
    /// delta of the same frame. egui frees textures only after they are
    /// drawn, so call [`free_textures`](Self::free_textures) with the same
    /// delta afterwards.
    pub fn update_textures<D: Device>(
        &mut self,
        device: &mut D,
        delta: &mut TexturesDelta,
    ) -> Result<()> {
        for (id, changes) in delta.set.drain() {
            self.set_texture(device, id, &changes)?;
        }
        Ok(())
    }

    /// Frees the textures that the delta of a drawn frame lists as unused,
    /// leaving `delta` empty.
    pub fn free_textures<D: Device>(&mut self, device: &mut D, delta: &mut TexturesDelta) {
        for id in delta.free.drain() {
            if let Some(texture) = self.textures.remove(&id) {
                device.destroy_texture(texture.texture);
            }
        }
    }

    fn set_texture<D: Device>(
        &mut self,
        device: &mut D,
        id: EguiTextureId,
        changes: &[ImageDelta],
    ) -> Result<()> {
        let old = self.textures.remove(&id);
        let mut sampler = old.as_ref().map_or(0, |old| old.sampler);
        let (mut pixels, mut size) = match &old {
            Some(old) => (old.pixels.clone(), old.size),
            None => (Vec::new(), [0, 0]),
        };
        for change in changes {
            let egui::ImageData::Color(image) = &change.image;
            let [width, height] = image.resolution();
            let bytes: Vec<u8> = image.pixels().iter().flat_map(|c| c.to_array()).collect();
            sampler = sampler_slot(change.options.magnification, change.options.wrap_mode);
            match change.pos {
                None => {
                    pixels = bytes;
                    size = [width, height];
                }
                Some([x, y]) => {
                    // A patch of the texture.
                    let row = width * 4;
                    for line in 0..height {
                        let dst = ((y + line) * size[0] + x) * 4;
                        if x + width <= size[0] && dst + row <= pixels.len() {
                            pixels[dst..dst + row]
                                .copy_from_slice(&bytes[line * row..(line + 1) * row]);
                        }
                    }
                }
            }
        }
        if let Some(old) = old {
            // The device destroys it once frames in flight are done with it.
            device.destroy_texture(old.texture);
        }
        if size[0] == 0 || size[1] == 0 {
            log::warn!("egui updated texture {id:?} before creating it");
            return Ok(());
        }
        // A new texture each time, since the old one may still be in use.
        let texture = device.create_texture(
            &TextureDesc {
                width: size[0] as u32,
                height: size[1] as u32,
                mip_levels: 1,
                format: Format::Rgba8Unorm,
                usage: TextureUsage::SAMPLED | TextureUsage::TRANSFER_DST,
            },
            "egui texture",
        )?;
        if let Err(err) = device.upload_texture(texture, &pixels, Access::ShaderRead) {
            device.destroy_texture(texture);
            return Err(err);
        }
        self.textures.insert(
            id,
            ManagedTexture {
                texture,
                pixels,
                size,
                sampler,
            },
        );
        Ok(())
    }

    /// Writes the frame's vertices and indices to buffers of the next slot,
    /// growing them as needed.
    fn upload_meshes<D: Device>(
        &mut self,
        device: &mut D,
        vertices: &[Vertex],
        indices: &[u32],
    ) -> Result<(Buffer, Buffer)> {
        let slot = self.next_frame;
        self.next_frame = (self.next_frame + 1) % self.frames.len();
        let frame = &mut self.frames[slot];
        let vertex_buffer = ensure_buffer(
            device,
            &mut frame.vertices,
            bytes_of(vertices),
            BufferUsage::VERTEX,
            "egui vertices",
        )?;
        let index_buffer = ensure_buffer(
            device,
            &mut frame.indices,
            bytes_of(indices),
            BufferUsage::INDEX,
            "egui indices",
        )?;
        Ok((vertex_buffer, index_buffer))
    }

    /// Adds a pass that draws `primitives` over `target`, which is
    /// `width` by `height` pixels and keeps its contents.
    ///
    /// `pixels_per_point` is egui's scale factor. `user_textures` maps the
    /// `egui::TextureId::User` values used in the interface to textures of
    /// the graph, which must have [`TextureUsage::SAMPLED`]; images without
    /// an entry are skipped. Call once per frame.
    #[allow(clippy::too_many_arguments)]
    pub fn add_to_graph<D: Device>(
        &mut self,
        device: &mut D,
        graph: &mut RenderGraph<'_>,
        target: TextureId,
        width: u32,
        height: u32,
        pixels_per_point: f32,
        primitives: &[ClippedPrimitive],
        user_textures: &[(u64, TextureId)],
    ) -> Result<()> {
        let mut vertices = Vec::new();
        let mut indices = Vec::new();
        let mut draws = Vec::new();
        for primitive in primitives {
            let Primitive::Mesh(mesh) = &primitive.primitive else {
                // Paint callbacks are not supported.
                continue;
            };
            if mesh.indices.is_empty() {
                continue;
            }
            let (texture, sampler) = match mesh.texture_id {
                EguiTextureId::Managed(_) => match self.textures.get(&mesh.texture_id) {
                    Some(managed) => (DrawTexture::Managed(managed.texture), managed.sampler),
                    None => continue,
                },
                EguiTextureId::User(user) => {
                    match user_textures.iter().find(|(id, _)| *id == user) {
                        Some(&(_, texture)) => (
                            DrawTexture::User(texture),
                            sampler_slot(TextureFilter::Linear, TextureWrapMode::ClampToEdge),
                        ),
                        None => continue,
                    }
                }
            };
            let Some(clip) = clip_rect(primitive.clip_rect, pixels_per_point, width, height) else {
                continue;
            };
            let first = indices.len() as u32;
            let base_vertex = vertices.len() as i32;
            vertices.extend(mesh.vertices.iter().map(|v| Vertex {
                position: [v.pos.x, v.pos.y],
                uv: [v.uv.x, v.uv.y],
                color: v.color.to_array(),
            }));
            indices.extend_from_slice(&mesh.indices);
            draws.push(Draw {
                texture,
                sampler,
                clip,
                indices: first..indices.len() as u32,
                base_vertex,
            });
        }
        if draws.is_empty() {
            return Ok(());
        }
        let (vertex_buffer, index_buffer) = self.upload_meshes(device, &vertices, &indices)?;
        let sampler_indices: Vec<u32> = self
            .samplers
            .iter()
            .map(|&sampler| device.sampler_index(sampler))
            .collect();
        let managed_indices: HashMap<Texture, u32> = draws
            .iter()
            .filter_map(|draw| match draw.texture {
                DrawTexture::Managed(texture) => Some((texture, device.texture_index(texture))),
                DrawTexture::User(_) => None,
            })
            .collect();
        let pipeline = self.pipeline;
        let srgb_target = u32::from(self.output_format.is_srgb());
        let screen_size = [
            width as f32 / pixels_per_point,
            height as f32 / pixels_per_point,
        ];

        let mut pass = graph
            .add_pass("egui")
            .color(target, LoadOp::Load, StoreOp::Store);
        for &(_, texture) in user_textures {
            pass = pass.read_texture(texture);
        }
        pass.execute(move |cmd, ctx| {
            cmd.bind_pipeline(pipeline);
            cmd.bind_vertex_buffer(0, vertex_buffer, 0);
            cmd.bind_index_buffer(index_buffer, 0, IndexFormat::U32);
            for draw in &draws {
                let (texture, linear_texture) = match draw.texture {
                    DrawTexture::Managed(texture) => (managed_indices[&texture], 0),
                    DrawTexture::User(texture) => (ctx.texture_index(texture), 1),
                };
                let push = Push {
                    screen_size,
                    texture,
                    sampler: sampler_indices[draw.sampler],
                    srgb_target,
                    linear_texture,
                };
                let [x, y, w, h] = draw.clip;
                cmd.set_scissor(x, y, w, h);
                cmd.push_constants(bytes_of(std::slice::from_ref(&push)));
                cmd.draw_indexed(draw.indices.clone(), draw.base_vertex, 0..1);
            }
        });
        Ok(())
    }

    /// Destroys the renderer's resources.
    pub fn destroy<D: Device>(self, device: &mut D) {
        for (_, texture) in self.textures {
            device.destroy_texture(texture.texture);
        }
        for frame in self.frames {
            for (buffer, _) in frame.vertices.into_iter().chain(frame.indices) {
                device.destroy_buffer(buffer);
            }
        }
        for sampler in self.samplers {
            device.destroy_sampler(sampler);
        }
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

/// A clip rectangle in points as a scissor rectangle in pixels, or `None`
/// if nothing of it is on the target.
fn clip_rect(rect: egui::Rect, pixels_per_point: f32, width: u32, height: u32) -> Option<[u32; 4]> {
    let x0 = (rect.min.x * pixels_per_point)
        .round()
        .clamp(0.0, width as f32) as u32;
    let y0 = (rect.min.y * pixels_per_point)
        .round()
        .clamp(0.0, height as f32) as u32;
    let x1 = (rect.max.x * pixels_per_point)
        .round()
        .clamp(0.0, width as f32) as u32;
    let y1 = (rect.max.y * pixels_per_point)
        .round()
        .clamp(0.0, height as f32) as u32;
    (x1 > x0 && y1 > y0).then_some([x0, y0, x1 - x0, y1 - y0])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clip_rects_are_clamped_to_the_target() {
        let rect = egui::Rect::from_min_max(egui::pos2(-10.0, 5.0), egui::pos2(50.0, 500.0));
        assert_eq!(clip_rect(rect, 2.0, 80, 100), Some([0, 10, 80, 90]));
        let outside = egui::Rect::from_min_max(egui::pos2(60.0, 0.0), egui::pos2(70.0, 10.0));
        assert_eq!(clip_rect(outside, 1.0, 50, 50), None);
    }

    #[test]
    fn sampler_slots_are_distinct() {
        let mut slots = Vec::new();
        for filter in [TextureFilter::Linear, TextureFilter::Nearest] {
            for wrap in [
                TextureWrapMode::ClampToEdge,
                TextureWrapMode::Repeat,
                TextureWrapMode::MirroredRepeat,
            ] {
                slots.push(sampler_slot(filter, wrap));
            }
        }
        slots.sort_unstable();
        assert_eq!(slots, [0, 1, 2, 3, 4, 5]);
    }
}
