//! The cooked runtime format of a scene (`.tscene`).
//!
//! A little-endian binary file: the magic `TSCN`, a format version, then the
//! textures (each a name and a KTX2 file, see [`crate::ktx2`]), materials,
//! meshes, skins, nodes and animations. Strings are UTF-8 with a `u32`
//! length; optional indices use `u32::MAX` for "none". Reading validates
//! every index and size, so corrupt files produce an error, not a panic or an
//! out-of-bounds draw.

use tessaly_math::{Aabb, Mat4, Quat, Transform, Vec3};

use crate::data::{
    AlphaMode, AnimatedProperty, AnimationData, ChannelData, Interpolation, MaterialData, MeshData,
    NodeData, SceneData, SkinData, SkinWeights, Submesh, Vertex,
};
use crate::error::{AssetError, Result};
use crate::ktx2::{read_ktx2, write_ktx2};

const MAGIC: [u8; 4] = *b"TSCN";

/// Version of the cooked format. Increase it on every incompatible change.
pub const FORMAT_VERSION: u32 = 4;

const NONE: u32 = u32::MAX;

/// Serializes a scene to the cooked format.
pub fn write_scene(scene: &SceneData) -> Vec<u8> {
    let mut w = Writer(Vec::new());
    w.0.extend_from_slice(&MAGIC);
    w.u32(FORMAT_VERSION);

    w.len(scene.textures.len());
    for t in &scene.textures {
        w.str(&t.name);
        w.bytes(&write_ktx2(t));
    }

    w.len(scene.materials.len());
    for m in &scene.materials {
        w.str(&m.name);
        w.f32s(&m.base_color);
        w.f32(m.metallic);
        w.f32(m.roughness);
        w.f32s(&m.emissive);
        w.f32(m.normal_scale);
        w.f32(m.occlusion_strength);
        for texture in [
            m.base_color_texture,
            m.metallic_roughness_texture,
            m.normal_texture,
            m.occlusion_texture,
            m.emissive_texture,
        ] {
            w.opt(texture);
        }
        match m.alpha_mode {
            AlphaMode::Opaque => w.u32(0),
            AlphaMode::Mask(cutoff) => {
                w.u32(1);
                w.f32(cutoff);
            }
            AlphaMode::Blend => w.u32(2),
        }
        w.u32(u32::from(m.double_sided));
    }

    w.len(scene.meshes.len());
    for mesh in &scene.meshes {
        w.str(&mesh.name);
        w.len(mesh.vertices.len());
        for v in &mesh.vertices {
            w.f32s(&v.position);
            w.f32s(&v.normal);
            w.f32s(&v.tangent);
            w.f32s(&v.uv);
        }
        w.len(mesh.indices.len());
        for &i in &mesh.indices {
            w.u32(i);
        }
        w.len(mesh.submeshes.len());
        for s in &mesh.submeshes {
            w.u32(s.first_index);
            w.u32(s.index_count);
            w.u32(s.material);
        }
        w.f32s(&mesh.bounds.min.to_array());
        w.f32s(&mesh.bounds.max.to_array());
        w.len(mesh.skin.len());
        for s in &mesh.skin {
            w.u32(u32::from(s.joints[0]) | (u32::from(s.joints[1]) << 16));
            w.u32(u32::from(s.joints[2]) | (u32::from(s.joints[3]) << 16));
            w.f32s(&s.weights);
        }
    }

    w.len(scene.skins.len());
    for skin in &scene.skins {
        w.str(&skin.name);
        w.len(skin.joints.len());
        for (&joint, matrix) in skin.joints.iter().zip(&skin.inverse_bind) {
            w.u32(joint);
            w.f32s(&matrix.to_cols_array());
        }
    }

    w.len(scene.nodes.len());
    for n in &scene.nodes {
        w.str(&n.name);
        w.opt(n.parent);
        w.f32s(&n.transform.translation.to_array());
        w.f32s(&n.transform.rotation.to_array());
        w.f32s(&n.transform.scale.to_array());
        w.opt(n.mesh);
        w.opt(n.skin);
    }

    w.len(scene.animations.len());
    for a in &scene.animations {
        w.str(&a.name);
        w.f32(a.duration);
        w.len(a.channels.len());
        for c in &a.channels {
            w.u32(c.node);
            w.u32(match c.property {
                AnimatedProperty::Translation => 0,
                AnimatedProperty::Rotation => 1,
                AnimatedProperty::Scale => 2,
            });
            w.u32(match c.interpolation {
                Interpolation::Step => 0,
                Interpolation::Linear => 1,
                Interpolation::CubicSpline => 2,
            });
            w.len(c.times.len());
            for &t in &c.times {
                w.f32(t);
            }
            w.len(c.values.len());
            for v in &c.values {
                w.f32s(v);
            }
        }
    }
    w.0
}

/// Reads a scene written by [`write_scene`] and validates it.
pub fn read_scene(bytes: &[u8]) -> Result<SceneData> {
    let mut r = Reader { bytes, pos: 0 };
    if r.take(4)? != MAGIC {
        return Err(invalid("not a cooked Tessaly scene"));
    }
    let version = r.u32()?;
    if version != FORMAT_VERSION {
        return Err(invalid(format!(
            "format version {version}, expected {FORMAT_VERSION}; cook the asset again"
        )));
    }

    let mut scene = SceneData::default();
    for _ in 0..r.count(8)? {
        let name = r.str()?;
        scene.textures.push(read_ktx2(r.bytes()?, name)?);
    }

    let texture_count = scene.textures.len();
    for _ in 0..r.count(60)? {
        let name = r.str()?;
        let base_color = r.f32s::<4>()?;
        let metallic = r.f32()?;
        let roughness = r.f32()?;
        let emissive = r.f32s::<3>()?;
        let normal_scale = r.f32()?;
        let occlusion_strength = r.f32()?;
        let mut textures = [None; 5];
        for t in &mut textures {
            *t = r.opt_index(texture_count, "texture")?;
        }
        let alpha_mode = match r.u32()? {
            0 => AlphaMode::Opaque,
            1 => AlphaMode::Mask(r.f32()?),
            2 => AlphaMode::Blend,
            other => return Err(invalid(format!("unknown alpha mode {other}"))),
        };
        let double_sided = r.u32()? != 0;
        scene.materials.push(MaterialData {
            name,
            base_color,
            metallic,
            roughness,
            emissive,
            normal_scale,
            occlusion_strength,
            base_color_texture: textures[0],
            metallic_roughness_texture: textures[1],
            normal_texture: textures[2],
            occlusion_texture: textures[3],
            emissive_texture: textures[4],
            alpha_mode,
            double_sided,
        });
    }

    let material_count = scene.materials.len();
    for _ in 0..r.count(40)? {
        let name = r.str()?;
        let vertex_count = r.count(Vertex::SIZE)?;
        let mut vertices = Vec::with_capacity(vertex_count);
        for _ in 0..vertex_count {
            vertices.push(Vertex {
                position: r.f32s()?,
                normal: r.f32s()?,
                tangent: r.f32s()?,
                uv: r.f32s()?,
            });
        }
        let index_count = r.count(4)?;
        let mut indices = Vec::with_capacity(index_count);
        for _ in 0..index_count {
            let i = r.u32()?;
            if i as usize >= vertex_count {
                return Err(invalid(format!("index {i} out of {vertex_count} vertices")));
            }
            indices.push(i);
        }
        let mut submeshes = Vec::new();
        for _ in 0..r.count(12)? {
            let s = Submesh {
                first_index: r.u32()?,
                index_count: r.u32()?,
                material: r.u32()?,
            };
            let end = u64::from(s.first_index) + u64::from(s.index_count);
            if end > index_count as u64 || !s.index_count.is_multiple_of(3) {
                return Err(invalid("submesh index range"));
            }
            if s.material as usize >= material_count {
                return Err(invalid(format!(
                    "material {} out of {material_count}",
                    s.material
                )));
            }
            submeshes.push(s);
        }
        let bounds = Aabb {
            min: Vec3::from_array(r.f32s()?),
            max: Vec3::from_array(r.f32s()?),
        };
        let skin = (0..r.count(24)?)
            .map(|_| {
                let (a, b) = (r.u32()?, r.u32()?);
                Ok(SkinWeights {
                    joints: [a as u16, (a >> 16) as u16, b as u16, (b >> 16) as u16],
                    weights: r.f32s()?,
                })
            })
            .collect::<Result<Vec<_>>>()?;
        if !skin.is_empty() && skin.len() != vertices.len() {
            return Err(invalid("a mesh's skin weights and vertices disagree"));
        }
        scene.meshes.push(MeshData {
            name,
            vertices,
            indices,
            submeshes,
            bounds,
            skin,
        });
    }

    for _ in 0..r.count(8)? {
        let name = r.str()?;
        let mut joints = Vec::new();
        let mut inverse_bind = Vec::new();
        for _ in 0..r.count(68)? {
            joints.push(r.u32()?);
            inverse_bind.push(Mat4::from_cols_array(&r.f32s()?));
        }
        scene.skins.push(SkinData {
            name,
            joints,
            inverse_bind,
        });
    }

    let mesh_count = scene.meshes.len();
    for index in 0..r.count(52)? {
        let name = r.str()?;
        let parent = r.opt_index(index, "parent node")?;
        let transform = Transform {
            translation: Vec3::from_array(r.f32s()?),
            rotation: Quat::from_array(r.f32s()?),
            scale: Vec3::from_array(r.f32s()?),
        };
        let mesh = r.opt_index(mesh_count, "mesh")?;
        let skin = r.opt_index(scene.skins.len(), "skin")?;
        scene.nodes.push(NodeData {
            name,
            parent,
            transform,
            mesh,
            skin,
        });
    }
    if let Some(joint) = scene
        .skins
        .iter()
        .flat_map(|s| &s.joints)
        .find(|&&j| j as usize >= scene.nodes.len())
    {
        return Err(invalid(format!("joint node {joint} out of range")));
    }

    let node_count = scene.nodes.len();
    for _ in 0..r.count(12)? {
        let name = r.str()?;
        let duration = r.f32()?;
        let mut channels = Vec::new();
        for _ in 0..r.count(20)? {
            let node = r.u32()?;
            if node as usize >= node_count {
                return Err(invalid(format!("animated node {node} out of range")));
            }
            let property = match r.u32()? {
                0 => AnimatedProperty::Translation,
                1 => AnimatedProperty::Rotation,
                2 => AnimatedProperty::Scale,
                other => return Err(invalid(format!("animated property {other}"))),
            };
            let interpolation = match r.u32()? {
                0 => Interpolation::Step,
                1 => Interpolation::Linear,
                2 => Interpolation::CubicSpline,
                other => return Err(invalid(format!("interpolation {other}"))),
            };
            let times = (0..r.count(4)?)
                .map(|_| r.f32())
                .collect::<Result<Vec<_>>>()?;
            let values = (0..r.count(16)?)
                .map(|_| r.f32s::<4>())
                .collect::<Result<Vec<_>>>()?;
            let per_key = if interpolation == Interpolation::CubicSpline {
                3
            } else {
                1
            };
            if times.is_empty() || values.len() != times.len() * per_key {
                return Err(invalid(
                    "an animation channel's keyframes and values disagree",
                ));
            }
            channels.push(ChannelData {
                node,
                property,
                interpolation,
                times,
                values,
            });
        }
        scene.animations.push(AnimationData {
            name,
            duration,
            channels,
        });
    }

    if r.pos != bytes.len() {
        return Err(invalid("trailing bytes"));
    }
    Ok(scene)
}

fn invalid(message: impl Into<String>) -> AssetError {
    AssetError::InvalidCooked(message.into())
}

struct Writer(Vec<u8>);

impl Writer {
    fn u32(&mut self, v: u32) {
        self.0.extend_from_slice(&v.to_le_bytes());
    }

    fn len(&mut self, len: usize) {
        self.u32(u32::try_from(len).expect("fewer than 2^32 elements"));
    }

    fn f32(&mut self, v: f32) {
        self.0.extend_from_slice(&v.to_le_bytes());
    }

    fn f32s(&mut self, values: &[f32]) {
        for &v in values {
            self.f32(v);
        }
    }

    fn opt(&mut self, v: Option<u32>) {
        self.u32(v.unwrap_or(NONE));
    }

    fn bytes(&mut self, bytes: &[u8]) {
        self.len(bytes.len());
        self.0.extend_from_slice(bytes);
    }

    fn str(&mut self, s: &str) {
        self.bytes(s.as_bytes());
    }
}

struct Reader<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8]> {
        let end = self
            .pos
            .checked_add(n)
            .filter(|&end| end <= self.bytes.len())
            .ok_or_else(|| invalid("unexpected end of data"))?;
        let slice = &self.bytes[self.pos..end];
        self.pos = end;
        Ok(slice)
    }

    fn u32(&mut self) -> Result<u32> {
        Ok(u32::from_le_bytes(
            self.take(4)?.try_into().expect("4 bytes"),
        ))
    }

    fn f32(&mut self) -> Result<f32> {
        Ok(f32::from_le_bytes(
            self.take(4)?.try_into().expect("4 bytes"),
        ))
    }

    fn f32s<const N: usize>(&mut self) -> Result<[f32; N]> {
        let mut out = [0.0; N];
        for v in &mut out {
            *v = self.f32()?;
        }
        Ok(out)
    }

    /// Reads an element count, rejecting counts that cannot fit in the rest
    /// of the data at `min_size` bytes per element. This keeps corrupt counts
    /// from causing huge allocations.
    fn count(&mut self, min_size: usize) -> Result<usize> {
        let count = self.u32()? as usize;
        let remaining = self.bytes.len() - self.pos;
        if count.saturating_mul(min_size.max(1)) > remaining {
            return Err(invalid("element count larger than the data"));
        }
        Ok(count)
    }

    fn bytes(&mut self) -> Result<&'a [u8]> {
        let len = self.u32()? as usize;
        self.take(len)
    }

    fn str(&mut self) -> Result<String> {
        String::from_utf8(self.bytes()?.to_vec()).map_err(|_| invalid("name is not UTF-8"))
    }

    fn opt_index(&mut self, limit: usize, what: &str) -> Result<Option<u32>> {
        match self.u32()? {
            NONE => Ok(None),
            i if (i as usize) < limit => Ok(Some(i)),
            i => Err(invalid(format!("{what} {i} out of range"))),
        }
    }
}
