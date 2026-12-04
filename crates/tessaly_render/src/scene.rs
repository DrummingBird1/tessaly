//! Physically based rendering of cooked scenes.
//!
//! [`GpuScene::upload`] creates GPU resources for a [`SceneData`]. Each frame,
//! [`SceneRenderer::add_to_graph`] culls the scene's instances against the
//! camera, draws the visible ones with the glTF metallic-roughness model into
//! an HDR target, and tone maps the result into the output.
//!
//! Lighting is one directional light (the sun) with cascaded shadow maps (see
//! [`crate::shadow`]), point and spot lights culled into clusters (see
//! [`crate::lights`]), and hemisphere ambient light.

use tessaly_anim::skin_matrices;
use tessaly_assets::{AlphaMode, SceneData, Submesh, TextureFormat};
use tessaly_math::{Aabb, Frustum, Mat4, Vec3, perspective_short_side};

use tessaly_rhi::{
    Access, Buffer, BufferDesc, BufferUsage, ColorTarget, CommandList, CompareOp,
    ComputePipelineDesc, CullMode, DepthState, Device, Error, Format, FrontFace,
    GraphicsPipelineDesc, IndexFormat, LoadOp, MemoryLocation, Pipeline, PrimitiveTopology, Result,
    Sampler, SamplerDesc, ShaderCode, ShaderModule, StoreOp, Texture, TextureDesc, TextureUsage,
    VertexAttribute, VertexBufferLayout, VertexFormat, VertexStepMode,
};

use crate::graph::{RenderGraph, TextureId};
use crate::lights::{
    CLUSTER_BUFFER_SIZE, CLUSTER_COUNT, CLUSTERS_Z, GPU_LIGHT_SIZE, Light, MAX_LIGHTS,
};
use crate::shadow::{CASCADES, ShadowSettings, compute_cascades};

const PBR: ShaderModule<'static> = crate::include_shader!("shaders", "pbr", ["vs_main", "fs_main"]);
const TONEMAP: ShaderModule<'static> =
    crate::include_shader!("shaders", "tonemap", ["vs_main", "fs_main"]);
const SHADOW: ShaderModule<'static> =
    crate::include_shader!("shaders", "shadow", ["vs_main", "fs_masked"]);
const LIGHT_CULLING: ShaderModule<'static> =
    crate::include_shader!("shaders", "light_culling", ["cs_main"]);
const SKINNING: ShaderModule<'static> = crate::include_shader!("shaders", "skinning", ["cs_main"]);

/// Format of the HDR scene color target.
pub const HDR_FORMAT: Format = Format::Rgba16Float;
/// Format of the depth buffer.
pub const DEPTH_FORMAT: Format = Format::D32Float;
/// Format of the shadow atlas.
pub const SHADOW_FORMAT: Format = Format::D32Float;

const NO_TEXTURE: u32 = u32::MAX;
/// Size of `Material` in `pbr.slang`.
const MATERIAL_SIZE: usize = 80;
/// Size of `FrameData` in `scene_common.slang`.
const FRAME_DATA_SIZE: usize = 208 + CASCADES * 64 + 48;
/// Distance between frame data slots in the ring buffer.
const FRAME_SLOT_SIZE: u64 = 512;
/// Byte offset of `Push::extra0` in `scene_common.slang`.
const PUSH_EXTRA0: usize = 84;
const _: () = assert!(FRAME_DATA_SIZE as u64 <= FRAME_SLOT_SIZE);
/// Size of the lights of one frame in the light ring buffer.
const LIGHT_SLOT_SIZE: u64 = (MAX_LIGHTS * GPU_LIGHT_SIZE) as u64;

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
#[derive(Clone, Debug, PartialEq)]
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
    /// Point and spot lights. Up to [`MAX_LIGHTS`] are used.
    pub lights: Vec<Light>,
}

impl Default for Lighting {
    fn default() -> Self {
        Self {
            sun_direction: Vec3::new(0.4, 1.0, 0.3),
            sun_radiance: Vec3::new(3.2, 3.0, 2.8),
            sky: Vec3::new(0.30, 0.36, 0.45),
            ground: Vec3::new(0.10, 0.09, 0.08),
            exposure: 1.0,
            lights: Vec::new(),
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

/// A skinned mesh placed in the world, in the pose of its joints.
#[derive(Clone, Debug, PartialEq)]
pub struct SkinnedInstance {
    /// Index into the scene's meshes; the mesh must have skin weights.
    pub mesh: u32,
    /// Model-to-world matrix, applied after skinning.
    pub transform: Mat4,
    /// The skinning matrix of each joint, in model space (see
    /// `tessaly_anim::skin_matrices`).
    pub joints: Vec<Mat4>,
}

impl SkinnedInstance {
    /// Bounds that contain the skinned mesh: every vertex is a blend of
    /// its joints' matrices, so it lies inside the union of the mesh's
    /// bounds moved by each of them.
    fn bounds(&self, mesh: &Aabb) -> Aabb {
        if self.joints.is_empty() {
            return mesh.transformed(&self.transform);
        }
        self.joints
            .iter()
            .map(|joint| mesh.transformed(&(self.transform * *joint)))
            .fold(Aabb::EMPTY, Aabb::union)
    }
}

struct GpuMesh {
    /// Vertex and index buffers; `None` for a mesh without triangles.
    buffers: Option<(Buffer, Buffer)>,
    /// Skin weights, for skinned meshes.
    skin: Option<Buffer>,
    vertex_count: u32,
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
    masked: Vec<bool>,
    /// The meshes placed in the world, one per scene node with a mesh. They
    /// may be changed freely between frames.
    pub instances: Vec<Instance>,
    /// The skinned meshes placed in the world, one per scene node with a
    /// skinned mesh, in their rest pose. They may be changed freely
    /// between frames.
    pub skinned: Vec<SkinnedInstance>,
}

impl std::fmt::Debug for GpuScene {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GpuScene")
            .field("meshes", &self.meshes.len())
            .field("textures", &self.textures.len())
            .field("instances", &self.instances.len())
            .field("skinned", &self.skinned.len())
            .finish_non_exhaustive()
    }
}

impl GpuScene {
    /// Uploads a scene. Blocks until the data is on the GPU.
    pub fn upload<D: Device>(device: &mut D, scene: &SceneData) -> Result<Self> {
        let mut gpu = Self {
            meshes: Vec::new(),
            textures: Vec::new(),
            materials: None,
            double_sided: Vec::new(),
            masked: Vec::new(),
            instances: Vec::new(),
            skinned: Vec::new(),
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
            let format = rhi_format(texture.format);
            if !device.info().supports_format(format) {
                return Err(tessaly_rhi::Error::InvalidUsage(format!(
                    "texture {i} (`{}`) is {format:?}, which this GPU cannot sample;                      cook the scene for this platform",
                    texture.name
                )));
            }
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
            self.masked.push(cutoff >= 0.0);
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
                // The skinning pass reads skinned meshes' vertices.
                let usage = if mesh.skin.is_empty() {
                    BufferUsage::VERTEX
                } else {
                    BufferUsage::VERTEX | BufferUsage::STORAGE
                };
                let vertices = static_buffer(device, &mesh.vertex_bytes(), usage, &name)?;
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
            let skin = match (&buffers, mesh.skin.is_empty()) {
                (Some(_), false) => {
                    let name = label("skin", i, &mesh.name);
                    match static_buffer(device, &mesh.skin_bytes(), BufferUsage::STORAGE, &name) {
                        Ok(skin) => Some(skin),
                        Err(err) => {
                            if let Some((vertices, indices)) = buffers {
                                device.destroy_buffer(vertices);
                                device.destroy_buffer(indices);
                            }
                            return Err(err);
                        }
                    }
                }
                _ => None,
            };
            self.meshes.push(GpuMesh {
                buffers,
                skin,
                vertex_count: mesh.vertices.len() as u32,
                submeshes: mesh.submeshes.clone(),
                bounds: mesh.bounds,
            });
        }

        let world = scene.world_matrices();
        for (transform, node) in world.iter().zip(&scene.nodes) {
            let Some(mesh) = node.mesh else { continue };
            let skin = node
                .skin
                .filter(|_| self.meshes[mesh as usize].skin.is_some())
                .and_then(|skin| scene.skins.get(skin as usize));
            match skin {
                Some(skin) => self.skinned.push(SkinnedInstance {
                    mesh,
                    transform: Mat4::IDENTITY,
                    joints: skin_matrices(skin, &world),
                }),
                None => self.instances.push(Instance {
                    mesh,
                    transform: *transform,
                }),
            }
        }
        Ok(())
    }

    /// Number of meshes.
    pub fn mesh_count(&self) -> usize {
        self.meshes.len()
    }

    /// Bounds of every instance in world space.
    pub fn bounds(&self) -> Aabb {
        let skinned = self
            .skinned
            .iter()
            .map(|s| s.bounds(&self.meshes[s.mesh as usize].bounds));
        self.instances
            .iter()
            .map(|i| {
                self.meshes[i.mesh as usize]
                    .bounds
                    .transformed(&i.transform)
            })
            .chain(skinned)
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
            if let Some(skin) = mesh.skin {
                device.destroy_buffer(skin);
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
    /// Draw calls of the scene pass.
    pub draws: u32,
    /// Draw calls of all shadow cascades together.
    pub shadow_draws: u32,
    /// Point and spot lights used.
    pub lights: u32,
}

struct Draw {
    /// Double-sided for scene draws, alpha-masked for shadow draws.
    variant: bool,
    vertices: Buffer,
    indices: Buffer,
    /// Added to every index: where a skinned instance's vertices start in
    /// the skinned vertex buffer.
    base_vertex: i32,
    first_index: u32,
    index_count: u32,
    push: Vec<u8>,
}

/// The renderer's skinning buffers: for each frame slot, room for
/// `vertex_capacity` skinned vertices and `joint_capacity` joint matrices.
struct SkinningBuffers {
    vertices: Buffer,
    joints: Buffer,
    vertex_capacity: u32,
    joint_capacity: u32,
}

/// One frame's skinning: the buffer the vertices go to, where each skinned
/// instance of each scene starts in it (negative if it is not drawn), and
/// a dispatch (push constants and vertex count) per instance.
struct SkinFrame {
    buffer: Buffer,
    bases: Vec<Vec<i32>>,
    dispatches: Vec<(Vec<u8>, u32)>,
}

/// Draws [`GpuScene`]s with physically based shading and tone mapping.
pub struct SceneRenderer {
    /// How the sun's shadows are rendered; may be changed between frames.
    pub shadows: ShadowSettings,
    output_format: Format,
    shaders: SceneShaders,
    pipelines: Pipelines,
    frame_buffer: Buffer,
    light_buffer: Buffer,
    cluster_buffer: Buffer,
    skinning: Option<SkinningBuffers>,
    warned_lights: bool,
    slots: u32,
    next_slot: u32,
    sampler: Sampler,
    hdr_sampler: Sampler,
}

impl std::fmt::Debug for SceneRenderer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SceneRenderer")
            .field("shadows", &self.shadows)
            .field("output_format", &self.output_format)
            .finish_non_exhaustive()
    }
}

impl SceneRenderer {
    /// Creates the renderer for output targets of `output_format`, which
    /// should be an sRGB format, with the shaders built into the engine.
    pub fn new<D: Device>(device: &mut D, output_format: Format) -> Result<Self> {
        Self::with_shaders(device, output_format, SceneShaders::embedded())
    }

    /// Creates the renderer with the given shaders.
    pub fn with_shaders<D: Device>(
        device: &mut D,
        output_format: Format,
        shaders: SceneShaders,
    ) -> Result<Self> {
        let pipelines = Pipelines::create(device, output_format, &shaders)?;
        let mut created_samplers = Vec::new();
        let mut created_buffers = Vec::new();
        let result = (|| -> Result<Self> {
            let sampler = device.create_sampler(&SamplerDesc::LINEAR_REPEAT)?;
            created_samplers.push(sampler);
            let hdr_sampler = device.create_sampler(&SamplerDesc::NEAREST_CLAMP)?;
            created_samplers.push(hdr_sampler);
            let slots = device.info().frames_in_flight + 1;
            let mut buffer = |size, memory, label| {
                let buffer = device.create_buffer(
                    &BufferDesc {
                        size,
                        usage: BufferUsage::STORAGE,
                        memory,
                    },
                    label,
                )?;
                created_buffers.push(buffer);
                Ok::<_, tessaly_rhi::Error>(buffer)
            };
            let frame_buffer = buffer(
                u64::from(slots) * FRAME_SLOT_SIZE,
                MemoryLocation::CpuToGpu,
                "frame data",
            )?;
            let light_buffer = buffer(
                u64::from(slots) * LIGHT_SLOT_SIZE,
                MemoryLocation::CpuToGpu,
                "lights",
            )?;
            let cluster_buffer = buffer(CLUSTER_BUFFER_SIZE, MemoryLocation::GpuOnly, "clusters")?;
            Ok(Self {
                shadows: ShadowSettings::default(),
                output_format,
                shaders: shaders.clone(),
                pipelines,
                frame_buffer,
                light_buffer,
                cluster_buffer,
                skinning: None,
                warned_lights: false,
                slots,
                next_slot: 0,
                sampler,
                hdr_sampler,
            })
        })();
        if result.is_err() {
            pipelines.destroy(device);
            for sampler in created_samplers {
                device.destroy_sampler(sampler);
            }
            for buffer in created_buffers {
                device.destroy_buffer(buffer);
            }
        }
        result
    }

    /// Replaces the SPIR-V of one of the renderer's shaders (see
    /// [`SceneShaders::set`]) and rebuilds its pipelines, for hot-reload.
    /// Returns `Ok(false)` if the renderer does not use a shader of that
    /// name. If a pipeline cannot be built, the renderer keeps the shaders
    /// and pipelines it had.
    pub fn reload_shader<D: Device>(
        &mut self,
        device: &mut D,
        name: &str,
        spirv: Vec<u8>,
    ) -> Result<bool> {
        let mut shaders = self.shaders.clone();
        if !shaders.set(name, spirv) {
            return Ok(false);
        }
        let pipelines = Pipelines::create(device, self.output_format, &shaders)?;
        // The device destroys the old pipelines once the GPU is done with
        // the frames that use them.
        std::mem::replace(&mut self.pipelines, pipelines).destroy(device);
        self.shaders = shaders;
        Ok(true)
    }

    /// Adds the passes that draw `scene` from `camera` into `target`, which
    /// is `width` by `height` pixels: the shadow cascades (if enabled), the
    /// scene itself and tone mapping.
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
        self.add_scenes_to_graph(
            device,
            graph,
            &[scene],
            camera,
            lighting,
            target,
            width,
            height,
        )
    }

    /// Like [`add_to_graph`](Self::add_to_graph), drawing several scenes
    /// together, such as the models of an editor's world. They share the
    /// shadows, the lights and the depth buffer.
    #[allow(clippy::too_many_arguments)]
    pub fn add_scenes_to_graph<D: Device>(
        &mut self,
        device: &mut D,
        graph: &mut RenderGraph<'_>,
        scenes: &[&GpuScene],
        camera: &Camera,
        lighting: &Lighting,
        target: TextureId,
        width: u32,
        height: u32,
    ) -> Result<RenderStats> {
        let bounds = scenes
            .iter()
            .map(|scene| scene.bounds())
            .fold(Aabb::EMPTY, Aabb::union);
        let aspect = width as f32 / height.max(1) as f32;
        let projection = camera.projection(aspect);
        let view_projection = projection * camera.view;
        let sun = lighting.sun_direction.normalize_or(Vec3::Y);
        let settings = self.shadows;
        let resolution = settings.resolution.max(1);
        let cascades = settings
            .enabled
            .then(|| compute_cascades(camera, aspect, sun, &bounds, &settings));

        let slot = self.next_slot;
        self.next_slot = (self.next_slot + 1) % self.slots;
        let frame_offset = u64::from(slot) * FRAME_SLOT_SIZE;
        // The camera looks down the view space's -z axis.
        let forward = -camera.view.row(2).truncate().normalize_or(Vec3::NEG_Z);
        let (splits, texels, matrices) = cascades.map_or(
            ([0.0; CASCADES], [0.0; CASCADES], [Mat4::IDENTITY; CASCADES]),
            |c| (c.splits, c.texel_sizes, c.matrices),
        );
        let shadow_params = [
            1.0 / (2 * resolution) as f32,
            settings.depth_bias,
            settings.normal_bias,
            0.0,
        ];

        // Lights go to their own ring buffer, in the same slot as the frame.
        if lighting.lights.len() > MAX_LIGHTS && !self.warned_lights {
            log::warn!(
                "{} lights in a frame; only the first {MAX_LIGHTS} are used",
                lighting.lights.len()
            );
            self.warned_lights = true;
        }
        let lights = &lighting.lights[..lighting.lights.len().min(MAX_LIGHTS)];
        let light_offset = u64::from(slot) * LIGHT_SLOT_SIZE;
        if !lights.is_empty() {
            let mut bytes = Vec::with_capacity(lights.len() * GPU_LIGHT_SIZE);
            for light in lights {
                light.write_gpu(&camera.view, &mut bytes);
            }
            device.write_buffer(self.light_buffer, light_offset, &bytes)?;
        }
        let cluster_params = [
            projection.x_axis.x,
            projection.y_axis.y,
            CLUSTERS_Z as f32 / (camera.far / camera.near).ln(),
            camera.near,
        ];
        let cluster_screen = [width as f32, height as f32, 0.0, 0.0];
        let cluster_info = [
            device.buffer_index(self.light_buffer),
            light_offset as u32,
            lights.len() as u32,
            device.buffer_index(self.cluster_buffer),
        ]
        .map(f32::from_bits);

        let mut frame = Vec::with_capacity(FRAME_DATA_SIZE);
        for v in view_projection
            .to_cols_array()
            .iter()
            .chain(&camera.position.extend(1.0).to_array())
            .chain(&sun.extend(0.0).to_array())
            .chain(&lighting.sun_radiance.extend(0.0).to_array())
            .chain(&lighting.sky.extend(0.0).to_array())
            .chain(&lighting.ground.extend(0.0).to_array())
            .chain(&forward.extend(0.0).to_array())
            .chain(&splits)
            .chain(&texels)
            .chain(&shadow_params)
            .chain(matrices.iter().flat_map(Mat4::as_ref))
            .chain(&cluster_params)
            .chain(&cluster_screen)
            .chain(&cluster_info)
        {
            frame.extend_from_slice(&v.to_le_bytes());
        }
        debug_assert_eq!(frame.len(), FRAME_DATA_SIZE);
        device.write_buffer(self.frame_buffer, frame_offset, &frame)?;

        let common = DrawCommon {
            frame_buffer: device.buffer_index(self.frame_buffer),
            frame_offset: frame_offset as u32,
            sampler: device.sampler_index(self.sampler),
        };
        let material_buffers: Vec<u32> = scenes
            .iter()
            .map(|scene| {
                scene
                    .materials
                    .map_or(0, |materials| device.buffer_index(materials))
            })
            .collect();
        let point_sampler = device.sampler_index(self.hdr_sampler);

        // Skinning first: the scene and shadow passes draw what it writes.
        let skin_frame = self.prepare_skinning(device, scenes, slot)?;
        let skinned_vertices = skin_frame.as_ref().map(|frame| {
            let id = graph.import_buffer(frame.buffer, Access::VertexBuffer, None);
            let pipeline = self.pipelines.skinning;
            let dispatches = frame.dispatches.clone();
            graph
                .add_pass("skinning")
                .buffer_access(id, Access::ShaderWrite)
                .execute(move |cmd, _| {
                    cmd.bind_pipeline(pipeline);
                    for (push, vertices) in &dispatches {
                        cmd.push_constants(push);
                        cmd.dispatch(vertices.div_ceil(64), 1, 1);
                    }
                });
            id
        });

        let frustum = Frustum::from_view_projection(&view_projection);
        let mut stats = RenderStats {
            instances: scenes
                .iter()
                .map(|s| (s.instances.len() + s.skinned.len()) as u32)
                .sum(),
            ..RenderStats::default()
        };
        let (mut draws, visible) = collect_draws(
            scenes,
            &material_buffers,
            skin_frame.as_ref(),
            &frustum,
            &common,
            NO_TEXTURE,
            |scene| &scene.double_sided,
        );
        stats.visible_instances = visible;
        stats.draws = draws.len() as u32;
        if cascades.is_some() {
            for draw in &mut draws {
                draw.push[PUSH_EXTRA0 + 4..PUSH_EXTRA0 + 8]
                    .copy_from_slice(&point_sampler.to_le_bytes());
            }
        }

        let atlas = cascades.map(|cascades| {
            let atlas = graph.create_texture(
                "shadow atlas",
                TextureDesc::new_2d(
                    2 * resolution,
                    2 * resolution,
                    SHADOW_FORMAT,
                    TextureUsage::DEPTH_ATTACHMENT | TextureUsage::SAMPLED,
                ),
            );
            let mut cascade_draws = Vec::with_capacity(CASCADES);
            for (i, matrix) in cascades.matrices.iter().enumerate() {
                let frustum = Frustum::from_view_projection(matrix);
                let (draws, _) = collect_draws(
                    scenes,
                    &material_buffers,
                    skin_frame.as_ref(),
                    &frustum,
                    &common,
                    i as u32,
                    |scene| &scene.masked,
                );
                stats.shadow_draws += draws.len() as u32;
                cascade_draws.push(draws);
            }
            let (opaque, masked) = (self.pipelines.shadow, self.pipelines.shadow_masked);
            let mut pass =
                graph
                    .add_pass("shadows")
                    .depth(atlas, LoadOp::Clear(1.0), StoreOp::Store);
            if let Some(skinned) = skinned_vertices {
                pass = pass.buffer_access(skinned, Access::VertexBuffer);
            }
            pass.execute(move |cmd, _| {
                for (i, draws) in cascade_draws.iter().enumerate() {
                    let i = i as u32;
                    cmd.set_viewport(
                        (i & 1) * resolution,
                        (i >> 1) * resolution,
                        resolution,
                        resolution,
                    );
                    record_draws(cmd, draws, opaque, masked);
                }
            });
            atlas
        });

        // Light culling: one thread per cluster.
        let clusters = (!lights.is_empty()).then(|| {
            let clusters = graph.import_buffer(self.cluster_buffer, Access::ShaderRead, None);
            let mut push = vec![0; 64];
            for u in [common.frame_buffer, common.frame_offset] {
                push.extend_from_slice(&u.to_le_bytes());
            }
            let culling = self.pipelines.light_culling;
            graph
                .add_pass("light culling")
                .buffer_access(clusters, Access::ShaderWrite)
                .execute(move |cmd, _| {
                    cmd.bind_pipeline(culling);
                    cmd.push_constants(&push);
                    cmd.dispatch(CLUSTER_COUNT.div_ceil(64), 1, 1);
                });
            clusters
        });
        stats.lights = lights.len() as u32;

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
        let (pipeline, pipeline_double_sided) =
            (self.pipelines.scene, self.pipelines.scene_double_sided);
        let mut pass = graph
            .add_pass("scene")
            .color(hdr, LoadOp::Clear(background), StoreOp::Store)
            .depth(depth, LoadOp::Clear(1.0), StoreOp::DontCare);
        if let Some(atlas) = atlas {
            pass = pass.read_texture(atlas);
        }
        if let Some(clusters) = clusters {
            pass = pass.buffer_access(clusters, Access::ShaderRead);
        }
        if let Some(skinned) = skinned_vertices {
            pass = pass.buffer_access(skinned, Access::VertexBuffer);
        }
        pass.execute(move |cmd, ctx| {
            if let Some(atlas) = atlas {
                let index = ctx.texture_index(atlas).to_le_bytes();
                for draw in &mut draws {
                    draw.push[PUSH_EXTRA0..PUSH_EXTRA0 + 4].copy_from_slice(&index);
                }
            }
            record_draws(cmd, &draws, pipeline, pipeline_double_sided);
        });

        let (tonemap, hdr_sampler, exposure) =
            (self.pipelines.tonemap, point_sampler, lighting.exposure);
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

    /// Makes room for this frame's skinned vertices and joint matrices in
    /// slot `slot`, writes the matrices and returns the dispatches, or
    /// `None` if nothing is skinned.
    fn prepare_skinning<D: Device>(
        &mut self,
        device: &mut D,
        scenes: &[&GpuScene],
        slot: u32,
    ) -> Result<Option<SkinFrame>> {
        let drawable = |scene: &GpuScene, s: &SkinnedInstance| {
            let mesh = &scene.meshes[s.mesh as usize];
            (mesh.skin.is_some() && mesh.buffers.is_some() && !s.joints.is_empty())
                .then_some(mesh.vertex_count)
        };
        let (mut vertex_total, mut joint_total) = (0_u64, 0_u64);
        for scene in scenes {
            for s in &scene.skinned {
                if let Some(count) = drawable(scene, s) {
                    vertex_total += u64::from(count);
                    joint_total += s.joints.len() as u64;
                }
            }
        }
        if vertex_total == 0 {
            return Ok(None);
        }
        let fits = self.skinning.as_ref().is_some_and(|b| {
            u64::from(b.vertex_capacity) >= vertex_total
                && u64::from(b.joint_capacity) >= joint_total
        });
        if !fits {
            if let Some(old) = self.skinning.take() {
                device.destroy_buffer(old.vertices);
                device.destroy_buffer(old.joints);
            }
            let vertex_capacity = vertex_total.next_power_of_two().max(1024);
            let joint_capacity = joint_total.next_power_of_two().max(64);
            let slots = u64::from(self.slots);
            let vertices = device.create_buffer(
                &BufferDesc {
                    size: slots * vertex_capacity * tessaly_assets::Vertex::SIZE as u64,
                    usage: BufferUsage::VERTEX | BufferUsage::STORAGE,
                    memory: MemoryLocation::GpuOnly,
                },
                "skinned vertices",
            )?;
            let joints = match device.create_buffer(
                &BufferDesc {
                    size: slots * joint_capacity * 64,
                    usage: BufferUsage::STORAGE,
                    memory: MemoryLocation::CpuToGpu,
                },
                "joint matrices",
            ) {
                Ok(joints) => joints,
                Err(err) => {
                    device.destroy_buffer(vertices);
                    return Err(err);
                }
            };
            self.skinning = Some(SkinningBuffers {
                vertices,
                joints,
                vertex_capacity: u32::try_from(vertex_capacity).map_err(|_| {
                    Error::InvalidUsage("too many skinned vertices in one frame".to_owned())
                })?,
                joint_capacity: u32::try_from(joint_capacity)
                    .map_err(|_| Error::InvalidUsage("too many joints in one frame".to_owned()))?,
            });
        }
        let buffers = self.skinning.as_ref().expect("created above");
        let vertex_base = slot * buffers.vertex_capacity;
        let joint_base = slot * buffers.joint_capacity;
        let (target, joint_buffer) = (
            device.buffer_index(buffers.vertices),
            device.buffer_index(buffers.joints),
        );
        let mut matrices = Vec::with_capacity(joint_total as usize * 64);
        let mut frame = SkinFrame {
            buffer: buffers.vertices,
            bases: Vec::with_capacity(scenes.len()),
            dispatches: Vec::new(),
        };
        let (mut next_vertex, mut next_joint) = (vertex_base, joint_base);
        for scene in scenes {
            let mut bases = Vec::with_capacity(scene.skinned.len());
            for s in &scene.skinned {
                let Some(count) = drawable(scene, s) else {
                    bases.push(-1);
                    continue;
                };
                let mesh = &scene.meshes[s.mesh as usize];
                let (source, _) = mesh.buffers.expect("checked by drawable");
                let weights = mesh.skin.expect("checked by drawable");
                let push = [
                    device.buffer_index(source),
                    device.buffer_index(weights),
                    joint_buffer,
                    next_joint * 64,
                    s.joints.len() as u32,
                    target,
                    next_vertex * tessaly_assets::Vertex::SIZE as u32,
                    count,
                ];
                frame
                    .dispatches
                    .push((push.iter().flat_map(|u| u.to_le_bytes()).collect(), count));
                bases.push(next_vertex as i32);
                for joint in &s.joints {
                    matrices.extend(joint.to_cols_array().iter().flat_map(|f| f.to_le_bytes()));
                }
                next_vertex += count;
                next_joint += s.joints.len() as u32;
            }
            frame.bases.push(bases);
        }
        device.write_buffer(buffers.joints, u64::from(joint_base) * 64, &matrices)?;
        Ok(Some(frame))
    }

    /// Destroys the renderer's resources.
    pub fn destroy<D: Device>(self, device: &mut D) {
        self.pipelines.destroy(device);
        device.destroy_buffer(self.frame_buffer);
        device.destroy_buffer(self.light_buffer);
        device.destroy_buffer(self.cluster_buffer);
        if let Some(skinning) = self.skinning {
            device.destroy_buffer(skinning.vertices);
            device.destroy_buffer(skinning.joints);
        }
        device.destroy_sampler(self.sampler);
        device.destroy_sampler(self.hdr_sampler);
    }
}

/// One shader of a [`SceneRenderer`]: the module built into the engine, or
/// SPIR-V that replaced it at run time.
#[derive(Clone, Debug)]
enum ShaderSlot {
    Embedded(ShaderModule<'static>),
    Reloaded(Vec<u8>),
}

impl ShaderSlot {
    fn module(&self) -> ShaderModule<'_> {
        match self {
            Self::Embedded(module) => *module,
            Self::Reloaded(spirv) => ShaderModule::spirv(spirv),
        }
    }
}

/// The shader modules a [`SceneRenderer`] builds its pipelines from.
#[derive(Clone, Debug)]
pub struct SceneShaders {
    pbr: ShaderSlot,
    shadow: ShaderSlot,
    tonemap: ShaderSlot,
    light_culling: ShaderSlot,
    skinning: ShaderSlot,
}

impl SceneShaders {
    /// The names of the shaders, as the stems of their `.slang` files in
    /// `crates/tessaly_render/shaders`.
    pub const NAMES: [&'static str; 5] = ["pbr", "shadow", "tonemap", "light_culling", "skinning"];

    /// The shaders built into the engine, for every backend.
    pub fn embedded() -> Self {
        Self {
            pbr: ShaderSlot::Embedded(PBR),
            shadow: ShaderSlot::Embedded(SHADOW),
            tonemap: ShaderSlot::Embedded(TONEMAP),
            light_culling: ShaderSlot::Embedded(LIGHT_CULLING),
            skinning: ShaderSlot::Embedded(SKINNING),
        }
    }

    fn slot(&self, name: &str) -> Option<&ShaderSlot> {
        match name {
            "pbr" => Some(&self.pbr),
            "shadow" => Some(&self.shadow),
            "tonemap" => Some(&self.tonemap),
            "light_culling" => Some(&self.light_culling),
            "skinning" => Some(&self.skinning),
            _ => None,
        }
    }

    /// The module of the shader called `name`, if it is one of
    /// [`NAMES`](Self::NAMES).
    pub fn module(&self, name: &str) -> Option<ShaderModule<'_>> {
        self.slot(name).map(ShaderSlot::module)
    }

    /// The SPIR-V of the shader called `name`, if it is one of
    /// [`NAMES`](Self::NAMES).
    pub fn spirv(&self, name: &str) -> Option<&[u8]> {
        self.module(name).map(|module| module.spirv)
    }

    /// Replaces the shader called `name` (one of [`NAMES`](Self::NAMES))
    /// with SPIR-V, for hot-reload; only the Vulkan backend can use the
    /// replaced shader. Returns `false`, changing nothing, for other names.
    pub fn set(&mut self, name: &str, spirv: Vec<u8>) -> bool {
        let slot = match name {
            "pbr" => &mut self.pbr,
            "shadow" => &mut self.shadow,
            "tonemap" => &mut self.tonemap,
            "light_culling" => &mut self.light_culling,
            "skinning" => &mut self.skinning,
            _ => return false,
        };
        *slot = ShaderSlot::Reloaded(spirv);
        true
    }
}

/// The pipelines of a [`SceneRenderer`], built together so that a reload
/// replaces all or none of them.
#[derive(Clone, Copy)]
struct Pipelines {
    scene: Pipeline,
    scene_double_sided: Pipeline,
    shadow: Pipeline,
    shadow_masked: Pipeline,
    tonemap: Pipeline,
    light_culling: Pipeline,
    skinning: Pipeline,
}

impl Pipelines {
    fn create<D: Device>(
        device: &mut D,
        output_format: Format,
        shaders: &SceneShaders,
    ) -> Result<Self> {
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
        let shadow_vertex_buffers = [VertexBufferLayout {
            attributes: &[attributes[0], attributes[3]],
            ..vertex_buffers[0]
        }];
        let hdr_target = [ColorTarget {
            format: HDR_FORMAT,
            blend: None,
        }];
        let scene_pipeline = |cull_mode, label| GraphicsPipelineDesc {
            label,
            vertex: ShaderCode::new(shaders.pbr.module(), "vs_main"),
            fragment: Some(ShaderCode::new(shaders.pbr.module(), "fs_main")),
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
        let shadow_pipeline = |fragment, label| GraphicsPipelineDesc {
            label,
            vertex: ShaderCode::new(shaders.shadow.module(), "vs_main"),
            fragment,
            vertex_buffers: &shadow_vertex_buffers,
            topology: PrimitiveTopology::TriangleList,
            // Both faces cast shadows, so open and double-sided meshes do
            // too.
            cull_mode: CullMode::None,
            front_face: FrontFace::CounterClockwise,
            color_targets: &[],
            depth: Some(DepthState {
                format: SHADOW_FORMAT,
                write: true,
                compare: CompareOp::Less,
            }),
        };
        let tonemap = GraphicsPipelineDesc {
            label: "tonemap",
            vertex: ShaderCode::new(shaders.tonemap.module(), "vs_main"),
            fragment: Some(ShaderCode::new(shaders.tonemap.module(), "fs_main")),
            vertex_buffers: &[],
            topology: PrimitiveTopology::TriangleList,
            cull_mode: CullMode::None,
            front_face: FrontFace::CounterClockwise,
            color_targets: &[ColorTarget {
                format: output_format,
                blend: None,
            }],
            depth: None,
        };

        // Every pipeline made so far, destroyed if a later one fails.
        let created = std::cell::RefCell::new(Vec::new());
        let graphics = |device: &mut D, desc: &GraphicsPipelineDesc<'_>| {
            let pipeline = device.create_graphics_pipeline(desc)?;
            created.borrow_mut().push(pipeline);
            Ok::<_, Error>(pipeline)
        };
        let compute = |device: &mut D, desc: &ComputePipelineDesc<'_>| {
            let pipeline = device.create_compute_pipeline(desc)?;
            created.borrow_mut().push(pipeline);
            Ok::<_, Error>(pipeline)
        };
        let result = (|| {
            let scene = graphics(device, &scene_pipeline(CullMode::Back, "pbr"))?;
            let scene_double_sided =
                graphics(device, &scene_pipeline(CullMode::None, "pbr double-sided"))?;
            let shadow = graphics(device, &shadow_pipeline(None, "shadow"))?;
            let shadow_masked = graphics(
                device,
                &shadow_pipeline(
                    Some(ShaderCode::new(shaders.shadow.module(), "fs_masked")),
                    "shadow masked",
                ),
            )?;
            let tonemap = graphics(device, &tonemap)?;
            let light_culling = compute(
                device,
                &ComputePipelineDesc {
                    label: "light culling",
                    shader: ShaderCode::new(shaders.light_culling.module(), "cs_main"),
                },
            )?;
            let skinning = compute(
                device,
                &ComputePipelineDesc {
                    label: "skinning",
                    shader: ShaderCode::new(shaders.skinning.module(), "cs_main"),
                },
            )?;
            Ok(Self {
                scene,
                scene_double_sided,
                shadow,
                shadow_masked,
                tonemap,
                light_culling,
                skinning,
            })
        })();
        if result.is_err() {
            for pipeline in created.into_inner() {
                device.destroy_pipeline(pipeline);
            }
        }
        result
    }

    fn destroy<D: Device>(self, device: &mut D) {
        for pipeline in [
            self.scene,
            self.scene_double_sided,
            self.shadow,
            self.shadow_masked,
            self.tonemap,
            self.light_culling,
            self.skinning,
        ] {
            device.destroy_pipeline(pipeline);
        }
    }
}

/// The RHI format of a cooked texture format.
pub fn rhi_format(format: TextureFormat) -> Format {
    match format {
        TextureFormat::Rgba8Srgb => Format::Rgba8Srgb,
        TextureFormat::Rgba8Unorm => Format::Rgba8Unorm,
        TextureFormat::Bc1Srgb => Format::Bc1Srgb,
        TextureFormat::Bc1Unorm => Format::Bc1Unorm,
        TextureFormat::Bc3Srgb => Format::Bc3Srgb,
        TextureFormat::Bc3Unorm => Format::Bc3Unorm,
        TextureFormat::Bc4Unorm => Format::Bc4Unorm,
        TextureFormat::Bc5Unorm => Format::Bc5Unorm,
        TextureFormat::Astc4x4Srgb => Format::Astc4x4Srgb,
        TextureFormat::Astc4x4Unorm => Format::Astc4x4Unorm,
    }
}

/// Values every draw's push constants share.
struct DrawCommon {
    frame_buffer: u32,
    frame_offset: u32,
    sampler: u32,
}

/// The draws of every submesh whose instance intersects `frustum`, sorted to
/// reduce state changes, and the number of those instances. Each scene's
/// materials are in `material_buffers` at the same index. `extra0` goes to
/// the push constant of the same name, and `variant(scene)[material]`
/// chooses between a draw's two pipelines.
#[allow(clippy::too_many_arguments)]
fn collect_draws(
    scenes: &[&GpuScene],
    material_buffers: &[u32],
    skin: Option<&SkinFrame>,
    frustum: &Frustum,
    common: &DrawCommon,
    extra0: u32,
    variant: impl Fn(&GpuScene) -> &[bool],
) -> (Vec<Draw>, u32) {
    let mut visible = 0;
    let mut draws = Vec::new();
    for (i, (&scene, &material_buffer)) in scenes.iter().zip(material_buffers).enumerate() {
        let variant = variant(scene);
        let skin = skin.map(|frame| (frame.buffer, &frame.bases[i][..]));
        collect_scene_draws(
            scene,
            material_buffer,
            skin,
            frustum,
            common,
            extra0,
            variant,
            &mut draws,
            &mut visible,
        );
    }
    // Fewer pipeline and buffer changes.
    draws.sort_by_key(|d| (d.variant, d.vertices.index(), d.vertices.generation()));
    (draws, visible)
}

/// The draws of one scene; `skin` is the skinned vertex buffer and where
/// each of the scene's skinned instances starts in it (negative if it is
/// not drawn).
#[allow(clippy::too_many_arguments)]
fn collect_scene_draws(
    scene: &GpuScene,
    material_buffer: u32,
    skin: Option<(Buffer, &[i32])>,
    frustum: &Frustum,
    common: &DrawCommon,
    extra0: u32,
    variant: &[bool],
    draws: &mut Vec<Draw>,
    visible: &mut u32,
) {
    let rigid = scene.instances.iter().filter_map(|instance| {
        let mesh = &scene.meshes[instance.mesh as usize];
        let (vertices, indices) = mesh.buffers?;
        let bounds = mesh.bounds.transformed(&instance.transform);
        Some((mesh, instance.transform, vertices, indices, 0, bounds))
    });
    let skinned = skin.into_iter().flat_map(|(buffer, bases)| {
        scene
            .skinned
            .iter()
            .zip(bases)
            .filter(|&(_, &base)| base >= 0)
            .filter_map(move |(instance, &base)| {
                let mesh = &scene.meshes[instance.mesh as usize];
                let (_, indices) = mesh.buffers?;
                let bounds = instance.bounds(&mesh.bounds);
                Some((mesh, instance.transform, buffer, indices, base, bounds))
            })
    });
    for (mesh, transform, vertices, indices, base_vertex, bounds) in rigid.chain(skinned) {
        if !frustum.intersects_aabb(&bounds) {
            continue;
        }
        *visible += 1;
        for submesh in &mesh.submeshes {
            let mut push = Vec::with_capacity(96);
            for f in transform.to_cols_array() {
                push.extend_from_slice(&f.to_le_bytes());
            }
            for u in [
                common.frame_buffer,
                common.frame_offset,
                material_buffer,
                submesh.material,
                common.sampler,
                extra0,
                0,
                0,
            ] {
                push.extend_from_slice(&u.to_le_bytes());
            }
            draws.push(Draw {
                variant: variant[submesh.material as usize],
                vertices,
                indices,
                base_vertex,
                first_index: submesh.first_index,
                index_count: submesh.index_count,
                push,
            });
        }
    }
}

/// Records `draws` with `pipeline`, or `variant_pipeline` for draws whose
/// variant flag is set.
fn record_draws(
    cmd: &mut dyn CommandList,
    draws: &[Draw],
    pipeline: Pipeline,
    variant_pipeline: Pipeline,
) {
    // The pipeline variant and the vertex and index buffers bound. Skinned
    // meshes share one vertex buffer, the skinning output, but each has its
    // own indices, so the two buffers are compared separately.
    let mut bound: Option<(bool, Buffer, Buffer)> = None;
    for draw in draws {
        if bound.map(|b| b.0) != Some(draw.variant) {
            cmd.bind_pipeline(if draw.variant {
                variant_pipeline
            } else {
                pipeline
            });
            bound = None;
        }
        if bound != Some((draw.variant, draw.vertices, draw.indices)) {
            cmd.bind_vertex_buffer(0, draw.vertices, 0);
            cmd.bind_index_buffer(draw.indices, 0, IndexFormat::U32);
            bound = Some((draw.variant, draw.vertices, draw.indices));
        }
        cmd.push_constants(&draw.push);
        cmd.draw_indexed(
            draw.first_index..draw.first_index + draw.index_count,
            draw.base_vertex,
            0..1,
        );
    }
}
