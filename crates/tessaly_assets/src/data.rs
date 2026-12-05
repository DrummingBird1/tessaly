//! Engine-side asset data, independent of the source format.

use tessaly_math::{Aabb, Mat4, Transform};

/// One vertex of a mesh, laid out for the GPU (48 bytes).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Vertex {
    /// Position in object space.
    pub position: [f32; 3],
    /// Unit normal.
    pub normal: [f32; 3],
    /// Unit tangent in `xyz`; `w` is the bitangent sign (+1 or -1).
    pub tangent: [f32; 4],
    /// Texture coordinates of the first set.
    pub uv: [f32; 2],
}

impl Vertex {
    /// Size of one vertex in bytes.
    pub const SIZE: usize = 48;
}

/// A range of a mesh's indices drawn with one material.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Submesh {
    /// First index.
    pub first_index: u32,
    /// Number of indices (a multiple of three).
    pub index_count: u32,
    /// Index into [`SceneData::materials`].
    pub material: u32,
}

/// Triangle geometry with one or more submeshes.
#[derive(Clone, Debug, PartialEq)]
pub struct MeshData {
    /// Name from the source file, possibly empty.
    pub name: String,
    /// Vertices.
    pub vertices: Vec<Vertex>,
    /// Triangle list indices into `vertices`.
    pub indices: Vec<u32>,
    /// Parts drawn with different materials.
    pub submeshes: Vec<Submesh>,
    /// Bounds of all vertices in object space.
    pub bounds: Aabb,
    /// For skinned meshes, the joints and weights of each vertex; empty
    /// otherwise.
    pub skin: Vec<SkinWeights>,
}

/// The joints that move a vertex, and how much each one does.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SkinWeights {
    /// Indices into the joints of the [`SkinData`] the mesh is drawn with.
    pub joints: [u16; 4],
    /// Weights of the joints, summing to 1.
    pub weights: [f32; 4],
}

impl Default for SkinWeights {
    /// The first joint alone.
    fn default() -> Self {
        Self {
            joints: [0; 4],
            weights: [1.0, 0.0, 0.0, 0.0],
        }
    }
}

impl SkinWeights {
    /// Size of one entry of [`MeshData::skin_bytes`] in bytes.
    pub const SIZE: usize = 24;
}

/// A skeleton: the nodes that act as joints of skinned meshes.
#[derive(Clone, Debug, PartialEq)]
pub struct SkinData {
    /// Name from the source file, possibly empty.
    pub name: String,
    /// The joints, as indices into [`SceneData::nodes`].
    pub joints: Vec<u32>,
    /// For each joint, the matrix that takes the mesh from model space into
    /// the joint's space in the bind pose.
    pub inverse_bind: Vec<Mat4>,
}

impl MeshData {
    /// The vertices as little-endian bytes in [`Vertex`] layout.
    pub fn vertex_bytes(&self) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(self.vertices.len() * Vertex::SIZE);
        for v in &self.vertices {
            for f in v
                .position
                .iter()
                .chain(&v.normal)
                .chain(&v.tangent)
                .chain(&v.uv)
            {
                bytes.extend_from_slice(&f.to_le_bytes());
            }
        }
        bytes
    }

    /// The skin weights as little-endian bytes: four `u16` joints, then
    /// four `f32` weights per vertex.
    pub fn skin_bytes(&self) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(self.skin.len() * SkinWeights::SIZE);
        for s in &self.skin {
            for j in s.joints {
                bytes.extend_from_slice(&j.to_le_bytes());
            }
            for w in s.weights {
                bytes.extend_from_slice(&w.to_le_bytes());
            }
        }
        bytes
    }

    /// The indices as little-endian `u32` bytes.
    pub fn index_bytes(&self) -> Vec<u8> {
        self.indices.iter().flat_map(|i| i.to_le_bytes()).collect()
    }
}

/// How a material's alpha channel is used.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum AlphaMode {
    /// Alpha is ignored.
    Opaque,
    /// Pixels with alpha below the cutoff are discarded.
    Mask(f32),
    /// Alpha blending.
    Blend,
}

/// A physically based metallic-roughness material (the glTF core model).
///
/// Texture fields index [`SceneData::textures`].
#[derive(Clone, Debug, PartialEq)]
pub struct MaterialData {
    /// Name from the source file, possibly empty.
    pub name: String,
    /// Linear base color and alpha, multiplied with the base color texture.
    pub base_color: [f32; 4],
    /// Metalness, multiplied with the texture's blue channel.
    pub metallic: f32,
    /// Perceptual roughness, multiplied with the texture's green channel.
    pub roughness: f32,
    /// Linear emitted color, multiplied with the emissive texture.
    pub emissive: [f32; 3],
    /// Scale of the normal map's x and y.
    pub normal_scale: f32,
    /// Strength of the occlusion map.
    pub occlusion_strength: f32,
    /// Base color in sRGB.
    pub base_color_texture: Option<u32>,
    /// Roughness in green, metalness in blue (linear).
    pub metallic_roughness_texture: Option<u32>,
    /// Tangent-space normals (linear).
    pub normal_texture: Option<u32>,
    /// Ambient occlusion in red (linear).
    pub occlusion_texture: Option<u32>,
    /// Emitted color in sRGB.
    pub emissive_texture: Option<u32>,
    /// How alpha is used.
    pub alpha_mode: AlphaMode,
    /// Whether back faces are drawn.
    pub double_sided: bool,
}

impl Default for MaterialData {
    fn default() -> Self {
        // The glTF default material.
        Self {
            name: String::new(),
            base_color: [1.0; 4],
            metallic: 1.0,
            roughness: 1.0,
            emissive: [0.0; 3],
            normal_scale: 1.0,
            occlusion_strength: 1.0,
            base_color_texture: None,
            metallic_roughness_texture: None,
            normal_texture: None,
            occlusion_texture: None,
            emissive_texture: None,
            alpha_mode: AlphaMode::Opaque,
            double_sided: false,
        }
    }
}

/// Pixel format of a cooked texture.
///
/// Import produces 8-bit RGBA; cooking for a platform compresses it into
/// blocks of 4x4 pixels: BC formats for desktop GPUs, ASTC for mobile ones.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum TextureFormat {
    /// 8-bit RGBA, sRGB-encoded color.
    Rgba8Srgb,
    /// 8-bit RGBA, linear data.
    Rgba8Unorm,
    /// BC1 (RGB with 1-bit alpha), sRGB-encoded color.
    Bc1Srgb,
    /// BC1, linear data.
    Bc1Unorm,
    /// BC3 (RGBA), sRGB-encoded color.
    Bc3Srgb,
    /// BC3, linear data.
    Bc3Unorm,
    /// BC4: one linear channel.
    Bc4Unorm,
    /// BC5: two linear channels, for normal maps.
    Bc5Unorm,
    /// ASTC LDR 4x4, sRGB-encoded color.
    Astc4x4Srgb,
    /// ASTC LDR 4x4, linear data.
    Astc4x4Unorm,
}

impl TextureFormat {
    /// Every format.
    pub const ALL: [Self; 10] = [
        Self::Rgba8Srgb,
        Self::Rgba8Unorm,
        Self::Bc1Srgb,
        Self::Bc1Unorm,
        Self::Bc3Srgb,
        Self::Bc3Unorm,
        Self::Bc4Unorm,
        Self::Bc5Unorm,
        Self::Astc4x4Srgb,
        Self::Astc4x4Unorm,
    ];

    /// Whether the color channels are sRGB-encoded.
    pub fn is_srgb(self) -> bool {
        matches!(
            self,
            Self::Rgba8Srgb | Self::Bc1Srgb | Self::Bc3Srgb | Self::Astc4x4Srgb
        )
    }

    /// Whether pixels are stored in compressed 4x4 blocks.
    pub fn is_compressed(self) -> bool {
        !matches!(self, Self::Rgba8Srgb | Self::Rgba8Unorm)
    }

    /// Size of a 4x4 block, or of one pixel for uncompressed formats, in
    /// bytes.
    pub fn bytes_per_block(self) -> u32 {
        match self {
            Self::Rgba8Srgb | Self::Rgba8Unorm => 4,
            Self::Bc1Srgb | Self::Bc1Unorm | Self::Bc4Unorm => 8,
            Self::Bc3Srgb
            | Self::Bc3Unorm
            | Self::Bc5Unorm
            | Self::Astc4x4Srgb
            | Self::Astc4x4Unorm => 16,
        }
    }

    /// Size in bytes of one mip level of `width` by `height` pixels. Partial
    /// blocks at the edges count as whole blocks.
    pub fn level_size(self, width: u32, height: u32) -> usize {
        let (width, height) = if self.is_compressed() {
            (width.div_ceil(4), height.div_ceil(4))
        } else {
            (width, height)
        };
        width as usize * height as usize * self.bytes_per_block() as usize
    }

    /// The matching `VkFormat` value, as stored in KTX2 files.
    pub fn vk_format(self) -> u32 {
        match self {
            Self::Rgba8Unorm => 37,
            Self::Rgba8Srgb => 43,
            Self::Bc1Unorm => 133,
            Self::Bc1Srgb => 134,
            Self::Bc3Unorm => 137,
            Self::Bc3Srgb => 138,
            Self::Bc4Unorm => 139,
            Self::Bc5Unorm => 141,
            Self::Astc4x4Unorm => 157,
            Self::Astc4x4Srgb => 158,
        }
    }

    /// The format with the given `VkFormat` value, if Tessaly supports it.
    pub fn from_vk_format(value: u32) -> Option<Self> {
        Self::ALL.into_iter().find(|f| f.vk_format() == value)
    }
}

/// A 2D texture with a full mip chain.
#[derive(Clone, Debug, PartialEq)]
pub struct TextureData {
    /// Name from the source file, possibly empty.
    pub name: String,
    /// Width of mip level 0.
    pub width: u32,
    /// Height of mip level 0.
    pub height: u32,
    /// Pixel format.
    pub format: TextureFormat,
    /// Pixels of each mip level, largest first.
    pub mips: Vec<Vec<u8>>,
}

/// A node of the scene hierarchy.
#[derive(Clone, Debug, PartialEq)]
pub struct NodeData {
    /// Name from the source file, possibly empty.
    pub name: String,
    /// Index of the parent node, which always comes earlier in the list.
    pub parent: Option<u32>,
    /// Transform relative to the parent.
    pub transform: Transform,
    /// Index into [`SceneData::meshes`].
    pub mesh: Option<u32>,
    /// Index into [`SceneData::skins`] for a skinned mesh. A skinned mesh
    /// follows its joints, and the node's own transform does not move it.
    pub skin: Option<u32>,
}

/// The property of a node an animation channel drives.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum AnimatedProperty {
    /// `Transform::translation`; values are `[x, y, z, 0]`.
    Translation,
    /// `Transform::rotation`; values are quaternions `[x, y, z, w]`.
    Rotation,
    /// `Transform::scale`; values are `[x, y, z, 0]`.
    Scale,
}

/// How values between keyframes are found.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Interpolation {
    /// The value of the previous keyframe.
    Step,
    /// Straight lines; rotations use spherical interpolation.
    Linear,
    /// Hermite splines: each keyframe has an in-tangent, a value and an
    /// out-tangent, in that order.
    CubicSpline,
}

/// Keyframes of one property of one node.
#[derive(Clone, Debug, PartialEq)]
pub struct ChannelData {
    /// Index into [`SceneData::nodes`].
    pub node: u32,
    /// What the channel animates.
    pub property: AnimatedProperty,
    /// How it interpolates.
    pub interpolation: Interpolation,
    /// Keyframe times in seconds, increasing.
    pub times: Vec<f32>,
    /// One value per keyframe, or three for [`Interpolation::CubicSpline`].
    pub values: Vec<[f32; 4]>,
}

/// A named animation of a scene's nodes.
#[derive(Clone, Debug, PartialEq)]
pub struct AnimationData {
    /// Name from the source file, possibly empty.
    pub name: String,
    /// The time of the last keyframe of any channel, in seconds.
    pub duration: f32,
    /// The animated properties.
    pub channels: Vec<ChannelData>,
}

/// Everything imported from one source file.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SceneData {
    /// Meshes.
    pub meshes: Vec<MeshData>,
    /// Materials. Every submesh refers to one; there is at least one if
    /// there is any mesh.
    pub materials: Vec<MaterialData>,
    /// Textures.
    pub textures: Vec<TextureData>,
    /// Nodes, parents before children.
    pub nodes: Vec<NodeData>,
    /// Animations of the nodes.
    pub animations: Vec<AnimationData>,
    /// Skeletons of skinned meshes.
    pub skins: Vec<SkinData>,
}

impl SceneData {
    /// The world matrix of every node, in node order.
    pub fn world_matrices(&self) -> Vec<Mat4> {
        let mut world: Vec<Mat4> = Vec::with_capacity(self.nodes.len());
        for node in &self.nodes {
            let local = node.transform.to_matrix();
            let matrix = match node.parent {
                Some(parent) => world[parent as usize] * local,
                None => local,
            };
            world.push(matrix);
        }
        world
    }

    /// Bounds of every mesh instance in world space.
    pub fn bounds(&self) -> Aabb {
        self.world_matrices()
            .iter()
            .zip(&self.nodes)
            .filter_map(|(matrix, node)| {
                let mesh = &self.meshes[node.mesh? as usize];
                Some(mesh.bounds.transformed(matrix))
            })
            .fold(Aabb::EMPTY, Aabb::union)
    }
}
