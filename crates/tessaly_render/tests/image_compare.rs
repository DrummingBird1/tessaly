//! Image-comparison tests: render scenes offscreen and compare them with
//! reference images in `tests/reference`.
//!
//! - Without a Vulkan 1.3 device the tests are skipped, unless
//!   `TESSALY_REQUIRE_GPU=1` is set (CI sets it and runs them on Lavapipe,
//!   Mesa's software Vulkan driver).
//! - `TESSALY_UPDATE_REFERENCES=1` writes the rendered images as the new
//!   references instead of comparing.
//! - On a mismatch, the rendered image and a difference image are written to
//!   `target/image-tests`.
//!
//! The comparison tolerates small differences, because GPUs and drivers
//! differ slightly in rasterization and filtering.

#[path = "../examples/common/scenes.rs"]
mod scenes;

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use scenes::{CubeFieldScene, MeshScene, PbrScene, TriangleScene};
use tessaly_render::{RenderGraph, TextureId, TransientTextures};
use tessaly_rhi::{
    Access, BufferDesc, BufferUsage, ComputePipelineDesc, CullMode, Device, Format, FrontFace,
    GraphicsPipelineDesc, LoadOp, MemoryLocation, PrimitiveTopology, ShaderCode, StoreOp,
    TextureDesc, TextureUsage,
};
use tessaly_rhi_vulkan::{ContextDesc, VulkanDevice, validation_error_count};

const WIDTH: u32 = 256;
const HEIGHT: u32 = 256;
const FORMAT: Format = Format::Rgba8Srgb;

/// A channel may differ by this much before the pixel counts as different.
const CHANNEL_TOLERANCE: u8 = 24;
/// Fraction of pixels that may differ, for edges and filtering.
const PIXEL_TOLERANCE: f64 = 0.005;

/// Serializes the tests: the validation error counter is process-wide.
static GPU: Mutex<()> = Mutex::new(());

fn env_flag(name: &str) -> bool {
    std::env::var(name).is_ok_and(|value| value == "1")
}

fn device() -> Option<VulkanDevice> {
    // Validation messages go to the log; without a logger a failing test would
    // only say that errors were reported, not which ones.
    let _ = env_logger::builder().is_test(true).try_init();
    let desc = ContextDesc {
        app_name: "image tests".to_owned(),
        ..ContextDesc::default()
    };
    match VulkanDevice::new_headless(&desc) {
        Ok(device) => Some(device),
        Err(err) if !env_flag("TESSALY_REQUIRE_GPU") => {
            eprintln!("skipped: no Vulkan 1.3 device ({err})");
            None
        }
        Err(err) => panic!("TESSALY_REQUIRE_GPU=1 but no Vulkan 1.3 device: {err}"),
    }
}

/// Renders one frame into an offscreen texture and reads it back.
fn render(
    device: &mut VulkanDevice,
    add_passes: impl FnOnce(&mut VulkanDevice, &mut RenderGraph<'_>, TextureId),
) -> Vec<u8> {
    let target = device
        .create_texture(
            &TextureDesc::new_2d(
                WIDTH,
                HEIGHT,
                FORMAT,
                TextureUsage::COLOR_ATTACHMENT | TextureUsage::TRANSFER_SRC,
            ),
            "image test target",
        )
        .unwrap();
    let mut transients = TransientTextures::new();

    let frame = device
        .begin_frame()
        .unwrap()
        .expect("headless frames always run");
    assert!(frame.backbuffer.is_none());
    let mut graph = RenderGraph::new();
    let id = graph.import_texture(
        "target",
        target,
        Access::Undefined,
        Some(Access::TransferSrc),
    );
    add_passes(device, &mut graph, id);
    graph.execute(device, &mut transients).unwrap();
    device.end_frame().unwrap();
    device.wait_idle().unwrap();

    let pixels = device.read_texture(target, Access::TransferSrc).unwrap();
    transients.clear(device);
    device.destroy_texture(target);
    pixels
}

fn reference_path(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/reference")
        .join(format!("{name}.png"))
}

fn output_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/image-tests")
}

fn write_png(path: &Path, pixels: &[u8]) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let file = std::fs::File::create(path).unwrap();
    let mut encoder = png::Encoder::new(std::io::BufWriter::new(file), WIDTH, HEIGHT);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.set_source_srgb(png::SrgbRenderingIntent::Perceptual);
    let mut writer = encoder.write_header().unwrap();
    writer.write_image_data(pixels).unwrap();
}

fn read_png(path: &Path) -> Option<Vec<u8>> {
    let file = std::fs::File::open(path).ok()?;
    let mut decoder = png::Decoder::new(std::io::BufReader::new(file));
    decoder.set_transformations(png::Transformations::EXPAND);
    let mut reader = decoder.read_info().ok()?;
    let mut pixels = vec![0; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut pixels).ok()?;
    assert_eq!(
        (info.width, info.height),
        (WIDTH, HEIGHT),
        "{}",
        path.display()
    );
    assert_eq!(info.color_type, png::ColorType::Rgba, "{}", path.display());
    pixels.truncate(info.buffer_size());
    Some(pixels)
}

fn compare(name: &str, actual: &[u8]) {
    let reference = reference_path(name);
    if env_flag("TESSALY_UPDATE_REFERENCES") {
        write_png(&reference, actual);
        eprintln!("updated {}", reference.display());
        return;
    }
    let expected = read_png(&reference).unwrap_or_else(|| {
        panic!(
            "missing reference {}; run with TESSALY_UPDATE_REFERENCES=1 to create it",
            reference.display()
        )
    });

    let mut diff = Vec::with_capacity(actual.len());
    let mut different = 0usize;
    for (a, e) in actual
        .as_chunks::<4>()
        .0
        .iter()
        .zip(expected.as_chunks::<4>().0)
    {
        let max = a
            .iter()
            .zip(e)
            .map(|(a, e)| a.abs_diff(*e))
            .max()
            .unwrap_or(0);
        if max > CHANNEL_TOLERANCE {
            different += 1;
            diff.extend_from_slice(&[255, 0, 255, 255]);
        } else {
            let gray = max.saturating_mul(8);
            diff.extend_from_slice(&[gray, gray, gray, 255]);
        }
    }
    let fraction = different as f64 / f64::from(WIDTH * HEIGHT);
    if fraction > PIXEL_TOLERANCE {
        let dir = output_dir();
        write_png(&dir.join(format!("{name}.actual.png")), actual);
        write_png(&dir.join(format!("{name}.diff.png")), &diff);
        panic!(
            "{name}: {:.2}% of pixels differ from {} (allowed {:.2}%); see {}",
            fraction * 100.0,
            reference.display(),
            PIXEL_TOLERANCE * 100.0,
            dir.display()
        );
    }
}

fn run_image_test(name: &str, scene: impl FnOnce(&mut VulkanDevice) -> Vec<u8>) {
    let _guard = GPU.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let Some(mut device) = device() else { return };
    let errors_before = validation_error_count();
    let pixels = scene(&mut device);
    drop(device);
    assert_eq!(
        validation_error_count(),
        errors_before,
        "{name}: the validation layers reported errors"
    );
    compare(name, &pixels);
}

#[test]
fn triangle() {
    run_image_test("triangle", |device| {
        let scene = TriangleScene::new(device, FORMAT).unwrap();
        let pixels = render(device, |_, graph, target| {
            scene.add_to_graph(graph, target, 1.0, 0.3);
        });
        scene.destroy(device);
        pixels
    });
}

#[test]
fn textured_mesh() {
    run_image_test("textured_mesh", |device| {
        let scene = MeshScene::new(device, FORMAT).unwrap();
        let pixels = render(device, |device, graph, target| {
            scene.add_to_graph(device, graph, target, WIDTH, HEIGHT, 1.0);
        });
        scene.destroy(device);
        pixels
    });
}

#[test]
fn cube_field() {
    run_image_test("cube_field", |device| {
        let mut scene = CubeFieldScene::new(device, FORMAT).unwrap();
        let grid = CubeFieldScene::GRID as usize;
        assert_eq!(scene.cube_count(), grid * grid);
        scene.update(1.5);
        let pixels = render(device, |device, graph, target| {
            scene.add_to_graph(device, graph, target, WIDTH, HEIGHT);
        });
        scene.destroy(device);
        pixels
    });
}

#[test]
fn pbr() {
    run_image_test("pbr", |device| {
        let mut scene = PbrScene::new(device, FORMAT).unwrap();
        let pixels = render(device, |device, graph, target| {
            scene
                .add_to_graph(device, graph, target, WIDTH, HEIGHT, 0.0)
                .unwrap();
        });
        // The ground and all 15 spheres are in view; nothing is culled.
        assert_eq!(scene.stats.instances, 16);
        assert_eq!(scene.stats.visible_instances, 16);
        assert_eq!(scene.stats.draws, 16);
        // Every cascade draws at least the spheres near the camera.
        assert!(scene.stats.shadow_draws > 0);
        assert_eq!(scene.stats.lights, 7);
        scene.destroy(device);
        pixels
    });
}

/// A compute pass writes a storage buffer that a draw then reads, which
/// exercises compute pipelines, dispatches and the barrier between them.
#[test]
fn compute() {
    const SPV: &[u8] = include_bytes!("../shaders/spirv/compute_pattern.spv");
    run_image_test("compute", |device| {
        let compute = device
            .create_compute_pipeline(&ComputePipelineDesc {
                label: "compute pattern",
                shader: ShaderCode {
                    bytes: SPV,
                    entry_point: "cs_main",
                },
            })
            .unwrap();
        let draw = device
            .create_graphics_pipeline(&GraphicsPipelineDesc {
                label: "draw pattern",
                vertex: ShaderCode {
                    bytes: SPV,
                    entry_point: "vs_main",
                },
                fragment: Some(ShaderCode {
                    bytes: SPV,
                    entry_point: "fs_main",
                }),
                vertex_buffers: &[],
                topology: PrimitiveTopology::TriangleList,
                cull_mode: CullMode::None,
                front_face: FrontFace::CounterClockwise,
                color_targets: &[tessaly_rhi::ColorTarget {
                    format: FORMAT,
                    blend: None,
                }],
                depth: None,
            })
            .unwrap();
        let buffer = device
            .create_buffer(
                &BufferDesc {
                    size: 16 * 16 * 16,
                    usage: BufferUsage::STORAGE,
                    memory: MemoryLocation::GpuOnly,
                },
                "pattern",
            )
            .unwrap();
        let index = device.buffer_index(buffer);
        let push: Vec<u8> = [index, 1.0f32.to_bits()]
            .iter()
            .flat_map(|u| u.to_le_bytes())
            .collect();
        let pixels = render(device, |_, graph, target| {
            let pattern = graph.import_buffer(buffer, Access::Undefined, None);
            let compute_push = push.clone();
            graph
                .add_pass("fill pattern")
                .buffer_access(pattern, Access::ShaderWrite)
                .execute(move |cmd, _| {
                    cmd.bind_pipeline(compute);
                    cmd.push_constants(&compute_push);
                    cmd.dispatch(2, 2, 1);
                });
            graph
                .add_pass("draw pattern")
                .buffer_access(pattern, Access::ShaderRead)
                .color(target, LoadOp::DontCare, StoreOp::Store)
                .execute(move |cmd, _| {
                    cmd.bind_pipeline(draw);
                    cmd.push_constants(&push);
                    cmd.draw(0..3, 0..1);
                });
        });
        device.destroy_pipeline(compute);
        device.destroy_pipeline(draw);
        device.destroy_buffer(buffer);
        pixels
    });
}

/// Hand-made 4x4 blocks of every compressed format decode to the expected
/// colors: texel (0, 0) and texel (1, 0) of each block differ, so index order
/// is checked too. Formats the GPU cannot sample are skipped.
#[test]
fn compressed_formats_decode() {
    const SPV: &[u8] = include_bytes!("../shaders/spirv/blit.spv");
    let _guard = GPU.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let Some(mut device) = device() else { return };
    let errors_before = validation_error_count();

    let bc1 = [0x00, 0xF8, 0x1F, 0x00, 0x54, 0x55, 0x55, 0x55]; // red, then blue
    let bc4 = [200, 50, 0x08, 0, 0, 0, 0, 0]; // 200, then 50
    let green = [0xE0, 0x07, 0xE0, 0x07, 0, 0, 0, 0];
    let bc3: Vec<u8> = [255, 0, 0x01, 0, 0, 0, 0, 0]
        .iter()
        .chain(&green)
        .copied()
        .collect();
    let bc5: Vec<u8> = bc4
        .iter()
        .chain(&[100, 100, 0, 0, 0, 0, 0, 0])
        .copied()
        .collect();
    // An ASTC void-extent block: one constant color, RGBA as UNORM16.
    let mut astc = 0xFFFF_FFFF_FFFF_FDFCu64.to_le_bytes().to_vec();
    for channel in [0xFFFFu16, 0x8080, 0, 0xFFFF] {
        astc.extend_from_slice(&channel.to_le_bytes());
    }
    // Format, block, expected texel (0, 0), expected texel (1, 0).
    type Case<'a> = (Format, &'a [u8], [u8; 4], [u8; 4]);
    let cases: [Case; 5] = [
        (Format::Bc1Unorm, &bc1, [255, 0, 0, 255], [0, 0, 255, 255]),
        (Format::Bc3Unorm, &bc3, [0, 255, 0, 0], [0, 255, 0, 255]),
        (Format::Bc4Unorm, &bc4, [200, 0, 0, 255], [50, 0, 0, 255]),
        (
            Format::Bc5Unorm,
            &bc5,
            [200, 100, 0, 255],
            [50, 100, 0, 255],
        ),
        (
            Format::Astc4x4Unorm,
            &astc,
            [255, 128, 0, 255],
            [255, 128, 0, 255],
        ),
    ];

    let pipeline = device
        .create_graphics_pipeline(&GraphicsPipelineDesc {
            label: "blit",
            vertex: ShaderCode {
                bytes: SPV,
                entry_point: "vs_main",
            },
            fragment: Some(ShaderCode {
                bytes: SPV,
                entry_point: "fs_main",
            }),
            vertex_buffers: &[],
            topology: PrimitiveTopology::TriangleList,
            cull_mode: CullMode::None,
            front_face: FrontFace::CounterClockwise,
            color_targets: &[tessaly_rhi::ColorTarget {
                format: Format::Rgba8Unorm,
                blend: None,
            }],
            depth: None,
        })
        .unwrap();
    let sampler = device
        .create_sampler(&tessaly_rhi::SamplerDesc::NEAREST_CLAMP)
        .unwrap();
    let target = device
        .create_texture(
            &TextureDesc::new_2d(
                4,
                4,
                Format::Rgba8Unorm,
                TextureUsage::COLOR_ATTACHMENT | TextureUsage::TRANSFER_SRC,
            ),
            "decode target",
        )
        .unwrap();
    let mut checked = Vec::new();
    for (format, block, first, second) in cases {
        if !device.info().supports_format(format) {
            eprintln!("skipped {format:?}: not supported by this GPU");
            continue;
        }
        let texture = device
            .create_texture(
                &TextureDesc::new_2d(
                    4,
                    4,
                    format,
                    TextureUsage::SAMPLED | TextureUsage::TRANSFER_DST,
                ),
                "compressed",
            )
            .unwrap();
        device
            .upload_texture(texture, block, Access::ShaderRead)
            .unwrap();
        let push: Vec<u8> = [device.texture_index(texture), device.sampler_index(sampler)]
            .iter()
            .flat_map(|u| u.to_le_bytes())
            .collect();
        device.begin_frame().unwrap().unwrap();
        let mut graph = RenderGraph::new();
        let id = graph.import_texture(
            "target",
            target,
            Access::Undefined,
            Some(Access::TransferSrc),
        );
        graph
            .add_pass("blit")
            .color(id, LoadOp::DontCare, StoreOp::Store)
            .execute(move |cmd, _| {
                cmd.bind_pipeline(pipeline);
                cmd.push_constants(&push);
                cmd.draw(0..3, 0..1);
            });
        let mut transients = TransientTextures::new();
        graph.execute(&mut device, &mut transients).unwrap();
        device.end_frame().unwrap();
        device.wait_idle().unwrap();
        let pixels = device.read_texture(target, Access::TransferSrc).unwrap();
        let close = |actual: &[u8], expected: [u8; 4]| {
            actual.iter().zip(expected).all(|(a, e)| a.abs_diff(e) <= 2)
        };
        assert!(
            close(&pixels[0..4], first) && close(&pixels[4..8], second),
            "{format:?}: decoded {:?} and {:?}, expected {first:?} and {second:?}",
            &pixels[0..4],
            &pixels[4..8]
        );
        device.destroy_texture(texture);
        checked.push(format);
    }
    eprintln!("decoded {checked:?}");
    device.destroy_texture(target);
    device.destroy_sampler(sampler);
    device.destroy_pipeline(pipeline);
    drop(device);
    assert_eq!(
        validation_error_count(),
        errors_before,
        "the validation layers reported errors"
    );
}

/// The checked-in SPIR-V must match the Slang sources.
#[test]
fn compiled_shaders_are_up_to_date() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("shaders");
    let stale = tessaly_shader::manifest::check(&dir).unwrap();
    assert!(
        stale.is_empty(),
        "shaders changed without recompiling: {}; run `cargo run -p tessaly_shader -- build {}`",
        stale.join(", "),
        dir.display()
    );
}
