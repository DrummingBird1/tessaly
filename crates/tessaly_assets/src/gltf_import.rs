//! Import from glTF 2.0 (`.gltf` with external or embedded buffers, `.glb`).

use std::collections::HashMap;
use std::path::Path;

use gltf::image::Format;
use tessaly_math::{Aabb, Mat4, Quat, Transform, Vec3};

use crate::data::{
    AlphaMode, AnimatedProperty, AnimationData, ChannelData, Interpolation, MaterialData, MeshData,
    NodeData, SceneData, SkinData, SkinWeights, Submesh, TextureData, TextureFormat, Vertex,
};
use crate::error::{Error, Result};
use crate::process::{generate_mips, generate_normals, generate_tangents};

/// Imports a glTF file and the buffers and images it references.
pub fn import_gltf(path: impl AsRef<Path>) -> Result<SceneData> {
    let (document, buffers, images) = gltf::import(path).map_err(Error::gltf)?;
    Importer::new(&document, &buffers, &images).run()
}

/// Imports glTF from memory. External files cannot be resolved: buffers must
/// be embedded (the `.glb` binary chunk or data URIs), and images must be
/// stored in buffer views, as they are in most `.glb` files. Use
/// [`import_gltf`] for `.gltf` files with images given as URIs.
pub fn import_gltf_slice(bytes: &[u8]) -> Result<SceneData> {
    let (document, buffers, images) = gltf::import_slice(bytes).map_err(Error::gltf)?;
    Importer::new(&document, &buffers, &images).run()
}

struct Importer<'a> {
    document: &'a gltf::Document,
    buffers: &'a [gltf::buffer::Data],
    images: &'a [gltf::image::Data],
    scene: SceneData,
    /// (glTF image, sRGB) to texture index.
    textures: HashMap<(usize, bool), u32>,
    /// glTF material (`None` = the default material) to material index.
    materials: HashMap<Option<usize>, u32>,
    /// glTF mesh to mesh index.
    meshes: HashMap<usize, u32>,
    /// glTF node to node index.
    nodes: HashMap<usize, u32>,
    /// glTF skins in the order of their skin index, filled in after the
    /// nodes because their joints are nodes.
    skins: Vec<usize>,
}

impl<'a> Importer<'a> {
    fn new(
        document: &'a gltf::Document,
        buffers: &'a [gltf::buffer::Data],
        images: &'a [gltf::image::Data],
    ) -> Self {
        Self {
            document,
            buffers,
            images,
            scene: SceneData::default(),
            textures: HashMap::new(),
            materials: HashMap::new(),
            meshes: HashMap::new(),
            nodes: HashMap::new(),
            skins: Vec::new(),
        }
    }

    fn run(mut self) -> Result<SceneData> {
        let document = self.document;
        let roots: Vec<gltf::Node<'_>> = match document
            .default_scene()
            .or_else(|| document.scenes().next())
        {
            Some(scene) => scene.nodes().collect(),
            None => Vec::new(),
        };
        for node in roots {
            self.node(&node, None)?;
        }
        for (index, &skin) in self.skins.clone().iter().enumerate() {
            let skin = document.skins().nth(skin).expect("a skin of this document");
            let data = self.skin(&skin)?;
            debug_assert_eq!(self.scene.skins.len(), index);
            self.scene.skins.push(data);
        }
        for animation in document.animations() {
            self.animation(&animation);
        }
        Ok(self.scene)
    }

    /// The joints and inverse bind matrices of a skin.
    fn skin(&self, skin: &gltf::Skin<'_>) -> Result<SkinData> {
        let name = skin.name().unwrap_or_default().to_owned();
        let joints = skin
            .joints()
            .map(|joint| {
                self.nodes.get(&joint.index()).copied().ok_or_else(|| {
                    Error::Unsupported(format!(
                        "skin {name:?}: joint {} is not in the scene",
                        joint.index()
                    ))
                })
            })
            .collect::<Result<Vec<u32>>>()?;
        let reader = skin.reader(|buffer| Some(&self.buffers[buffer.index()].0[..]));
        let inverse_bind: Vec<Mat4> = match reader.read_inverse_bind_matrices() {
            Some(matrices) => matrices.map(|m| Mat4::from_cols_array_2d(&m)).collect(),
            None => vec![Mat4::IDENTITY; joints.len()],
        };
        if inverse_bind.len() != joints.len() {
            return Err(Error::Unsupported(format!(
                "skin {name:?}: {} joints but {} inverse bind matrices",
                joints.len(),
                inverse_bind.len()
            )));
        }
        if joints.len() > usize::from(u16::MAX) {
            return Err(Error::Unsupported(format!(
                "skin {name:?}: more than 65535 joints"
            )));
        }
        Ok(SkinData {
            name,
            joints,
            inverse_bind,
        })
    }

    /// Imports the channels of an animation that drive imported nodes'
    /// transforms. Morph target weights are not supported and skipped.
    fn animation(&mut self, animation: &gltf::Animation<'_>) {
        use gltf::animation::util::ReadOutputs;

        let mut channels = Vec::new();
        for channel in animation.channels() {
            let Some(&node) = self.nodes.get(&channel.target().node().index()) else {
                continue;
            };
            let reader = channel.reader(|buffer| Some(&self.buffers[buffer.index()]));
            let (Some(times), Some(outputs)) = (reader.read_inputs(), reader.read_outputs()) else {
                continue;
            };
            let (property, values): (AnimatedProperty, Vec<[f32; 4]>) = match outputs {
                ReadOutputs::Translations(v) => (
                    AnimatedProperty::Translation,
                    v.map(|[x, y, z]| [x, y, z, 0.0]).collect(),
                ),
                ReadOutputs::Rotations(v) => (AnimatedProperty::Rotation, v.into_f32().collect()),
                ReadOutputs::Scales(v) => (
                    AnimatedProperty::Scale,
                    v.map(|[x, y, z]| [x, y, z, 0.0]).collect(),
                ),
                ReadOutputs::MorphTargetWeights(_) => continue,
            };
            let interpolation = match channel.sampler().interpolation() {
                gltf::animation::Interpolation::Step => Interpolation::Step,
                gltf::animation::Interpolation::Linear => Interpolation::Linear,
                gltf::animation::Interpolation::CubicSpline => Interpolation::CubicSpline,
            };
            let times: Vec<f32> = times.collect();
            let per_key = if interpolation == Interpolation::CubicSpline {
                3
            } else {
                1
            };
            if times.is_empty() || values.len() != times.len() * per_key {
                log::warn!(
                    "skipping an animation channel of {:?} with {} keyframes and {} values",
                    animation.name().unwrap_or_default(),
                    times.len(),
                    values.len()
                );
                continue;
            }
            channels.push(ChannelData {
                node,
                property,
                interpolation,
                times,
                values,
            });
        }
        if channels.is_empty() {
            return;
        }
        let duration = channels
            .iter()
            .filter_map(|c| c.times.last().copied())
            .fold(0.0_f32, f32::max);
        self.scene.animations.push(AnimationData {
            name: animation.name().unwrap_or_default().to_owned(),
            duration,
            channels,
        });
    }

    fn node(&mut self, node: &gltf::Node<'_>, parent: Option<u32>) -> Result<()> {
        let (translation, rotation, scale) = node.transform().decomposed();
        let mesh = match node.mesh() {
            Some(mesh) => Some(self.mesh(&mesh)?),
            None => None,
        };
        let index = u32::try_from(self.scene.nodes.len()).expect("fewer than 2^32 nodes");
        self.nodes.insert(node.index(), index);
        let skin = node.skin().filter(|_| mesh.is_some()).map(|skin| {
            let position = self.skins.iter().position(|&s| s == skin.index());
            position.unwrap_or_else(|| {
                self.skins.push(skin.index());
                self.skins.len() - 1
            }) as u32
        });
        self.scene.nodes.push(NodeData {
            name: node.name().unwrap_or_default().to_owned(),
            parent,
            transform: Transform {
                translation: Vec3::from(translation),
                rotation: Quat::from_array(rotation),
                scale: Vec3::from(scale),
            },
            mesh,
            skin,
        });
        for child in node.children() {
            self.node(&child, Some(index))?;
        }
        Ok(())
    }

    fn mesh(&mut self, mesh: &gltf::Mesh<'_>) -> Result<u32> {
        if let Some(&index) = self.meshes.get(&mesh.index()) {
            return Ok(index);
        }
        let mut data = MeshData {
            name: mesh.name().unwrap_or_default().to_owned(),
            vertices: Vec::new(),
            indices: Vec::new(),
            submeshes: Vec::new(),
            bounds: Aabb::EMPTY,
            skin: Vec::new(),
        };
        for primitive in mesh.primitives() {
            if primitive.mode() != gltf::mesh::Mode::Triangles {
                log::warn!(
                    "mesh {:?}: skipping a primitive with mode {:?}; only triangle lists are supported",
                    data.name,
                    primitive.mode()
                );
                continue;
            }
            let material = self.material(&primitive.material())?;
            let (vertices, indices, skin) = self.primitive(&primitive, &data.name)?;
            let base = u32::try_from(data.vertices.len()).expect("fewer than 2^32 vertices");
            // Once any primitive is skinned, every vertex needs weights.
            if !skin.is_empty() && data.skin.len() < data.vertices.len() {
                data.skin
                    .resize(data.vertices.len(), SkinWeights::default());
            }
            if !skin.is_empty() || !data.skin.is_empty() {
                let mut skin = skin;
                skin.resize(vertices.len(), SkinWeights::default());
                data.skin.extend(skin);
            }
            data.submeshes.push(Submesh {
                first_index: data.indices.len() as u32,
                index_count: indices.len() as u32,
                material,
            });
            data.indices.extend(indices.iter().map(|i| i + base));
            data.vertices.extend(vertices);
        }
        data.bounds = Aabb::from_points(data.vertices.iter().map(|v| Vec3::from(v.position)));
        let index = self.scene.meshes.len() as u32;
        self.scene.meshes.push(data);
        self.meshes.insert(mesh.index(), index);
        Ok(index)
    }

    fn primitive(
        &self,
        primitive: &gltf::Primitive<'_>,
        mesh_name: &str,
    ) -> Result<(Vec<Vertex>, Vec<u32>, Vec<SkinWeights>)> {
        let reader = primitive.reader(|buffer| Some(&self.buffers[buffer.index()].0[..]));
        let positions = reader.read_positions().ok_or_else(|| {
            Error::Unsupported(format!("mesh {mesh_name:?}: a primitive has no positions"))
        })?;
        let mut vertices: Vec<Vertex> = positions
            .map(|position| Vertex {
                position,
                ..Vertex::default()
            })
            .collect();
        let indices: Vec<u32> = match reader.read_indices() {
            Some(indices) => indices.into_u32().collect(),
            None => (0..vertices.len() as u32).collect(),
        };
        if !indices.len().is_multiple_of(3) || indices.iter().any(|&i| i as usize >= vertices.len())
        {
            return Err(Error::Unsupported(format!(
                "mesh {mesh_name:?}: invalid triangle indices"
            )));
        }
        if let Some(uvs) = reader.read_tex_coords(0) {
            for (v, uv) in vertices.iter_mut().zip(uvs.into_f32()) {
                v.uv = uv;
            }
        }
        let has_normals = match reader.read_normals() {
            Some(normals) => {
                for (v, n) in vertices.iter_mut().zip(normals) {
                    v.normal = n;
                }
                true
            }
            None => {
                generate_normals(&mut vertices, &indices);
                false
            }
        };
        // Tangents are only meaningful with the normals they were made for.
        match reader.read_tangents().filter(|_| has_normals) {
            Some(tangents) => {
                for (v, t) in vertices.iter_mut().zip(tangents) {
                    v.tangent = t;
                }
            }
            None => generate_tangents(&mut vertices, &indices),
        }
        let skin = match (reader.read_joints(0), reader.read_weights(0)) {
            (Some(joints), Some(weights)) => joints
                .into_u16()
                .zip(weights.into_f32())
                .map(|(joints, weights)| {
                    let sum: f32 = weights.iter().sum();
                    if sum > 0.0 {
                        SkinWeights {
                            joints,
                            weights: weights.map(|w| w / sum),
                        }
                    } else {
                        SkinWeights::default()
                    }
                })
                .collect(),
            _ => Vec::new(),
        };
        if !skin.is_empty() && skin.len() != vertices.len() {
            return Err(Error::Unsupported(format!(
                "mesh {mesh_name:?}: {} vertices but {} skin weights",
                vertices.len(),
                skin.len()
            )));
        }
        Ok((vertices, indices, skin))
    }

    fn material(&mut self, material: &gltf::Material<'_>) -> Result<u32> {
        if let Some(&index) = self.materials.get(&material.index()) {
            return Ok(index);
        }
        let pbr = material.pbr_metallic_roughness();
        let emissive_strength = material.emissive_strength().unwrap_or(1.0);
        let data = MaterialData {
            name: material.name().unwrap_or_default().to_owned(),
            base_color: pbr.base_color_factor(),
            metallic: pbr.metallic_factor(),
            roughness: pbr.roughness_factor(),
            emissive: material.emissive_factor().map(|c| c * emissive_strength),
            normal_scale: material.normal_texture().map_or(1.0, |t| t.scale()),
            occlusion_strength: material.occlusion_texture().map_or(1.0, |t| t.strength()),
            base_color_texture: self
                .texture(pbr.base_color_texture().map(|t| t.texture()), true)?,
            metallic_roughness_texture: self
                .texture(pbr.metallic_roughness_texture().map(|t| t.texture()), false)?,
            normal_texture: self.texture(material.normal_texture().map(|t| t.texture()), false)?,
            occlusion_texture: self
                .texture(material.occlusion_texture().map(|t| t.texture()), false)?,
            emissive_texture: self
                .texture(material.emissive_texture().map(|t| t.texture()), true)?,
            alpha_mode: match material.alpha_mode() {
                gltf::material::AlphaMode::Opaque => AlphaMode::Opaque,
                gltf::material::AlphaMode::Mask => {
                    AlphaMode::Mask(material.alpha_cutoff().unwrap_or(0.5))
                }
                gltf::material::AlphaMode::Blend => AlphaMode::Blend,
            },
            double_sided: material.double_sided(),
        };
        let index = self.scene.materials.len() as u32;
        self.scene.materials.push(data);
        self.materials.insert(material.index(), index);
        Ok(index)
    }

    fn texture(&mut self, texture: Option<gltf::Texture<'_>>, srgb: bool) -> Result<Option<u32>> {
        let Some(texture) = texture else {
            return Ok(None);
        };
        let image_index = texture.source().index();
        if let Some(&index) = self.textures.get(&(image_index, srgb)) {
            return Ok(Some(index));
        }
        let image = &self.images[image_index];
        let rgba = to_rgba8(image).ok_or_else(|| {
            Error::Unsupported(format!(
                "image {image_index}: pixel format {:?}",
                image.format
            ))
        })?;
        let format = if srgb {
            TextureFormat::Rgba8Srgb
        } else {
            TextureFormat::Rgba8Unorm
        };
        let name = texture
            .name()
            .or_else(|| texture.source().name())
            .unwrap_or_default()
            .to_owned();
        let index = self.scene.textures.len() as u32;
        self.scene.textures.push(TextureData {
            name,
            width: image.width,
            height: image.height,
            format,
            mips: generate_mips(image.width, image.height, format, rgba),
        });
        self.textures.insert((image_index, srgb), index);
        Ok(Some(index))
    }
}

/// Converts decoded image pixels to RGBA8. 16-bit channels keep their high
/// byte. Returns `None` for floating-point images.
fn to_rgba8(image: &gltf::image::Data) -> Option<Vec<u8>> {
    let p = &image.pixels;
    let pixels = (image.width * image.height) as usize;
    let mut out = Vec::with_capacity(pixels * 4);
    let (channels, bytes) = match image.format {
        Format::R8 => (1, 1),
        Format::R8G8 => (2, 1),
        Format::R8G8B8 => (3, 1),
        Format::R8G8B8A8 => (4, 1),
        Format::R16 => (1, 2),
        Format::R16G16 => (2, 2),
        Format::R16G16B16 => (3, 2),
        Format::R16G16B16A16 => (4, 2),
        _ => return None,
    };
    if p.len() < pixels * channels * bytes {
        return None;
    }
    for i in 0..pixels {
        // 16-bit samples are little-endian in `gltf`'s decoded data, so the
        // high byte is the second one.
        let channel = |c: usize| p[(i * channels + c) * bytes + bytes - 1];
        let rgba = match channels {
            1 => [channel(0), channel(0), channel(0), 255],
            2 => [channel(0), channel(0), channel(0), channel(1)],
            3 => [channel(0), channel(1), channel(2), 255],
            _ => [channel(0), channel(1), channel(2), channel(3)],
        };
        out.extend_from_slice(&rgba);
    }
    Some(out)
}
