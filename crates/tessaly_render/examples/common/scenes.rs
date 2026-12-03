//! Scenes shared by the examples and the image-comparison tests.
//!
//! Each scene creates its GPU resources once and adds its passes to a render
//! graph every frame. The output depends only on the arguments, so tests can
//! render a frame and compare it with a reference image.

#![allow(dead_code)] // Each example and test uses only some of the scenes.

use glam::{Mat4, Vec3};
use tessaly_render::{RenderGraph, TextureId};
use tessaly_rhi::{
    Access, Buffer, BufferDesc, BufferUsage, ColorTarget, CompareOp, CullMode, DepthState, Device,
    Format, FrontFace, GraphicsPipelineDesc, IndexFormat, LoadOp, MemoryLocation, Pipeline,
    PrimitiveTopology, Result, Sampler, SamplerDesc, ShaderCode, StoreOp, Texture, TextureDesc,
    TextureUsage, VertexAttribute, VertexBufferLayout, VertexFormat, VertexStepMode,
};

const TRIANGLE_SPV: &[u8] = include_bytes!("../../shaders/spirv/triangle.spv");
const MESH_SPV: &[u8] = include_bytes!("../../shaders/spirv/textured_mesh.spv");

/// Background color of every scene, in linear RGBA.
pub const CLEAR_COLOR: [f32; 4] = [0.02, 0.02, 0.03, 1.0];

fn bytes_of<T: Copy>(values: &[T]) -> &[u8] {
    // SAFETY: Only called with plain `f32`/`u32`/`u16` arrays and `#[repr(C)]`
    // structs of them, which have no padding and no invalid bit patterns.
    unsafe { std::slice::from_raw_parts(values.as_ptr().cast(), std::mem::size_of_val(values)) }
}

fn create_static_buffer<D: Device>(
    device: &mut D,
    data: &[u8],
    usage: BufferUsage,
    label: &str,
) -> Result<Buffer> {
    let buffer = device.create_buffer(
        &BufferDesc {
            size: data.len() as u64,
            usage: usage | BufferUsage::TRANSFER_DST,
            memory: MemoryLocation::GpuOnly,
        },
        label,
    )?;
    device.upload_buffer(buffer, 0, data)?;
    Ok(buffer)
}

/// A colored triangle that rotates.
pub struct TriangleScene {
    pipeline: Pipeline,
    vertices: Buffer,
}

impl TriangleScene {
    /// Creates the scene for targets of `color_format`.
    pub fn new<D: Device>(device: &mut D, color_format: Format) -> Result<Self> {
        #[rustfmt::skip]
        let vertices: [f32; 15] = [
            // position      color
             0.0,  0.6,      1.0, 0.2, 0.2,
            -0.6, -0.4,      0.2, 1.0, 0.2,
             0.6, -0.4,      0.2, 0.3, 1.0,
        ];
        let vertices =
            create_static_buffer(device, bytes_of(&vertices), BufferUsage::VERTEX, "triangle")?;
        let attributes = [
            VertexAttribute {
                location: 0,
                format: VertexFormat::Float32x2,
                offset: 0,
            },
            VertexAttribute {
                location: 1,
                format: VertexFormat::Float32x3,
                offset: 8,
            },
        ];
        let pipeline = device.create_graphics_pipeline(&GraphicsPipelineDesc {
            label: "triangle",
            vertex: ShaderCode {
                bytes: TRIANGLE_SPV,
                entry_point: "vs_main",
            },
            fragment: Some(ShaderCode {
                bytes: TRIANGLE_SPV,
                entry_point: "fs_main",
            }),
            vertex_buffers: &[VertexBufferLayout {
                stride: 20,
                step_mode: VertexStepMode::Vertex,
                attributes: &attributes,
            }],
            topology: PrimitiveTopology::TriangleList,
            cull_mode: CullMode::Back,
            front_face: FrontFace::CounterClockwise,
            color_targets: &[ColorTarget {
                format: color_format,
                blend: None,
            }],
            depth: None,
        })?;
        Ok(Self { pipeline, vertices })
    }

    /// Draws the triangle into `target`, rotated by `angle` radians.
    pub fn add_to_graph(
        &self,
        graph: &mut RenderGraph<'_>,
        target: TextureId,
        aspect: f32,
        angle: f32,
    ) {
        let pipeline = self.pipeline;
        let vertices = self.vertices;
        graph
            .add_pass("triangle")
            .color(target, LoadOp::Clear(CLEAR_COLOR), StoreOp::Store)
            .execute(move |cmd, _| {
                cmd.bind_pipeline(pipeline);
                cmd.bind_vertex_buffer(0, vertices, 0);
                cmd.push_constants(bytes_of(&[angle, aspect]));
                cmd.draw(0..3, 0..1);
            });
    }

    /// Destroys the scene's resources.
    pub fn destroy<D: Device>(self, device: &mut D) {
        device.destroy_pipeline(self.pipeline);
        device.destroy_buffer(self.vertices);
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
struct MeshVertex {
    position: [f32; 3],
    normal: [f32; 3],
    uv: [f32; 2],
}

#[repr(C)]
#[derive(Clone, Copy)]
struct MeshPush {
    mvp: [f32; 16],
    light_dir: [f32; 4],
    texture: u32,
    sampler: u32,
    _pad: [u32; 2],
}

/// A textured cube with diffuse lighting and a depth buffer.
pub struct MeshScene {
    pipeline: Pipeline,
    vertices: Buffer,
    indices: Buffer,
    index_count: u32,
    texture: Texture,
    sampler: Sampler,
}

/// Format of the depth buffer used by [`MeshScene`].
pub const DEPTH_FORMAT: Format = Format::D32Float;

fn cube() -> (Vec<MeshVertex>, Vec<u16>) {
    // (normal, tangent u, tangent v) for each face; u x v = normal, so the
    // face is counter-clockwise when seen from outside.
    let faces: [([f32; 3], [f32; 3], [f32; 3]); 6] = [
        ([1.0, 0.0, 0.0], [0.0, 0.0, -1.0], [0.0, 1.0, 0.0]),
        ([-1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0, 1.0, 0.0]),
        ([0.0, 1.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, -1.0]),
        ([0.0, -1.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]),
        ([0.0, 0.0, 1.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]),
        ([0.0, 0.0, -1.0], [-1.0, 0.0, 0.0], [0.0, 1.0, 0.0]),
    ];
    let mut vertices = Vec::new();
    let mut indices = Vec::new();
    for (normal, u, v) in faces {
        let n = Vec3::from(normal);
        let (u, v) = (Vec3::from(u), Vec3::from(v));
        let base = vertices.len() as u16;
        for (su, sv) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
            let position = (n + u * su + v * sv) * 0.5;
            vertices.push(MeshVertex {
                position: position.into(),
                normal,
                uv: [(su + 1.0) * 0.5, (1.0 - sv) * 0.5],
            });
        }
        indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    }
    (vertices, indices)
}

/// An 8x8 checkerboard in two colors, 64 pixels wide, with a full mip chain.
fn checker_texture() -> (TextureDesc, Vec<u8>) {
    const SIZE: u32 = 64;
    let mip_levels = SIZE.ilog2() + 1;
    let mut data = Vec::new();
    for mip in 0..mip_levels {
        let size = SIZE >> mip;
        let cell = (size / 8).max(1);
        for y in 0..size {
            for x in 0..size {
                let color: [u8; 4] = if size < 8 {
                    [168, 120, 80, 255] // Average of the two colors.
                } else if ((x / cell) + (y / cell)).is_multiple_of(2) {
                    [240, 200, 140, 255]
                } else {
                    [70, 40, 25, 255]
                };
                data.extend_from_slice(&color);
            }
        }
    }
    let desc = TextureDesc {
        width: SIZE,
        height: SIZE,
        mip_levels,
        format: Format::Rgba8Srgb,
        usage: TextureUsage::SAMPLED | TextureUsage::TRANSFER_DST,
    };
    (desc, data)
}

impl MeshScene {
    /// Creates the scene for targets of `color_format`.
    pub fn new<D: Device>(device: &mut D, color_format: Format) -> Result<Self> {
        let (vertices, indices) = cube();
        let index_count = indices.len() as u32;
        let vertices =
            create_static_buffer(device, bytes_of(&vertices), BufferUsage::VERTEX, "cube")?;
        let indices = create_static_buffer(
            device,
            bytes_of(&indices),
            BufferUsage::INDEX,
            "cube indices",
        )?;

        let (texture_desc, pixels) = checker_texture();
        let texture = device.create_texture(&texture_desc, "checker")?;
        device.upload_texture(texture, &pixels, Access::ShaderRead)?;
        let sampler = device.create_sampler(&SamplerDesc::LINEAR_REPEAT)?;

        let attributes = [
            VertexAttribute {
                location: 0,
                format: VertexFormat::Float32x3,
                offset: 0,
            },
            VertexAttribute {
                location: 1,
                format: VertexFormat::Float32x3,
                offset: 12,
            },
            VertexAttribute {
                location: 2,
                format: VertexFormat::Float32x2,
                offset: 24,
            },
        ];
        let pipeline = device.create_graphics_pipeline(&GraphicsPipelineDesc {
            label: "textured mesh",
            vertex: ShaderCode {
                bytes: MESH_SPV,
                entry_point: "vs_main",
            },
            fragment: Some(ShaderCode {
                bytes: MESH_SPV,
                entry_point: "fs_main",
            }),
            vertex_buffers: &[VertexBufferLayout {
                stride: std::mem::size_of::<MeshVertex>() as u32,
                step_mode: VertexStepMode::Vertex,
                attributes: &attributes,
            }],
            topology: PrimitiveTopology::TriangleList,
            cull_mode: CullMode::Back,
            front_face: FrontFace::CounterClockwise,
            color_targets: &[ColorTarget {
                format: color_format,
                blend: None,
            }],
            depth: Some(DepthState {
                format: DEPTH_FORMAT,
                write: true,
                compare: CompareOp::Less,
            }),
        })?;

        Ok(Self {
            pipeline,
            vertices,
            indices,
            index_count,
            texture,
            sampler,
        })
    }

    /// Draws the cube into `target` (`width` by `height` pixels), rotated
    /// for time `time` in seconds. The depth buffer is a transient texture
    /// of the graph.
    pub fn add_to_graph<D: Device>(
        &self,
        device: &D,
        graph: &mut RenderGraph<'_>,
        target: TextureId,
        width: u32,
        height: u32,
        time: f32,
    ) {
        let depth = graph.create_texture(
            "depth",
            TextureDesc::new_2d(width, height, DEPTH_FORMAT, TextureUsage::DEPTH_ATTACHMENT),
        );
        let aspect = width as f32 / height.max(1) as f32;
        let model = Mat4::from_rotation_y(time * 0.8) * Mat4::from_rotation_x(0.5 + time * 0.3);
        let view = Mat4::look_at_rh(Vec3::new(0.0, 0.0, 2.6), Vec3::ZERO, Vec3::Y);
        // A 45° field of view across the shorter side, so the cube also fits
        // a portrait target.
        let half_fov = 22.5f32.to_radians();
        let fov_y = if aspect < 1.0 {
            2.0 * (half_fov.tan() / aspect).atan()
        } else {
            2.0 * half_fov
        };
        let projection = Mat4::perspective_rh(fov_y, aspect, 0.1, 100.0);
        let light_world = Vec3::new(0.5, 0.8, 1.0).normalize();
        let light_object = model.inverse().transform_vector3(light_world).normalize();
        let push = MeshPush {
            mvp: (projection * view * model).to_cols_array(),
            light_dir: light_object.extend(0.0).into(),
            texture: device.texture_index(self.texture),
            sampler: device.sampler_index(self.sampler),
            _pad: [0; 2],
        };

        let (pipeline, vertices, indices, index_count) =
            (self.pipeline, self.vertices, self.indices, self.index_count);
        graph
            .add_pass("textured mesh")
            .color(target, LoadOp::Clear(CLEAR_COLOR), StoreOp::Store)
            .depth(depth, LoadOp::Clear(1.0), StoreOp::DontCare)
            .execute(move |cmd, _| {
                cmd.bind_pipeline(pipeline);
                cmd.bind_vertex_buffer(0, vertices, 0);
                cmd.bind_index_buffer(indices, 0, IndexFormat::U16);
                cmd.push_constants(bytes_of(&[push]));
                cmd.draw_indexed(0..index_count, 0, 0..1);
            });
    }

    /// Destroys the scene's resources.
    pub fn destroy<D: Device>(self, device: &mut D) {
        device.destroy_pipeline(self.pipeline);
        device.destroy_buffer(self.vertices);
        device.destroy_buffer(self.indices);
        device.destroy_texture(self.texture);
        device.destroy_sampler(self.sampler);
    }
}
