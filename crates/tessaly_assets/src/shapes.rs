//! Simple meshes built in code: spheres, planes, boxes and cylinders, with
//! normals, tangents and texture coordinates. For test scenes, prototypes and
//! tools that need geometry without an asset file.

use std::f32::consts::{PI, TAU};

use tessaly_math::{Aabb, Vec3};

use crate::process::generate_tangents;
use crate::{MeshData, Submesh, Vertex};

fn mesh(name: &str, mut vertices: Vec<Vertex>, indices: Vec<u32>, material: u32) -> MeshData {
    generate_tangents(&mut vertices, &indices);
    MeshData {
        name: name.to_owned(),
        bounds: Aabb::from_points(vertices.iter().map(|v| Vec3::from(v.position))),
        submeshes: vec![Submesh {
            first_index: 0,
            index_count: indices.len() as u32,
            material,
        }],
        vertices,
        indices,
        skin: Vec::new(),
    }
}

/// A sphere of radius 1 around the origin with `rings` rings from pole to
/// pole and `segments` segments around. Texture coordinates wrap once around
/// (u) and from the top to the bottom pole (v).
pub fn sphere(rings: u32, segments: u32, material: u32) -> MeshData {
    let mut vertices = Vec::new();
    for ring in 0..=rings {
        let v = ring as f32 / rings as f32;
        let theta = v * PI;
        for segment in 0..=segments {
            let u = segment as f32 / segments as f32;
            let phi = u * TAU;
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
    let mut sphere = mesh("sphere", vertices, indices, material);
    // The exact bounds, not those of the tessellation.
    sphere.bounds = Aabb {
        min: Vec3::splat(-1.0),
        max: Vec3::ONE,
    };
    sphere
}

/// A square in the XZ plane facing +Y, `size` wide and centered on the
/// origin, with the texture repeated `tiles` times.
pub fn plane(size: f32, tiles: f32, material: u32) -> MeshData {
    let h = size * 0.5;
    let vertices = [(-h, h), (h, h), (h, -h), (-h, -h)]
        .iter()
        .map(|&(x, z)| Vertex {
            position: [x, 0.0, z],
            normal: [0.0, 1.0, 0.0],
            uv: [(x / size + 0.5) * tiles, (z / size + 0.5) * tiles],
            ..Vertex::default()
        })
        .collect();
    mesh("plane", vertices, vec![0, 1, 2, 0, 2, 3], material)
}

/// A box centered on the origin with the given half extents. Each face has
/// its own vertices, and texture coordinates are the face's size in world
/// units times `uv_scale`, so textures keep their scale on long walls.
pub fn cuboid(half_extents: Vec3, uv_scale: f32, material: u32) -> MeshData {
    let mut vertices = Vec::new();
    let mut indices = Vec::new();
    // For each face: normal, the axis texture u runs along, and v's axis.
    let faces = [
        (Vec3::X, Vec3::NEG_Z, Vec3::NEG_Y),
        (Vec3::NEG_X, Vec3::Z, Vec3::NEG_Y),
        (Vec3::Y, Vec3::X, Vec3::Z),
        (Vec3::NEG_Y, Vec3::X, Vec3::NEG_Z),
        (Vec3::Z, Vec3::X, Vec3::NEG_Y),
        (Vec3::NEG_Z, Vec3::NEG_X, Vec3::NEG_Y),
    ];
    for (normal, u_axis, v_axis) in faces {
        let base = vertices.len() as u32;
        let center = normal * half_extents;
        let u_half = (u_axis * half_extents).length();
        let v_half = (v_axis * half_extents).length();
        for (su, sv) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
            let position = center + u_axis * (su * u_half) + v_axis * (sv * v_half);
            vertices.push(Vertex {
                position: position.into(),
                normal: normal.into(),
                uv: [
                    (su + 1.0) * u_half * uv_scale,
                    (sv + 1.0) * v_half * uv_scale,
                ],
                ..Vertex::default()
            });
        }
        // Counter-clockwise seen from outside, as the tests check.
        indices.extend_from_slice(&[base, base + 2, base + 1, base, base + 3, base + 2]);
    }
    mesh("box", vertices, indices, material)
}

/// A closed cylinder along +Y from y = 0 to `height`, with `segments` sides.
/// Texture coordinates on the side are in world units times `uv_scale`.
pub fn cylinder(radius: f32, height: f32, segments: u32, uv_scale: f32, material: u32) -> MeshData {
    let mut vertices = Vec::new();
    let mut indices = Vec::new();
    let circumference = TAU * radius;
    for segment in 0..=segments {
        let u = segment as f32 / segments as f32;
        let (sin, cos) = (u * TAU).sin_cos();
        let normal = Vec3::new(cos, 0.0, -sin);
        for y in [0.0, height] {
            vertices.push(Vertex {
                position: [radius * cos, y, -radius * sin],
                normal: normal.into(),
                uv: [u * circumference * uv_scale, (height - y) * uv_scale],
                ..Vertex::default()
            });
        }
    }
    for segment in 0..segments {
        let a = segment * 2;
        // a: bottom, a + 1: top; the next segment follows.
        indices.extend_from_slice(&[a, a + 2, a + 1, a + 1, a + 2, a + 3]);
    }
    for (y, normal) in [(0.0, Vec3::NEG_Y), (height, Vec3::Y)] {
        let center = vertices.len() as u32;
        vertices.push(Vertex {
            position: [0.0, y, 0.0],
            normal: normal.into(),
            uv: [0.5, 0.5],
            ..Vertex::default()
        });
        for segment in 0..segments {
            let (sin, cos) = (segment as f32 / segments as f32 * TAU).sin_cos();
            vertices.push(Vertex {
                position: [radius * cos, y, -radius * sin],
                normal: normal.into(),
                uv: [0.5 + 0.5 * cos, 0.5 + 0.5 * sin],
                ..Vertex::default()
            });
        }
        for segment in 0..segments {
            let a = center + 1 + segment;
            let b = center + 1 + (segment + 1) % segments;
            if normal.y > 0.0 {
                indices.extend_from_slice(&[center, a, b]);
            } else {
                indices.extend_from_slice(&[center, b, a]);
            }
        }
    }
    mesh("cylinder", vertices, indices, material)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every triangle is counter-clockwise seen from the side its vertex
    /// normals point to, indices are in range and tangents are unit length.
    fn check(mesh: &MeshData) {
        assert_eq!(mesh.indices.len() % 3, 0);
        assert_eq!(mesh.submeshes[0].index_count as usize, mesh.indices.len());
        for tri in mesh.indices.as_chunks::<3>().0 {
            let [a, b, c] = tri.map(|i| {
                let v = mesh.vertices[i as usize];
                (Vec3::from(v.position), Vec3::from(v.normal))
            });
            let face = (b.0 - a.0).cross(c.0 - a.0);
            if face.length() < 1e-6 {
                continue;
            }
            let normal = a.1 + b.1 + c.1;
            assert!(
                face.dot(normal) > 0.0,
                "{}: triangle {tri:?} faces away from its normals",
                mesh.name
            );
        }
        for v in &mesh.vertices {
            let t = Vec3::new(v.tangent[0], v.tangent[1], v.tangent[2]);
            assert!(
                (t.length() - 1.0).abs() < 1e-3,
                "{}: tangent {t}",
                mesh.name
            );
            let p = Vec3::from(v.position);
            assert!(p.cmpge(mesh.bounds.min).all() && p.cmple(mesh.bounds.max).all());
        }
    }

    #[test]
    fn shapes_face_outward() {
        check(&sphere(8, 16, 0));
        check(&plane(2.0, 1.0, 0));
        check(&cuboid(Vec3::new(1.0, 2.0, 3.0), 1.0, 0));
        check(&cylinder(0.5, 3.0, 12, 1.0, 0));
    }

    #[test]
    fn cuboid_bounds_and_uv_scale() {
        let b = cuboid(Vec3::new(2.0, 0.5, 1.0), 0.5, 3);
        assert_eq!(b.bounds.min, Vec3::new(-2.0, -0.5, -1.0));
        assert_eq!(b.bounds.max, Vec3::new(2.0, 0.5, 1.0));
        assert_eq!(b.submeshes[0].material, 3);
        // The top face is 4 units wide: u spans 4 * 0.5.
        let max_u = b.vertices.iter().map(|v| v.uv[0]).fold(0.0, f32::max);
        assert_eq!(max_u, 2.0);
    }
}
