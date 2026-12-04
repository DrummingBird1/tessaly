//! The atrium: a test scene built in code, so it needs no downloaded assets.
//!
//! A walled courtyard with two floors of colonnades, cloth banners, a
//! fountain and torches, under a low sun. It exercises what a real level
//! needs: many draws, shadows from thin casters, alpha-masked double-sided
//! cloth, normal-mapped surfaces, compressed textures and point lights.

#![allow(dead_code)] // Only some examples and tests use the atrium.

use std::f32::consts::{FRAC_PI_2, TAU};

use tessaly_assets::{
    AlphaMode, MaterialData, MeshData, NodeData, SceneData, TextureData, TextureFormat,
    generate_mips, shapes,
};
use tessaly_math::{Quat, Transform, Vec3};
use tessaly_render::encode::{CookTarget, encode_scene};
use tessaly_render::{
    CameraInput, FpsCamera, GpuScene, Light, Lighting, RenderGraph, RenderStats, SceneRenderer,
    TextureId,
};
use tessaly_rhi::{Device, Format, Result};

/// Size of the generated textures.
const TEXTURE_SIZE: u32 = 128;

/// Half the length (x) and half the width (z) of the courtyard's floor.
const HALF_LENGTH: f32 = 15.0;
const HALF_WIDTH: f32 = 8.0;
/// Distance of the colonnades from the center line.
const COLONNADE_Z: f32 = 5.0;
/// Column positions along x.
const COLUMN_X: [f32; 9] = [-12.0, -9.0, -6.0, -3.0, 0.0, 3.0, 6.0, 9.0, 12.0];
/// Torch positions along x, on both colonnades.
const TORCH_X: [f32; 4] = [-9.0, -3.0, 3.0, 9.0];
const TORCH_HEIGHT: f32 = 2.6;

/// A deterministic hash of a lattice point to 0..1.
fn hash(x: i32, y: i32, seed: u32) -> f32 {
    let mut h = (x as u32)
        .wrapping_mul(0x8da6_b343)
        .wrapping_add((y as u32).wrapping_mul(0xd816_3841))
        .wrapping_add(seed.wrapping_mul(0xcb1a_b31f));
    h ^= h >> 13;
    h = h.wrapping_mul(0x5bd1_e995);
    h ^= h >> 15;
    (h & 0xffff) as f32 / 65535.0
}

/// Smooth value noise in 0..1 that tiles with `period` lattice cells.
fn noise(x: f32, y: f32, period: i32, seed: u32) -> f32 {
    let (fx, fy) = (x.floor(), y.floor());
    let (tx, ty) = (x - fx, y - fy);
    let (sx, sy) = (tx * tx * (3.0 - 2.0 * tx), ty * ty * (3.0 - 2.0 * ty));
    let (ix, iy) = (fx as i32, fy as i32);
    let at = |dx: i32, dy: i32| {
        hash(
            (ix + dx).rem_euclid(period),
            (iy + dy).rem_euclid(period),
            seed,
        )
    };
    let top = at(0, 0) + (at(1, 0) - at(0, 0)) * sx;
    let bottom = at(0, 1) + (at(1, 1) - at(0, 1)) * sx;
    top + (bottom - top) * sy
}

/// Tiling noise with several octaves, in 0..1.
fn fractal(u: f32, v: f32, base_period: i32, seed: u32) -> f32 {
    let mut sum = 0.0;
    let mut weight = 0.5;
    let mut period = base_period;
    for octave in 0..4 {
        let scale = period as f32;
        sum += weight * noise(u * scale, v * scale, period, seed + octave);
        weight *= 0.5;
        period *= 2;
    }
    sum / 0.9375
}

fn texture(name: &str, format: TextureFormat, pixels: Vec<u8>) -> TextureData {
    TextureData {
        name: name.to_owned(),
        width: TEXTURE_SIZE,
        height: TEXTURE_SIZE,
        format,
        mips: generate_mips(TEXTURE_SIZE, TEXTURE_SIZE, format, pixels),
    }
}

/// A tangent-space normal map from a tiling height field (`height(x, y)`
/// for texel coordinates, wrapping), with bumps `strength` high.
fn normal_map(name: &str, strength: f32, height: impl Fn(u32, u32) -> f32) -> TextureData {
    let n = TEXTURE_SIZE;
    let heights: Vec<f32> = (0..n * n).map(|i| height(i % n, i / n)).collect();
    let at = |x: u32, y: u32| heights[((y % n) * n + x % n) as usize];
    let mut pixels = Vec::with_capacity((n * n * 4) as usize);
    for y in 0..n {
        for x in 0..n {
            let dx = at(x + 1, y) - at(x + n - 1, y);
            let dy = at(x, y + 1) - at(x, y + n - 1);
            // +v points down the image, so the bitangent sees -dy.
            let normal = Vec3::new(-dx * strength, dy * strength, 1.0).normalize();
            pixels.extend(
                normal
                    .to_array()
                    .map(|c| ((c * 0.5 + 0.5) * 255.0).round() as u8),
            );
            pixels.push(255);
        }
    }
    texture(name, TextureFormat::Rgba8Unorm, pixels)
}

/// Four stone tiles with mortar between them: color and normal map.
fn floor_textures() -> (TextureData, TextureData) {
    let n = TEXTURE_SIZE;
    let tile = n / 2;
    // Distance from the nearest mortar line, in texels.
    let edge = |x: u32, y: u32| {
        let (tx, ty) = (x % tile, y % tile);
        tx.min(tile - 1 - tx).min(ty).min(tile - 1 - ty) as f32
    };
    let height = |x: u32, y: u32| {
        let bevel = (edge(x, y) / 3.0).min(1.0);
        let (u, v) = (x as f32 / n as f32, y as f32 / n as f32);
        bevel * (0.85 + 0.15 * fractal(u, v, 8, 7))
    };
    let mut color = Vec::with_capacity((n * n * 4) as usize);
    for y in 0..n {
        for x in 0..n {
            let (u, v) = (x as f32 / n as f32, y as f32 / n as f32);
            let shade = 0.75 + 0.25 * hash((x / tile) as i32, (y / tile) as i32, 3);
            let grain = 0.8 + 0.2 * fractal(u, v, 4, 11);
            let rgb = if edge(x, y) < 1.5 {
                [96.0, 90.0, 82.0]
            } else {
                [
                    196.0 * shade * grain,
                    178.0 * shade * grain,
                    150.0 * shade * grain,
                ]
            };
            color.extend(rgb.map(|c: f32| c.clamp(0.0, 255.0) as u8));
            color.push(255);
        }
    }
    (
        texture("floor color", TextureFormat::Rgba8Srgb, color),
        normal_map("floor normals", 2.0, height),
    )
}

/// Plaster for the walls and veined stone for the columns, sharing one
/// subtle normal map.
fn wall_textures() -> (TextureData, TextureData, TextureData) {
    let n = TEXTURE_SIZE;
    let mut plaster = Vec::with_capacity((n * n * 4) as usize);
    let mut stone = Vec::with_capacity((n * n * 4) as usize);
    for y in 0..n {
        for x in 0..n {
            let (u, v) = (x as f32 / n as f32, y as f32 / n as f32);
            let f = fractal(u, v, 4, 21);
            plaster.extend(
                [
                    214.0 * (0.85 + 0.15 * f),
                    196.0 * (0.85 + 0.15 * f),
                    170.0 * (0.85 + 0.15 * f),
                ]
                .map(|c| c as u8),
            );
            plaster.push(255);
            // Thin dark veins where a warped sine wave crosses zero.
            let wave = ((u * 2.0 + v + 1.5 * fractal(u, v, 4, 31)) * TAU)
                .sin()
                .abs();
            let vein = (1.0 - wave / 0.06).max(0.0);
            let light = (0.93 + 0.07 * fractal(u, v, 8, 33)) * (1.0 - 0.3 * vein);
            stone.extend([232.0 * light, 228.0 * light, 220.0 * light].map(|c| c as u8));
            stone.push(255);
        }
    }
    let normals = normal_map("plaster normals", 1.5, |x, y| {
        fractal(x as f32 / n as f32, y as f32 / n as f32, 8, 41)
    });
    (
        texture("plaster color", TextureFormat::Rgba8Srgb, plaster),
        texture("stone color", TextureFormat::Rgba8Srgb, stone),
        normals,
    )
}

/// A cloth banner: a light pattern (tinted by the material) with a border
/// band and a ragged, holed lower edge in alpha.
fn banner_texture() -> TextureData {
    let n = TEXTURE_SIZE;
    let mut pixels = Vec::with_capacity((n * n * 4) as usize);
    for y in 0..n {
        for x in 0..n {
            let (u, v) = (x as f32 / n as f32, y as f32 / n as f32);
            let border = u < 0.08 || u > 0.92 || v < 0.06;
            let diamond = ((u - 0.5).abs() + (v - 0.45).abs() * 0.8) < 0.22;
            let weave = 0.9 + 0.1 * fractal(u, v, 16, 51);
            let shade = if border {
                1.0
            } else if diamond {
                0.85
            } else {
                0.55
            } * weave;
            let ragged = 0.86 + 0.08 * fractal(u, 0.0, 8, 61);
            let hole = fractal(u, v, 8, 71) > 0.78 && v > 0.6;
            let alpha = if v > ragged || hole { 0 } else { 255 };
            let gray = (shade * 255.0) as u8;
            pixels.extend([gray, gray, gray, alpha]);
        }
    }
    texture("banner", TextureFormat::Rgba8Srgb, pixels)
}

/// Builds the atrium.
pub fn atrium_scene() -> SceneData {
    let (floor_color, floor_normals) = floor_textures();
    let (plaster_color, stone_color, wall_normals) = wall_textures();
    let mut scene = SceneData {
        textures: vec![
            floor_color,
            floor_normals,
            plaster_color,
            stone_color,
            wall_normals,
            banner_texture(),
        ],
        ..SceneData::default()
    };
    let material = |scene: &mut SceneData, material: MaterialData| {
        scene.materials.push(material);
        scene.materials.len() as u32 - 1
    };
    let floor = material(
        &mut scene,
        MaterialData {
            name: "floor".to_owned(),
            roughness: 0.75,
            base_color_texture: Some(0),
            normal_texture: Some(1),
            ..MaterialData::default()
        },
    );
    let plaster = material(
        &mut scene,
        MaterialData {
            name: "plaster".to_owned(),
            roughness: 0.9,
            base_color_texture: Some(2),
            normal_texture: Some(4),
            ..MaterialData::default()
        },
    );
    let stone = material(
        &mut scene,
        MaterialData {
            name: "stone".to_owned(),
            roughness: 0.55,
            base_color_texture: Some(3),
            normal_texture: Some(4),
            normal_scale: 0.5,
            ..MaterialData::default()
        },
    );
    let banners = [[0.75, 0.12, 0.1], [0.15, 0.25, 0.7], [0.8, 0.6, 0.15]].map(|tint| {
        material(
            &mut scene,
            MaterialData {
                name: "banner".to_owned(),
                base_color: [tint[0], tint[1], tint[2], 1.0],
                roughness: 0.85,
                base_color_texture: Some(5),
                alpha_mode: AlphaMode::Mask(0.5),
                double_sided: true,
                ..MaterialData::default()
            },
        )
    });
    let water = material(
        &mut scene,
        MaterialData {
            name: "water".to_owned(),
            base_color: [0.05, 0.12, 0.16, 1.0],
            roughness: 0.08,
            ..MaterialData::default()
        },
    );
    let bronze = material(
        &mut scene,
        MaterialData {
            name: "bronze".to_owned(),
            base_color: [0.8, 0.5, 0.25, 1.0],
            metallic: 1.0,
            roughness: 0.35,
            ..MaterialData::default()
        },
    );
    let flame = material(
        &mut scene,
        MaterialData {
            name: "flame".to_owned(),
            base_color: [0.0, 0.0, 0.0, 1.0],
            emissive: [8.0, 4.0, 1.2],
            ..MaterialData::default()
        },
    );

    let place = |scene: &mut SceneData, name: &str, mesh: u32, transform: Transform| {
        scene.nodes.push(NodeData {
            name: name.to_owned(),
            parent: None,
            transform,
            mesh: Some(mesh),
            skin: None,
        });
    };
    let add_mesh = |scene: &mut SceneData, mesh: MeshData| {
        scene.meshes.push(mesh);
        scene.meshes.len() as u32 - 1
    };
    let at = |x: f32, y: f32, z: f32| Transform::from_translation(Vec3::new(x, y, z));

    // Floor and outer walls.
    let slab = add_mesh(
        &mut scene,
        shapes::cuboid(Vec3::new(HALF_LENGTH, 0.1, HALF_WIDTH), 0.5, floor),
    );
    place(&mut scene, "floor", slab, at(0.0, -0.1, 0.0));
    let long_wall = add_mesh(
        &mut scene,
        shapes::cuboid(Vec3::new(HALF_LENGTH + 0.4, 5.0, 0.2), 0.5, plaster),
    );
    let end_wall = add_mesh(
        &mut scene,
        shapes::cuboid(Vec3::new(0.2, 5.0, HALF_WIDTH), 0.5, plaster),
    );
    for side in [-1.0, 1.0] {
        place(
            &mut scene,
            "wall",
            long_wall,
            at(0.0, 5.0, side * (HALF_WIDTH + 0.2)),
        );
        place(
            &mut scene,
            "wall",
            end_wall,
            at(side * (HALF_LENGTH + 0.2), 5.0, 0.0),
        );
    }

    // Two floors of colonnades along both long sides.
    let column = add_mesh(&mut scene, shapes::cylinder(0.3, 4.0, 20, 0.5, stone));
    let base = add_mesh(
        &mut scene,
        shapes::cuboid(Vec3::new(0.42, 0.1, 0.42), 1.0, stone),
    );
    let capital = add_mesh(
        &mut scene,
        shapes::cuboid(Vec3::new(0.42, 0.12, 0.42), 1.0, stone),
    );
    let upper_column = add_mesh(&mut scene, shapes::cylinder(0.22, 2.8, 16, 0.5, stone));
    let lintel = add_mesh(
        &mut scene,
        shapes::cuboid(Vec3::new(HALF_LENGTH, 0.25, 0.35), 0.5, stone),
    );
    let upper_lintel = add_mesh(
        &mut scene,
        shapes::cuboid(Vec3::new(HALF_LENGTH, 0.22, 0.3), 0.5, stone),
    );
    let gallery = add_mesh(
        &mut scene,
        shapes::cuboid(Vec3::new(HALF_LENGTH, 0.12, 1.5), 0.5, floor),
    );
    let balustrade = add_mesh(
        &mut scene,
        shapes::cuboid(Vec3::new(HALF_LENGTH, 0.45, 0.08), 0.5, stone),
    );
    let roof = add_mesh(
        &mut scene,
        shapes::cuboid(Vec3::new(HALF_LENGTH, 0.15, 1.6), 0.5, plaster),
    );
    for side in [-1.0, 1.0] {
        let z = side * COLONNADE_Z;
        for x in COLUMN_X {
            place(&mut scene, "column base", base, at(x, 0.1, z));
            place(&mut scene, "column", column, at(x, 0.0, z));
            place(&mut scene, "capital", capital, at(x, 4.12, z));
            place(&mut scene, "upper column", upper_column, at(x, 4.74, z));
        }
        place(&mut scene, "lintel", lintel, at(0.0, 4.49, z));
        place(&mut scene, "gallery", gallery, at(0.0, 4.62, side * 6.5));
        place(
            &mut scene,
            "balustrade",
            balustrade,
            at(0.0, 5.19, side * 4.8),
        );
        place(&mut scene, "upper lintel", upper_lintel, at(0.0, 7.76, z));
        place(&mut scene, "roof", roof, at(0.0, 8.1, side * 6.4));
    }

    // Banners hang from the upper lintels, facing the courtyard.
    let banner_meshes = banners.map(|m| add_mesh(&mut scene, shapes::plane(1.0, 1.0, m)));
    for (side_index, side) in [-1.0f32, 1.0].into_iter().enumerate() {
        for (i, x) in [-10.5, -4.5, 1.5, 7.5].into_iter().enumerate() {
            let mesh = banner_meshes[(i + side_index) % banner_meshes.len()];
            place(
                &mut scene,
                "banner",
                mesh,
                Transform {
                    translation: Vec3::new(x, 6.04, side * 4.6),
                    rotation: Quat::from_rotation_x(FRAC_PI_2),
                    scale: Vec3::new(1.6, 1.0, 3.0),
                },
            );
        }
    }

    // The fountain in the middle.
    let basin = add_mesh(&mut scene, shapes::cylinder(1.6, 0.5, 40, 0.5, stone));
    let pool = add_mesh(&mut scene, shapes::cylinder(1.45, 0.42, 40, 1.0, water));
    let pedestal = add_mesh(&mut scene, shapes::cylinder(0.25, 1.2, 16, 0.5, stone));
    let orb = add_mesh(&mut scene, shapes::sphere(24, 48, bronze));
    place(&mut scene, "basin", basin, at(0.0, 0.0, 0.0));
    place(&mut scene, "pool", pool, at(0.0, 0.01, 0.0));
    place(&mut scene, "pedestal", pedestal, at(0.0, 0.0, 0.0));
    place(&mut scene, "orb", orb, at(0.0, 1.62, 0.0).with_scale(0.45));

    // Torches on the inner faces of the ground-floor columns.
    let torch = add_mesh(&mut scene, shapes::sphere(8, 16, flame));
    for (position, _) in torch_positions() {
        place(
            &mut scene,
            "torch",
            torch,
            Transform::from_translation(position).with_scale(0.08),
        );
    }
    scene
}

/// Where the torches burn, with a phase for each one's flicker.
fn torch_positions() -> impl Iterator<Item = (Vec3, f32)> {
    [-1.0f32, 1.0].into_iter().flat_map(|side| {
        TORCH_X.into_iter().map(move |x| {
            let position = Vec3::new(x, TORCH_HEIGHT, side * (COLONNADE_Z - 0.4));
            (position, x * 1.7 + side * 0.9)
        })
    })
}

/// The atrium's light at `time` seconds: a low sun and flickering torches.
pub fn atrium_lighting(time: f32) -> Lighting {
    let lights = torch_positions()
        .map(|(position, phase)| {
            let flicker =
                1.0 + 0.08 * (time * 13.0 + phase).sin() + 0.05 * (time * 29.0 + phase * 2.3).sin();
            Light::point(position, Vec3::new(1.0, 0.6, 0.3), 6.0 * flicker, 7.0)
        })
        .collect();
    Lighting {
        sun_direction: Vec3::new(0.35, 0.8, 0.55),
        lights,
        ..Lighting::default()
    }
}

/// Where the demo walk is at `time` seconds: around the fountain at eye
/// height, looking a little ahead and towards the middle.
pub fn demo_camera(time: f32) -> FpsCamera {
    let path = |t: f32| {
        let angle = t * 0.12;
        Vec3::new(10.0 * angle.cos(), 1.7, 3.2 * angle.sin())
    };
    let position = path(time);
    let ahead = path(time + 4.0);
    let target = ahead.lerp(Vec3::new(0.0, 2.6, 0.0), 0.35);
    FpsCamera::looking_at(position, target)
}

/// The atrium, drawn with the library's [`SceneRenderer`]. The camera walks
/// a demo path until the first input, then follows the input.
pub struct AtriumScene {
    renderer: SceneRenderer,
    scene: GpuScene,
    /// The camera.
    pub camera: FpsCamera,
    /// Whether the camera still follows the demo path.
    pub demo: bool,
    /// What the last frame drew.
    pub stats: RenderStats,
}

impl AtriumScene {
    /// Uploads the scene, with textures compressed for `textures`, and
    /// creates the renderer for targets of `color_format`.
    pub fn new<D: Device>(
        device: &mut D,
        color_format: Format,
        textures: CookTarget,
    ) -> Result<Self> {
        let mut data = atrium_scene();
        encode_scene(device, &mut data, textures)?;
        log::info!(
            "atrium: {} nodes, {} meshes, {} textures ({:?})",
            data.nodes.len(),
            data.meshes.len(),
            data.textures.len(),
            data.textures.first().map(|t| t.format)
        );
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
            camera: demo_camera(0.0),
            demo: true,
            stats: RenderStats::default(),
        })
    }

    /// Moves the camera: along the demo path at `time` until there is
    /// input, then by the input over `dt` seconds.
    pub fn update(&mut self, time: f32, dt: f32, input: &CameraInput) {
        if self.demo && *input != CameraInput::default() {
            self.demo = false;
        }
        if self.demo {
            self.camera = demo_camera(time);
        } else {
            self.camera.update(input, dt);
        }
    }

    /// Draws the scene into `target` with the light of `time` seconds.
    pub fn add_to_graph<D: Device>(
        &mut self,
        device: &mut D,
        graph: &mut RenderGraph<'_>,
        target: TextureId,
        width: u32,
        height: u32,
        time: f32,
    ) -> Result<()> {
        self.stats = self.renderer.add_to_graph(
            device,
            graph,
            &self.scene,
            &self.camera.camera(),
            &atrium_lighting(time),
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
