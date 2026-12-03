//! Geometry and texture processing shared by importers.

use tessaly_math::{Vec2, Vec3};

use crate::data::{TextureFormat, Vertex};

/// Fills in area-weighted smooth normals for every vertex.
pub fn generate_normals(vertices: &mut [Vertex], indices: &[u32]) {
    let mut normals = vec![Vec3::ZERO; vertices.len()];
    for tri in indices.as_chunks::<3>().0 {
        let [a, b, c] = tri.map(|i| i as usize);
        let [pa, pb, pc] = [a, b, c].map(|i| Vec3::from(vertices[i].position));
        // The cross product's length is twice the area, so larger triangles
        // weigh more.
        let n = (pb - pa).cross(pc - pa);
        for i in [a, b, c] {
            normals[i] += n;
        }
    }
    for (v, n) in vertices.iter_mut().zip(normals) {
        v.normal = n.try_normalize().unwrap_or(Vec3::Y).into();
    }
}

/// Fills in tangents from positions, normals and texture coordinates
/// (Lengyel's method), orthogonalized against the normal.
pub fn generate_tangents(vertices: &mut [Vertex], indices: &[u32]) {
    let mut tangents = vec![Vec3::ZERO; vertices.len()];
    let mut bitangents = vec![Vec3::ZERO; vertices.len()];
    for tri in indices.as_chunks::<3>().0 {
        let [a, b, c] = tri.map(|i| i as usize);
        let [pa, pb, pc] = [a, b, c].map(|i| Vec3::from(vertices[i].position));
        let [ua, ub, uc] = [a, b, c].map(|i| Vec2::from(vertices[i].uv));
        let (e1, e2) = (pb - pa, pc - pa);
        let (d1, d2) = (ub - ua, uc - ua);
        let det = d1.x * d2.y - d2.x * d1.y;
        if det.abs() < 1e-12 {
            continue;
        }
        let r = 1.0 / det;
        let t = (e1 * d2.y - e2 * d1.y) * r;
        let bt = (e2 * d1.x - e1 * d2.x) * r;
        for i in [a, b, c] {
            tangents[i] += t;
            bitangents[i] += bt;
        }
    }
    for (i, v) in vertices.iter_mut().enumerate() {
        let n = Vec3::from(v.normal);
        let t = tangents[i] - n * n.dot(tangents[i]);
        let t = t
            .try_normalize()
            .unwrap_or_else(|| n.any_orthonormal_vector());
        let w = if n.cross(t).dot(bitangents[i]) < 0.0 {
            -1.0
        } else {
            1.0
        };
        v.tangent = t.extend(w).into();
    }
}

fn srgb_to_linear(c: u8) -> f32 {
    let c = f32::from(c) / 255.0;
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

fn linear_to_srgb(c: f32) -> u8 {
    let c = c.clamp(0.0, 1.0);
    let s = if c <= 0.003_130_8 {
        c * 12.92
    } else {
        1.055 * c.powf(1.0 / 2.4) - 0.055
    };
    (s * 255.0 + 0.5) as u8
}

/// Builds the full mip chain of an RGBA8 image, down to 1x1, with a box
/// filter. sRGB color channels are averaged in linear space; alpha is always
/// linear.
pub fn generate_mips(
    width: u32,
    height: u32,
    format: TextureFormat,
    level0: Vec<u8>,
) -> Vec<Vec<u8>> {
    assert_eq!(
        level0.len(),
        (width * height * 4) as usize,
        "RGBA8 data has the wrong size"
    );
    let srgb = format.is_srgb();
    // Every source value is one of 256 bytes: decode them once.
    let srgb_table: [f32; 256] = std::array::from_fn(|c| srgb_to_linear(c as u8));
    let decode = |c: u8, channel: usize| {
        if srgb && channel < 3 {
            srgb_table[usize::from(c)]
        } else {
            f32::from(c) / 255.0
        }
    };
    let encode = |v: f32, channel: usize| {
        if srgb && channel < 3 {
            linear_to_srgb(v)
        } else {
            (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8
        }
    };
    let mut mips = vec![level0];
    let (mut w, mut h) = (width, height);
    while w > 1 || h > 1 {
        let (nw, nh) = ((w / 2).max(1), (h / 2).max(1));
        let src = mips.last().expect("level 0 exists");
        let mut dst = Vec::with_capacity((nw * nh * 4) as usize);
        for y in 0..nh {
            for x in 0..nw {
                // Odd sizes: the last source row or column is clamped.
                let xs = [(2 * x).min(w - 1), (2 * x + 1).min(w - 1)];
                let ys = [(2 * y).min(h - 1), (2 * y + 1).min(h - 1)];
                for channel in 0..4 {
                    let mut sum = 0.0;
                    for sy in ys {
                        for sx in xs {
                            sum += decode(src[((sy * w + sx) * 4) as usize + channel], channel);
                        }
                    }
                    dst.push(encode(sum * 0.25, channel));
                }
            }
        }
        mips.push(dst);
        (w, h) = (nw, nh);
    }
    mips
}

#[cfg(test)]
mod tests {
    use super::*;

    fn quad() -> (Vec<Vertex>, Vec<u32>) {
        // A unit quad in the XY plane facing +Z, u along +X, v along -Y.
        let corners = [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)];
        let vertices = corners
            .iter()
            .map(|&(x, y)| Vertex {
                position: [x, y, 0.0],
                uv: [x, 1.0 - y],
                ..Vertex::default()
            })
            .collect();
        (vertices, vec![0, 1, 2, 0, 2, 3])
    }

    #[test]
    fn normals_and_tangents_of_a_quad() {
        let (mut vertices, indices) = quad();
        generate_normals(&mut vertices, &indices);
        generate_tangents(&mut vertices, &indices);
        for v in &vertices {
            assert!(Vec3::from(v.normal).abs_diff_eq(Vec3::Z, 1e-6));
            assert!(Vec3::from_slice(&v.tangent[..3]).abs_diff_eq(Vec3::X, 1e-6));
            // Bitangent = w * (n x t) = -Y, the direction of increasing v.
            assert_eq!(v.tangent[3], -1.0);
        }
    }

    #[test]
    fn mips_go_down_to_one_pixel() {
        let (w, h) = (5, 3);
        let level0 = vec![255u8; (w * h * 4) as usize];
        let mips = generate_mips(w, h, TextureFormat::Rgba8Srgb, level0);
        let sizes: Vec<usize> = mips.iter().map(Vec::len).collect();
        assert_eq!(sizes, [5 * 3 * 4, 2 * 4, 4]);
        assert!(mips.iter().flatten().all(|&c| c == 255));
    }

    #[test]
    fn srgb_mips_average_in_linear_space() {
        // Black and white average to linear 0.5, which is sRGB 188, not 128.
        let level0 = [0, 0, 0, 255, 255, 255, 255, 255].to_vec();
        let srgb = generate_mips(2, 1, TextureFormat::Rgba8Srgb, level0.clone());
        assert_eq!(&srgb[1], &[188, 188, 188, 255]);
        let linear = generate_mips(2, 1, TextureFormat::Rgba8Unorm, level0);
        assert_eq!(&linear[1], &[128, 128, 128, 255]);
    }
}
