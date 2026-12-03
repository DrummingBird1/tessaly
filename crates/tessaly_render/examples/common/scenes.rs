//! Scenes shared by the examples and the image-comparison tests.
//!
//! Each scene creates its GPU resources once and adds its passes to a render
//! graph every frame. The output depends only on the arguments, so tests can
//! render a frame and compare it with a reference image.

#![allow(dead_code)] // Each example and test uses only some of the scenes.

use tessaly_assets::{
    MaterialData, MeshData, NodeData, SceneData, Submesh, TextureData, TextureFormat, Vertex,
    generate_mips, generate_tangents,
};
use tessaly_ecs::World;
use tessaly_jobs::JobSystem;
use tessaly_math::{Aabb, Mat4, Quat, Transform, Vec3, perspective_short_side};
use tessaly_render::encode::{CookTarget, encode_scene};
use tessaly_render::{
    Camera, GpuScene, Light, Lighting, RenderGraph, RenderStats, SceneRenderer, TextureId,
};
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
        let model = Mat4::from_rotation_y(time * 0.8) * Mat4::from_rotation_x(0.5 + time * 0.3);
        let view = Mat4::look_at_rh(Vec3::new(0.0, 0.0, 2.6), Vec3::ZERO, Vec3::Y);
        self.add_cubes(device, graph, target, (width, height), view, &[model]);
    }

    /// Draws one cube per model matrix into `target` (`size` in pixels),
    /// seen through `view`.
    pub fn add_cubes<D: Device>(
        &self,
        device: &D,
        graph: &mut RenderGraph<'_>,
        target: TextureId,
        size: (u32, u32),
        view: Mat4,
        models: &[Mat4],
    ) {
        let (width, height) = size;
        let depth = graph.create_texture(
            "depth",
            TextureDesc::new_2d(width, height, DEPTH_FORMAT, TextureUsage::DEPTH_ATTACHMENT),
        );
        let aspect = width as f32 / height.max(1) as f32;
        // A 45° field of view across the shorter side, so the scene also
        // fits a portrait target.
        let projection = perspective_short_side(45f32.to_radians(), aspect, 0.1, 100.0);
        let view_projection = projection * view;
        let light_world = Vec3::new(0.5, 0.8, 1.0).normalize();
        let texture = device.texture_index(self.texture);
        let sampler = device.sampler_index(self.sampler);
        let pushes: Vec<MeshPush> = models
            .iter()
            .map(|model| MeshPush {
                mvp: (view_projection * *model).to_cols_array(),
                light_dir: model
                    .inverse()
                    .transform_vector3(light_world)
                    .normalize()
                    .extend(0.0)
                    .into(),
                texture,
                sampler,
                _pad: [0; 2],
            })
            .collect();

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
                for push in &pushes {
                    cmd.push_constants(bytes_of(std::slice::from_ref(push)));
                    cmd.draw_indexed(0..index_count, 0, 0..1);
                }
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

/// Makes a cube spin around `axis` and bob up and down around `home`.
#[derive(Clone, Copy, Debug)]
pub struct Spin {
    pub axis: Vec3,
    pub speed: f32,
    pub phase: f32,
    pub home: Vec3,
}

/// A grid of spinning cubes stored as ECS entities. A system updates their
/// transforms in parallel on the job system; the renderer draws one cube per
/// entity with a `Transform`.
pub struct CubeFieldScene {
    mesh: MeshScene,
    world: World,
    jobs: JobSystem,
}

impl CubeFieldScene {
    /// Cubes per side of the grid.
    pub const GRID: i32 = 9;

    /// Creates the scene for targets of `color_format`.
    pub fn new<D: Device>(device: &mut D, color_format: Format) -> Result<Self> {
        let mesh = MeshScene::new(device, color_format)?;
        let mut world = World::new();
        let half = (Self::GRID - 1) as f32 * 0.5;
        for z in 0..Self::GRID {
            for x in 0..Self::GRID {
                let i = (z * Self::GRID + x) as f32;
                let home = Vec3::new((x as f32 - half) * 1.2, 0.0, (z as f32 - half) * 1.2);
                let axis = Vec3::new(1.0 + (i * 0.37).sin(), 1.0, (i * 0.91).cos()).normalize();
                world.spawn((
                    Transform::from_translation(home).with_scale(0.6),
                    Spin {
                        axis,
                        speed: 0.6 + (i * 0.53).sin().abs(),
                        phase: i * 0.7,
                        home,
                    },
                ));
            }
        }
        let mut scene = Self {
            mesh,
            world,
            jobs: JobSystem::with_default_workers(),
        };
        scene.update(0.0);
        Ok(scene)
    }

    /// Number of cube entities.
    pub fn cube_count(&self) -> usize {
        self.world.query::<&Transform>().len()
    }

    /// Moves every cube to its pose at `time` seconds.
    pub fn update(&mut self, time: f32) {
        self.world
            .query_mut::<(&mut Transform, &Spin)>()
            .par_for_each(&self.jobs, 16, |(transform, spin)| {
                transform.rotation =
                    Quat::from_axis_angle(spin.axis, spin.phase + spin.speed * time);
                transform.translation =
                    spin.home + Vec3::Y * 0.25 * (time * 2.0 + spin.phase).sin();
            });
    }

    /// Draws the cubes into `target` (`width` by `height` pixels).
    pub fn add_to_graph<D: Device>(
        &self,
        device: &D,
        graph: &mut RenderGraph<'_>,
        target: TextureId,
        width: u32,
        height: u32,
    ) {
        let models: Vec<Mat4> = self
            .world
            .query::<&Transform>()
            .into_iter()
            .map(Transform::to_matrix)
            .collect();
        let view = Mat4::look_at_rh(
            Vec3::new(0.0, 11.0, 14.0),
            Vec3::new(0.0, -1.0, 0.0),
            Vec3::Y,
        );
        self.mesh
            .add_cubes(device, graph, target, (width, height), view, &models);
    }

    /// Destroys the scene's resources.
    pub fn destroy<D: Device>(self, device: &mut D) {
        self.mesh.destroy(device);
    }
}

/// A UV sphere of radius 1 with `rings` latitude and `segments` longitude
/// steps, built through the asset types so it gets tangents like an
/// imported mesh.
fn sphere_mesh(rings: u32, segments: u32, material: u32) -> MeshData {
    let mut vertices = Vec::new();
    for ring in 0..=rings {
        let v = ring as f32 / rings as f32;
        let theta = v * std::f32::consts::PI;
        for segment in 0..=segments {
            let u = segment as f32 / segments as f32;
            let phi = u * std::f32::consts::TAU;
            let n = Vec3::new(
                theta.sin() * phi.cos(),
                theta.cos(),
                -theta.sin() * phi.sin(),
            );
            vertices.push(Vertex {
                position: n.into(),
                normal: n.into(),
                uv: [u, v],
                ..Vertex::default()
            });
        }
    }
    let mut indices = Vec::new();
    let row = segments + 1;
    for ring in 0..rings {
        for segment in 0..segments {
            let a = ring * row + segment;
            let b = a + row;
            indices.extend_from_slice(&[a, b, a + 1, a + 1, b, b + 1]);
        }
    }
    generate_tangents(&mut vertices, &indices);
    MeshData {
        name: "sphere".to_owned(),
        bounds: Aabb {
            min: Vec3::splat(-1.0),
            max: Vec3::ONE,
        },
        submeshes: vec![Submesh {
            first_index: 0,
            index_count: indices.len() as u32,
            material,
        }],
        vertices,
        indices,
    }
}

/// A square in the XZ plane facing +Y, `size` wide, with the texture
/// repeated `tiles` times.
fn ground_mesh(size: f32, tiles: f32, material: u32) -> MeshData {
    let h = size * 0.5;
    let mut vertices: Vec<Vertex> = [(-h, h), (h, h), (h, -h), (-h, -h)]
        .iter()
        .map(|&(x, z)| Vertex {
            position: [x, 0.0, z],
            normal: [0.0, 1.0, 0.0],
            uv: [(x / size + 0.5) * tiles, (z / size + 0.5) * tiles],
            ..Vertex::default()
        })
        .collect();
    let indices = vec![0, 1, 2, 0, 2, 3];
    generate_tangents(&mut vertices, &indices);
    MeshData {
        name: "ground".to_owned(),
        bounds: Aabb::from_points(vertices.iter().map(|v| Vec3::from(v.position))),
        submeshes: vec![Submesh {
            first_index: 0,
            index_count: 6,
            material,
        }],
        vertices,
        indices,
    }
}

/// A 64x64 checkerboard in sRGB, and a matching normal map with a rounded
/// bump in every cell.
fn ground_textures() -> (TextureData, TextureData) {
    const SIZE: u32 = 64;
    const CELL: u32 = 16;
    let mut color = Vec::new();
    let mut normals = Vec::new();
    for y in 0..SIZE {
        for x in 0..SIZE {
            let light = ((x / CELL) + (y / CELL)).is_multiple_of(2);
            color.extend_from_slice(if light {
                &[200, 196, 188, 255]
            } else {
                &[60, 62, 70, 255]
            });
            // A dome per cell: the normal tilts towards the cell edges.
            let cx = (x % CELL) as f32 + 0.5 - CELL as f32 * 0.5;
            let cy = (y % CELL) as f32 + 0.5 - CELL as f32 * 0.5;
            let slope = 0.9 / CELL as f32;
            let n = Vec3::new(cx * slope, -cy * slope, 1.0).normalize();
            normals.extend(n.to_array().map(|c| ((c * 0.5 + 0.5) * 255.0 + 0.5) as u8));
            normals.push(255);
        }
    }
    let texture = |name: &str, format, pixels| TextureData {
        name: name.to_owned(),
        width: SIZE,
        height: SIZE,
        format,
        mips: generate_mips(SIZE, SIZE, format, pixels),
    };
    (
        texture("ground color", TextureFormat::Rgba8Srgb, color),
        texture("ground normals", TextureFormat::Rgba8Unorm, normals),
    )
}

/// Spheres with metalness rising by row and roughness by column, above a
/// checkered, normal-mapped floor: a test of the PBR renderer, built in code
/// so it needs no downloaded assets.
pub fn pbr_test_scene() -> SceneData {
    const COLUMNS: u32 = 5;
    const ROWS: u32 = 3;
    let (ground_color, ground_normals) = ground_textures();
    let mut scene = SceneData {
        textures: vec![ground_color, ground_normals],
        ..SceneData::default()
    };
    scene.materials.push(MaterialData {
        name: "ground".to_owned(),
        metallic: 0.0,
        roughness: 0.8,
        base_color_texture: Some(0),
        normal_texture: Some(1),
        ..MaterialData::default()
    });
    scene.meshes.push(ground_mesh(14.0, 7.0, 0));
    scene.nodes.push(NodeData {
        name: "ground".to_owned(),
        parent: None,
        transform: Transform::IDENTITY,
        mesh: Some(0),
    });
    for row in 0..ROWS {
        for column in 0..COLUMNS {
            let material = scene.materials.len() as u32;
            scene.materials.push(MaterialData {
                name: format!("sphere {row} {column}"),
                base_color: [0.9, 0.55, 0.25, 1.0],
                metallic: row as f32 / (ROWS - 1) as f32,
                roughness: (column as f32 + 0.5) / COLUMNS as f32,
                ..MaterialData::default()
            });
            let mesh = scene.meshes.len() as u32;
            scene.meshes.push(sphere_mesh(24, 48, material));
            let x = (column as f32 - (COLUMNS - 1) as f32 * 0.5) * 1.1;
            let y = 0.55 + row as f32 * 1.1;
            scene.nodes.push(NodeData {
                name: format!("sphere {row} {column}"),
                parent: None,
                transform: Transform::from_translation(Vec3::new(x, y, 0.0)).with_scale(0.45),
                mesh: Some(mesh),
            });
        }
    }
    scene
}

/// The lights of the PBR test scene at `time` seconds: colored point lights
/// circling the spheres near the floor, and a spot light from above.
pub fn pbr_test_lights(time: f32) -> Vec<Light> {
    const COLORS: [[f32; 3]; 6] = [
        [1.0, 0.25, 0.2],
        [0.3, 1.0, 0.3],
        [0.25, 0.4, 1.0],
        [1.0, 0.8, 0.2],
        [0.9, 0.3, 1.0],
        [0.2, 0.9, 1.0],
    ];
    let mut lights: Vec<Light> = COLORS
        .iter()
        .enumerate()
        .map(|(i, &color)| {
            let angle = time * 0.5 + i as f32 * std::f32::consts::TAU / COLORS.len() as f32;
            Light::point(
                Vec3::new(angle.cos() * 3.4, 0.35, angle.sin() * 1.8),
                Vec3::from(color),
                4.0,
                3.5,
            )
        })
        .collect();
    lights.push(Light::spot(
        Vec3::new(-3.0, 4.0, 2.5),
        Vec3::new(0.25, -1.0, -0.2),
        Vec3::new(1.0, 0.95, 0.85),
        40.0,
        9.0,
        0.15,
        0.3,
    ));
    lights
}

/// The PBR test scene, rendered by the library's [`SceneRenderer`] with a
/// camera that circles it over time.
pub struct PbrScene {
    renderer: SceneRenderer,
    scene: GpuScene,
    /// What the last frame drew.
    pub stats: RenderStats,
}

impl PbrScene {
    /// Uploads the scene and creates the renderer for targets of
    /// `color_format`. Textures are compressed on the GPU for `textures`, as
    /// the cook tool would.
    pub fn new<D: Device>(
        device: &mut D,
        color_format: Format,
        textures: CookTarget,
    ) -> Result<Self> {
        let mut data = pbr_test_scene();
        encode_scene(device, &mut data, textures)?;
        let formats: Vec<_> = data.textures.iter().map(|t| t.format).collect();
        log::info!("PBR scene textures: {formats:?}");
        let scene = GpuScene::upload(device, &data)?;
        let renderer = match SceneRenderer::new(device, color_format) {
            Ok(renderer) => renderer,
            Err(err) => {
                scene.destroy(device);
                return Err(err);
            }
        };
        Ok(Self {
            renderer,
            scene,
            stats: RenderStats::default(),
        })
    }

    /// Draws the scene into `target` as seen at `time` seconds.
    pub fn add_to_graph<D: Device>(
        &mut self,
        device: &mut D,
        graph: &mut RenderGraph<'_>,
        target: TextureId,
        width: u32,
        height: u32,
        time: f32,
    ) -> Result<()> {
        let angle = (time * 0.25).sin() * 0.6;
        let position = Vec3::new(angle.sin() * 7.5, 3.2, angle.cos() * 7.5);
        let camera = Camera::look_at(position, Vec3::new(0.0, 1.4, 0.0), 45f32.to_radians());
        self.stats = self.renderer.add_to_graph(
            device,
            graph,
            &self.scene,
            &camera,
            &Lighting {
                lights: pbr_test_lights(time),
                ..Lighting::default()
            },
            target,
            width,
            height,
        )?;
        Ok(())
    }

    /// Destroys the scene's resources.
    pub fn destroy<D: Device>(self, device: &mut D) {
        self.renderer.destroy(device);
        self.scene.destroy(device);
    }
}
