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
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TextureFormat {
    /// 8-bit RGBA, sRGB-encoded color.
    Rgba8Srgb,
    /// 8-bit RGBA, linear data.
    Rgba8Unorm,
}

impl TextureFormat {
    /// Whether the color channels are sRGB-encoded.
    pub fn is_srgb(self) -> bool {
        matches!(self, Self::Rgba8Srgb)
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
