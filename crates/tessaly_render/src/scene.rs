//! Physically based rendering of cooked scenes.
//!
//! [`GpuScene::upload`] creates GPU resources for a [`SceneData`]. Each frame,
//! [`SceneRenderer::add_to_graph`] culls the scene's instances against the
//! camera, draws the visible ones with the glTF metallic-roughness model into
//! an HDR target, and tone maps the result into the output.
//!
//! Lighting is one directional light (the sun) plus hemisphere ambient light.
//! Clustered Forward+ local lights and shadows build on this in M2.

use tessaly_assets::{AlphaMode, SceneData, Submesh, TextureFormat};
use tessaly_math::{Aabb, Frustum, Mat4, Vec3, perspective_short_side};
use tessaly_rhi::{
    Access, Buffer, BufferDesc, BufferUsage, ColorTarget, CompareOp, CullMode, DepthState, Device,
    Format, FrontFace, GraphicsPipelineDesc, IndexFormat, LoadOp, MemoryLocation, Pipeline,
    PrimitiveTopology, Result, Sampler, SamplerDesc, ShaderCode, StoreOp, Texture, TextureDesc,
    TextureUsage, VertexAttribute, VertexBufferLayout, VertexFormat, VertexStepMode,
};

use crate::graph::{RenderGraph, TextureId};

const PBR_SPV: &[u8] = include_bytes!("../shaders/spirv/pbr.spv");
const TONEMAP_SPV: &[u8] = include_bytes!("../shaders/spirv/tonemap.spv");

/// Format of the HDR scene color target.
pub const HDR_FORMAT: Format = Format::Rgba16Float;
/// Format of the depth buffer.
pub const DEPTH_FORMAT: Format = Format::D32Float;

const NO_TEXTURE: u32 = u32::MAX;
/// Size of `Material` in `pbr.slang`.
const MATERIAL_SIZE: usize = 80;
/// Size of `FrameData` in `pbr.slang`.
const FRAME_DATA_SIZE: usize = 144;
/// Distance between frame data slots in the ring buffer.
const FRAME_SLOT_SIZE: u64 = 256;

/// The viewpoint of a frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Camera {
    /// World-to-view matrix.
    pub view: Mat4,
    /// Position in world space.
    pub position: Vec3,
    /// Field of view across the shorter side of the target, in radians.
    pub fov: f32,
    /// Distance of the near plane.
    pub near: f32,
    /// Distance of the far plane.
    pub far: f32,
}

impl Camera {
    /// A camera at `position` looking at `target`, with +Y up.
    pub fn look_at(position: Vec3, target: Vec3, fov: f32) -> Self {
        Self {
            view: Mat4::look_at_rh(position, target, Vec3::Y),
            position,
            fov,
            near: 0.05,
            far: 500.0,
        }
    }

    /// The projection matrix for a target with the given aspect ratio.
    pub fn projection(&self, aspect: f32) -> Mat4 {
        perspective_short_side(self.fov, aspect, self.near, self.far)
    }
}

/// The light of a frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lighting {
    /// Direction towards the sun (normalized when used).
    pub sun_direction: Vec3,
    /// Linear radiance of the sun.
    pub sun_radiance: Vec3,
    /// Ambient light from above.
    pub sky: Vec3,
    /// Ambient light from below.
    pub ground: Vec3,
    /// Multiplier applied before tone mapping.
    pub exposure: f32,
}

impl Default for Lighting {
    fn default() -> Self {
        Self {
            sun_direction: Vec3::new(0.4, 1.0, 0.3),
            sun_radiance: Vec3::new(3.2, 3.0, 2.8),
            sky: Vec3::new(0.30, 0.36, 0.45),
            ground: Vec3::new(0.10, 0.09, 0.08),
            exposure: 1.0,
        }
    }
}

/// One mesh placed in the world.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Instance {
    /// Index into the scene's meshes.
    pub mesh: u32,
    /// Object-to-world matrix.
    pub transform: Mat4,
}

struct GpuMesh {
    /// Vertex and index buffers; `None` for a mesh without triangles.
    buffers: Option<(Buffer, Buffer)>,
    submeshes: Vec<Submesh>,
    bounds: Aabb,
}

/// A scene's meshes, textures and materials on the GPU, and the instances
/// that place its meshes in the world.
pub struct GpuScene {
    meshes: Vec<GpuMesh>,
    textures: Vec<Texture>,
    materials: Option<Buffer>,
    double_sided: Vec<bool>,
    /// The meshes placed in the world, one per scene node with a mesh. They
    /// may be changed freely between frames.
    pub instances: Vec<Instance>,
}

impl GpuScene {
    /// Uploads a scene. Blocks until the data is on the GPU.
    pub fn upload<D: Device>(device: &mut D, scene: &SceneData) -> Result<Self> {
        let mut gpu = Self {
            meshes: Vec::new(),
            textures: Vec::new(),
            materials: None,
            double_sided: Vec::new(),
            instances: Vec::new(),
        };
        match gpu.fill(device, scene) {
            Ok(()) => Ok(gpu),
            Err(err) => {
                gpu.destroy(device);
                Err(err)
            }
        }
    }

    fn fill<D: Device>(&mut self, device: &mut D, scene: &SceneData) -> Result<()> {
        for (i, texture) in scene.textures.iter().enumerate() {
            let format = match texture.format {
                TextureFormat::Rgba8Srgb => Format::Rgba8Srgb,
                TextureFormat::Rgba8Unorm => Format::Rgba8Unorm,
            };
            let handle = device.create_texture(
                &TextureDesc {
                    width: texture.width,
                    height: texture.height,
                    mip_levels: texture.mips.len() as u32,
                    format,
                    usage: TextureUsage::SAMPLED | TextureUsage::TRANSFER_DST,
                },
                &label("texture", i, &texture.name),
            )?;
            self.textures.push(handle);
            device.upload_texture(handle, &texture.mips.concat(), Access::ShaderRead)?;
        }

        let mut materials = Vec::with_capacity(scene.materials.len().max(1) * MATERIAL_SIZE);
        let mut warned_blend = false;
        let defaults = [tessaly_assets::MaterialData::default()];
        let source = if scene.materials.is_empty() {
            &defaults[..]
        } else {
            &scene.materials[..]
        };
        for m in source {
            let texture = |t: Option<u32>| {
                t.map_or(NO_TEXTURE, |t| {
                    device.texture_index(self.textures[t as usize])
                })
            };
            let cutoff = match m.alpha_mode {
                AlphaMode::Opaque => -1.0,
                AlphaMode::Mask(cutoff) => cutoff,
                AlphaMode::Blend => {
                    if !warned_blend {
                        log::warn!("blended materials are drawn as opaque for now");
                        warned_blend = true;
                    }
                    -1.0
                }
            };
            let floats = [
                m.base_color[0],
                m.base_color[1],
                m.base_color[2],
                m.base_color[3],
                m.emissive[0],
                m.emissive[1],
                m.emissive[2],
                m.normal_scale,
                m.metallic,
                m.roughness,
                m.occlusion_strength,
                cutoff,
            ];
            let indices = [
                texture(m.base_color_texture),
                texture(m.metallic_roughness_texture),
                texture(m.normal_texture),
                texture(m.occlusion_texture),
                texture(m.emissive_texture),
                0,
                0,
                0,
            ];
            materials.extend(floats.iter().flat_map(|f| f.to_le_bytes()));
            materials.extend(indices.iter().flat_map(|i| i.to_le_bytes()));
            self.double_sided.push(m.double_sided);
        }
        debug_assert_eq!(materials.len(), source.len() * MATERIAL_SIZE);
        self.materials = Some(static_buffer(
            device,
            &materials,
            BufferUsage::STORAGE,
            "materials",
        )?);

        for (i, mesh) in scene.meshes.iter().enumerate() {
            let buffers = if mesh.indices.is_empty() {
                None
            } else {
                let name = label("mesh", i, &mesh.name);
                let vertices =
                    static_buffer(device, &mesh.vertex_bytes(), BufferUsage::VERTEX, &name)?;
                let indices =
                    match static_buffer(device, &mesh.index_bytes(), BufferUsage::INDEX, &name) {
                        Ok(indices) => indices,
                        Err(err) => {
                            device.destroy_buffer(vertices);
                            return Err(err);
                        }
                    };
                Some((vertices, indices))
            };
            self.meshes.push(GpuMesh {
                buffers,
                submeshes: mesh.submeshes.clone(),
                bounds: mesh.bounds,
            });
        }

        self.instances = scene
            .world_matrices()
            .into_iter()
            .zip(&scene.nodes)
            .filter_map(|(transform, node)| {
                Some(Instance {
                    mesh: node.mesh?,
                    transform,
                })
            })
            .collect();
        Ok(())
    }

    /// Number of meshes.
    pub fn mesh_count(&self) -> usize {
        self.meshes.len()
    }

    /// Bounds of every instance in world space.
    pub fn bounds(&self) -> Aabb {
        self.instances
            .iter()
            .map(|i| {
                self.meshes[i.mesh as usize]
                    .bounds
                    .transformed(&i.transform)
            })
            .fold(Aabb::EMPTY, Aabb::union)
    }

    /// Destroys the scene's resources. Frames that still use them finish
    /// first, because the device defers destruction.
    pub fn destroy<D: Device>(self, device: &mut D) {
        for mesh in self.meshes {
            if let Some((vertices, indices)) = mesh.buffers {
                device.destroy_buffer(vertices);
                device.destroy_buffer(indices);
            }
        }
        for texture in self.textures {
            device.destroy_texture(texture);
        }
        if let Some(materials) = self.materials {
            device.destroy_buffer(materials);
        }
    }
}

fn label(kind: &str, index: usize, name: &str) -> String {
    if name.is_empty() {
        format!("{kind} {index}")
    } else {
        format!("{kind} {index} ({name})")
    }
}

fn static_buffer<D: Device>(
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
    if let Err(err) = device.upload_buffer(buffer, 0, data) {
        device.destroy_buffer(buffer);
        return Err(err);
    }
    Ok(buffer)
}

/// What the last frame drew.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RenderStats {
    /// Instances in the scene.
    pub instances: u32,
    /// Instances inside the view frustum.
    pub visible_instances: u32,
    /// Draw calls.
    pub draws: u32,
}

struct Draw {
    double_sided: bool,
    mesh: u32,
    vertices: Buffer,
    indices: Buffer,
    first_index: u32,
    index_count: u32,
    push: Vec<u8>,
}

/// Draws [`GpuScene`]s with physically based shading and tone mapping.
pub struct SceneRenderer {
    pipeline: Pipeline,
    pipeline_double_sided: Pipeline,
    tonemap: Pipeline,
    frame_buffer: Buffer,
    slots: u32,
    next_slot: u32,
    sampler: Sampler,
    hdr_sampler: Sampler,
}

impl SceneRenderer {
    /// Creates the renderer for output targets of `output_format`, which
    /// should be an sRGB format.
    pub fn new<D: Device>(device: &mut D, output_format: Format) -> Result<Self> {
        let attributes = [
            (0, VertexFormat::Float32x3, 0),
            (1, VertexFormat::Float32x3, 12),
            (2, VertexFormat::Float32x4, 24),
            (3, VertexFormat::Float32x2, 40),
        ]
        .map(|(location, format, offset)| VertexAttribute {
            location,
            format,
            offset,
        });
        let vertex_buffers = [VertexBufferLayout {
            stride: tessaly_assets::Vertex::SIZE as u32,
            step_mode: VertexStepMode::Vertex,
            attributes: &attributes,
        }];
        let hdr_target = [ColorTarget {
            format: HDR_FORMAT,
            blend: None,
        }];
        let scene_pipeline = |cull_mode, label| GraphicsPipelineDesc {
            label,
            vertex: ShaderCode {
                bytes: PBR_SPV,
                entry_point: "vs_main",
            },
            fragment: Some(ShaderCode {
                bytes: PBR_SPV,
                entry_point: "fs_main",
            }),
            vertex_buffers: &vertex_buffers,
            topology: PrimitiveTopology::TriangleList,
            cull_mode,
            front_face: FrontFace::CounterClockwise,
            color_targets: &hdr_target,
            depth: Some(DepthState {
                format: DEPTH_FORMAT,
                write: true,
                compare: CompareOp::Less,
            }),
        };

        let mut created_pipelines = Vec::new();
        let mut created_samplers = Vec::new();
        let result = (|| -> Result<Self> {
            let pipeline =
                device.create_graphics_pipeline(&scene_pipeline(CullMode::Back, "pbr"))?;
            created_pipelines.push(pipeline);
            let pipeline_double_sided = device
                .create_graphics_pipeline(&scene_pipeline(CullMode::None, "pbr double-sided"))?;
            created_pipelines.push(pipeline_double_sided);
            let tonemap = device.create_graphics_pipeline(&GraphicsPipelineDesc {
                label: "tonemap",
                vertex: ShaderCode {
                    bytes: TONEMAP_SPV,
                    entry_point: "vs_main",
                },
                fragment: Some(ShaderCode {
                    bytes: TONEMAP_SPV,
                    entry_point: "fs_main",
                }),
                vertex_buffers: &[],
                topology: PrimitiveTopology::TriangleList,
                cull_mode: CullMode::None,
                front_face: FrontFace::CounterClockwise,
                color_targets: &[ColorTarget {
                    format: output_format,
                    blend: None,
                }],
                depth: None,
            })?;
            created_pipelines.push(tonemap);
            let sampler = device.create_sampler(&SamplerDesc::LINEAR_REPEAT)?;
            created_samplers.push(sampler);
            let hdr_sampler = device.create_sampler(&SamplerDesc::NEAREST_CLAMP)?;
            created_samplers.push(hdr_sampler);
            let slots = device.info().frames_in_flight + 1;
            let frame_buffer = device.create_buffer(
                &BufferDesc {
                    size: u64::from(slots) * FRAME_SLOT_SIZE,
                    usage: BufferUsage::STORAGE,
                    memory: MemoryLocation::CpuToGpu,
                },
                "frame data",
            )?;
            Ok(Self {
                pipeline,
                pipeline_double_sided,
                tonemap,
                frame_buffer,
                slots,
                next_slot: 0,
                sampler,
                hdr_sampler,
            })
        })();
        if result.is_err() {
            for pipeline in created_pipelines {
                device.destroy_pipeline(pipeline);
            }
            for sampler in created_samplers {
                device.destroy_sampler(sampler);
            }
        }
        result
    }

    /// Adds the passes that draw `scene` from `camera` into `target`, which
    /// is `width` by `height` pixels.
    ///
    /// Call once per frame: the frame data is written to the next of
    /// `frames_in_flight + 1` slots, so slots in use by the GPU are never
    /// overwritten.
    #[allow(clippy::too_many_arguments)]
    pub fn add_to_graph<D: Device>(
        &mut self,
        device: &mut D,
        graph: &mut RenderGraph<'_>,
        scene: &GpuScene,
        camera: &Camera,
        lighting: &Lighting,
        target: TextureId,
        width: u32,
        height: u32,
    ) -> Result<RenderStats> {
        let aspect = width as f32 / height.max(1) as f32;
        let view_projection = camera.projection(aspect) * camera.view;

        let slot = self.next_slot;
        self.next_slot = (self.next_slot + 1) % self.slots;
        let frame_offset = u64::from(slot) * FRAME_SLOT_SIZE;
        let sun = lighting.sun_direction.normalize_or(Vec3::Y);
        let mut frame = Vec::with_capacity(FRAME_DATA_SIZE);
        for v in view_projection
            .to_cols_array()
            .iter()
            .chain(&camera.position.extend(1.0).to_array())
            .chain(&sun.extend(0.0).to_array())
            .chain(&lighting.sun_radiance.extend(0.0).to_array())
            .chain(&lighting.sky.extend(0.0).to_array())
            .chain(&lighting.ground.extend(0.0).to_array())
        {
            frame.extend_from_slice(&v.to_le_bytes());
        }
        debug_assert_eq!(frame.len(), FRAME_DATA_SIZE);
        device.write_buffer(self.frame_buffer, frame_offset, &frame)?;

        let frustum = Frustum::from_view_projection(&view_projection);
        let frame_buffer = device.buffer_index(self.frame_buffer);
        let material_buffer = scene
            .materials
            .map_or(0, |materials| device.buffer_index(materials));
        let sampler = device.sampler_index(self.sampler);
        let mut stats = RenderStats {
            instances: scene.instances.len() as u32,
            ..RenderStats::default()
        };
        let mut draws = Vec::new();
        for instance in &scene.instances {
            let mesh = &scene.meshes[instance.mesh as usize];
            let Some((vertices, indices)) = mesh.buffers else {
                continue;
            };
            if !frustum.intersects_aabb(&mesh.bounds.transformed(&instance.transform)) {
                continue;
            }
            stats.visible_instances += 1;
            for submesh in &mesh.submeshes {
                let mut push = Vec::with_capacity(96);
                for f in instance.transform.to_cols_array() {
                    push.extend_from_slice(&f.to_le_bytes());
                }
                for u in [
                    frame_buffer,
                    frame_offset as u32,
                    material_buffer,
                    submesh.material,
                    sampler,
                    0,
                    0,
                    0,
                ] {
                    push.extend_from_slice(&u.to_le_bytes());
                }
                draws.push(Draw {
                    double_sided: scene.double_sided[submesh.material as usize],
                    mesh: instance.mesh,
                    vertices,
                    indices,
                    first_index: submesh.first_index,
                    index_count: submesh.index_count,
                    push,
                });
            }
        }
        // Fewer pipeline and buffer changes.
        draws.sort_by_key(|d| (d.double_sided, d.mesh));
        stats.draws = draws.len() as u32;

        let hdr = graph.create_texture(
            "scene color",
            TextureDesc::new_2d(
                width,
                height,
                HDR_FORMAT,
                TextureUsage::COLOR_ATTACHMENT | TextureUsage::SAMPLED,
            ),
        );
        let depth = graph.create_texture(
            "scene depth",
            TextureDesc::new_2d(width, height, DEPTH_FORMAT, TextureUsage::DEPTH_ATTACHMENT),
        );
        // Where nothing is drawn, the sky shows.
        let background = lighting.sky.extend(1.0).to_array();
        let (pipeline, pipeline_double_sided) = (self.pipeline, self.pipeline_double_sided);
        graph
            .add_pass("scene")
            .color(hdr, LoadOp::Clear(background), StoreOp::Store)
            .depth(depth, LoadOp::Clear(1.0), StoreOp::DontCare)
            .execute(move |cmd, _| {
                let mut bound: Option<(bool, Buffer)> = None;
                for draw in &draws {
                    if bound.map(|b| b.0) != Some(draw.double_sided) {
                        cmd.bind_pipeline(if draw.double_sided {
                            pipeline_double_sided
                        } else {
                            pipeline
                        });
                        bound = None;
                    }
                    if bound != Some((draw.double_sided, draw.vertices)) {
                        cmd.bind_vertex_buffer(0, draw.vertices, 0);
                        cmd.bind_index_buffer(draw.indices, 0, IndexFormat::U32);
                        bound = Some((draw.double_sided, draw.vertices));
                    }
                    cmd.push_constants(&draw.push);
                    cmd.draw_indexed(
                        draw.first_index..draw.first_index + draw.index_count,
                        0,
                        0..1,
                    );
                }
            });

        let (tonemap, hdr_sampler, exposure) = (
            self.tonemap,
            device.sampler_index(self.hdr_sampler),
            lighting.exposure,
        );
        graph
            .add_pass("tonemap")
            .read_texture(hdr)
            .color(target, LoadOp::DontCare, StoreOp::Store)
            .execute(move |cmd, ctx| {
                let mut push = Vec::with_capacity(16);
                for u in [ctx.texture_index(hdr), hdr_sampler, exposure.to_bits(), 0] {
                    push.extend_from_slice(&u.to_le_bytes());
                }
                cmd.bind_pipeline(tonemap);
                cmd.push_constants(&push);
                cmd.draw(0..3, 0..1);
            });
        Ok(stats)
    }

    /// Destroys the renderer's resources.
    pub fn destroy<D: Device>(self, device: &mut D) {
        device.destroy_pipeline(self.pipeline);
        device.destroy_pipeline(self.pipeline_double_sided);
        device.destroy_pipeline(self.tonemap);
        device.destroy_buffer(self.frame_buffer);
        device.destroy_sampler(self.sampler);
        device.destroy_sampler(self.hdr_sampler);
    }
}
