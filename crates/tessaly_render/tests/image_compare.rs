//! Image-comparison tests: render scenes offscreen and compare them with
//! reference images in `tests/reference`.
//!
//! - The tests run on the backend that `TESSALY_BACKEND` names (`vulkan`,
//!   the default, or `d3d12`), against the same references.
//! - Without a device the tests are skipped, unless
//!   `TESSALY_REQUIRE_GPU=1` is set (CI sets it and runs them on Lavapipe,
//!   Mesa's software Vulkan driver).
//! - `TESSALY_UPDATE_REFERENCES=1` writes the rendered images as the new
//!   references instead of comparing.
//! - On a mismatch, the rendered image and a difference image are written to
//!   `target/image-tests`.
//!
//! The comparison tolerates small differences, because GPUs and drivers
//! differ slightly in rasterization and filtering.

#[path = "../examples/common/atrium.rs"]
mod atrium;
#[path = "../examples/common/scenes.rs"]
mod scenes;

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use atrium::AtriumScene;
use scenes::{CubeFieldScene, MeshScene, PbrScene, TriangleScene};
use tessaly::gpu::{AnyDevice, Backend, DeviceOptions, validation_error_count};
use tessaly_assets::{TextureData, TextureFormat};
use tessaly_math::Vec3;
use tessaly_render::encode::{CookTarget, TextureEncoder};
use tessaly_render::{FpsCamera, RenderGraph, SceneShaders, TextureId, TransientTextures};
use tessaly_rhi::{
    Access, BufferDesc, BufferUsage, ComputePipelineDesc, CullMode, Device, Format, FrontFace,
    GraphicsPipelineDesc, LoadOp, MemoryLocation, PrimitiveTopology, ShaderCode, ShaderModule,
    StoreOp, TextureDesc, TextureUsage,
};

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

/// A device of the backend `TESSALY_BACKEND` names (Vulkan by default).
fn device() -> Option<AnyDevice> {
    // Validation messages go to the log; without a logger a failing test would
    // only say that errors were reported, not which ones.
    let _ = env_logger::builder().is_test(true).try_init();
    let backend = Backend::from_env();
    match AnyDevice::new_headless(backend, &DeviceOptions::new("image tests")) {
        Ok(device) => Some(device),
        Err(err) if !env_flag("TESSALY_REQUIRE_GPU") => {
            eprintln!("skipped: no {backend:?} device ({err})");
            None
        }
        Err(err) => panic!("TESSALY_REQUIRE_GPU=1 but no {backend:?} device: {err}"),
    }
}

/// Renders one frame into an offscreen texture and reads it back.
fn render(
    device: &mut AnyDevice,
    add_passes: impl FnOnce(&mut AnyDevice, &mut RenderGraph<'_>, TextureId),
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

fn run_image_test(name: &str, scene: impl FnOnce(&mut AnyDevice) -> Vec<u8>) {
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
        let mut scene = PbrScene::new(device, FORMAT, CookTarget::Uncompressed).unwrap();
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

/// Reloading the renderer's shaders rebuilds its pipelines without changing
/// the image; names the renderer does not use are ignored.
#[test]
fn shader_reload() {
    run_image_test("pbr", |device| {
        let mut scene = PbrScene::new(device, FORMAT, CookTarget::Uncompressed).unwrap();
        // One frame with the first pipelines, so the reload replaces ones
        // the GPU has used.
        render(device, |device, graph, target| {
            scene
                .add_to_graph(device, graph, target, WIDTH, HEIGHT, 0.0)
                .unwrap();
        });
        // Hot reload recompiles SPIR-V only, so it replaces shaders on Vulkan
        // alone; other backends draw with the shaders they have.
        if device.backend() == Backend::Vulkan {
            let embedded = SceneShaders::embedded();
            for name in SceneShaders::NAMES {
                let spirv = embedded.spirv(name).unwrap().to_vec();
                assert!(scene.renderer.reload_shader(device, name, spirv).unwrap());
            }
        } else {
            eprintln!("shader_reload: hot reload is Vulkan only; not reloading");
        }
        assert!(
            !scene
                .renderer
                .reload_shader(device, "nope", vec![])
                .unwrap()
        );
        let pixels = render(device, |device, graph, target| {
            scene
                .add_to_graph(device, graph, target, WIDTH, HEIGHT, 0.0)
                .unwrap();
        });
        scene.destroy(device);
        pixels
    });
}

/// The atrium from inside a colonnade: many instances, shadows from thin
/// casters, alpha-masked banners and torches.
#[test]
fn atrium() {
    run_image_test("atrium", |device| {
        let mut scene = AtriumScene::new(device, FORMAT, CookTarget::Uncompressed).unwrap();
        scene.camera = FpsCamera::looking_at(Vec3::new(11.0, 1.8, -3.0), Vec3::new(-2.0, 3.0, 2.5));
        let pixels = render(device, |device, graph, target| {
            scene
                .add_to_graph(device, graph, target, WIDTH, HEIGHT, 0.0)
                .unwrap();
        });
        let stats = scene.stats;
        assert_eq!(stats.instances, 107);
        // Things behind the camera are culled.
        assert!(stats.visible_instances < stats.instances, "{stats:?}");
        assert!(stats.visible_instances > 40, "{stats:?}");
        assert!(stats.shadow_draws > 0);
        assert_eq!(stats.lights, 8);
        scene.destroy(device);
        pixels
    });
}

/// The GPU times every pass of the render graph, inside a whole-frame region,
/// and reports them once the frame has finished.
#[test]
fn gpu_timings_cover_every_pass() {
    let _guard = GPU.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let Some(mut device) = device() else { return };
    let errors_before = validation_error_count();
    let mut scene = PbrScene::new(&mut device, FORMAT, CookTarget::Uncompressed).unwrap();
    // The timings of a frame arrive when its slot is reused.
    for _ in 0..=device.info().frames_in_flight {
        render(&mut device, |device, graph, target| {
            scene
                .add_to_graph(device, graph, target, WIDTH, HEIGHT, 0.0)
                .unwrap();
        });
    }
    let timings = device.gpu_timings().to_vec();
    eprintln!("{timings:#?}");
    if !timings.is_empty() {
        assert_eq!(timings[0].name, "frame");
        assert_eq!(timings[0].depth, 0);
        let passes: Vec<&str> = timings
            .iter()
            .filter(|t| t.depth == 1)
            .map(|t| t.name.as_str())
            .collect();
        assert_eq!(passes, ["shadows", "light culling", "scene", "tonemap"]);
        let inside: f64 = timings
            .iter()
            .filter(|t| t.depth == 1)
            .map(|t| t.milliseconds)
            .sum();
        assert!(timings.iter().all(|t| t.milliseconds >= 0.0));
        // Passes run one after another, inside the frame.
        assert!(
            inside <= timings[0].milliseconds * 1.01 + 1e-3,
            "{timings:?}"
        );
    } else {
        eprintln!("skipped: the GPU writes no timestamps");
    }
    scene.destroy(&mut device);
    drop(device);
    assert_eq!(
        validation_error_count(),
        errors_before,
        "the validation layers reported errors"
    );
}

/// A compute pass writes a storage buffer that a draw then reads, which
/// exercises compute pipelines, dispatches and the barrier between them.
#[test]
fn compute() {
    const PATTERN: ShaderModule<'static> = tessaly_render::include_shader!(
        "shaders",
        "compute_pattern",
        ["cs_main", "vs_main", "fs_main"]
    );
    run_image_test("compute", |device| {
        let compute = device
            .create_compute_pipeline(&ComputePipelineDesc {
                label: "compute pattern",
                shader: ShaderCode::new(PATTERN, "cs_main"),
            })
            .unwrap();
        let draw = device
            .create_graphics_pipeline(&GraphicsPipelineDesc {
                label: "draw pattern",
                vertex: ShaderCode::new(PATTERN, "vs_main"),
                fragment: Some(ShaderCode::new(PATTERN, "fs_main")),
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

/// Draws mip 0 of `texture` (`width` by `height`) into an RGBA8 target of
/// the same size, sampling without filtering, and reads it back.
fn decode_on_gpu(
    device: &mut AnyDevice,
    texture: tessaly_rhi::Texture,
    width: u32,
    height: u32,
) -> Vec<u8> {
    const BLIT: ShaderModule<'static> =
        tessaly_render::include_shader!("shaders", "blit", ["vs_main", "fs_main"]);
    let pipeline = device
        .create_graphics_pipeline(&GraphicsPipelineDesc {
            label: "blit",
            vertex: ShaderCode::new(BLIT, "vs_main"),
            fragment: Some(ShaderCode::new(BLIT, "fs_main")),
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
                width,
                height,
                Format::Rgba8Unorm,
                TextureUsage::COLOR_ATTACHMENT | TextureUsage::TRANSFER_SRC,
            ),
            "decode target",
        )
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
    graph.execute(device, &mut transients).unwrap();
    device.end_frame().unwrap();
    device.wait_idle().unwrap();
    let pixels = device.read_texture(target, Access::TransferSrc).unwrap();
    device.destroy_texture(target);
    device.destroy_sampler(sampler);
    device.destroy_pipeline(pipeline);
    pixels
}

/// Uploads a cooked texture (all mips) for sampling.
fn upload(device: &mut AnyDevice, texture: &TextureData) -> tessaly_rhi::Texture {
    let handle = device
        .create_texture(
            &TextureDesc {
                width: texture.width,
                height: texture.height,
                mip_levels: texture.mips.len() as u32,
                format: tessaly_render::scene::rhi_format(texture.format),
                usage: TextureUsage::SAMPLED | TextureUsage::TRANSFER_DST,
            },
            "test texture",
        )
        .unwrap();
    device
        .upload_texture(handle, &texture.mips.concat(), Access::ShaderRead)
        .unwrap();
    handle
}

/// Hand-made 4x4 blocks of every compressed format decode to the expected
/// colors: texel (0, 0) and texel (1, 0) of each block differ, so index order
/// is checked too. Formats the GPU cannot sample are skipped.
#[test]
fn compressed_formats_decode() {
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
    type Case<'a> = (TextureFormat, &'a [u8], [u8; 4], [u8; 4]);
    let cases: [Case; 5] = [
        (
            TextureFormat::Bc1Unorm,
            &bc1,
            [255, 0, 0, 255],
            [0, 0, 255, 255],
        ),
        (
            TextureFormat::Bc3Unorm,
            &bc3,
            [0, 255, 0, 0],
            [0, 255, 0, 255],
        ),
        (
            TextureFormat::Bc4Unorm,
            &bc4,
            [200, 0, 0, 255],
            [50, 0, 0, 255],
        ),
        (
            TextureFormat::Bc5Unorm,
            &bc5,
            [200, 100, 0, 255],
            [50, 100, 0, 255],
        ),
        (
            TextureFormat::Astc4x4Unorm,
            &astc,
            [255, 128, 0, 255],
            [255, 128, 0, 255],
        ),
    ];
    let mut checked = Vec::new();
    for (format, block, first, second) in cases {
        if !device
            .info()
            .supports_format(tessaly_render::scene::rhi_format(format))
        {
            eprintln!("skipped {format:?}: not supported by this GPU");
            continue;
        }
        let texture = TextureData {
            name: String::new(),
            width: 4,
            height: 4,
            format,
            mips: vec![block.to_vec(), block.to_vec(), block.to_vec()],
        };
        let handle = upload(&mut device, &texture);
        let pixels = decode_on_gpu(&mut device, handle, 4, 4);
        device.destroy_texture(handle);
        let close = |actual: &[u8], expected: [u8; 4]| {
            actual.iter().zip(expected).all(|(a, e)| a.abs_diff(e) <= 2)
        };
        assert!(
            close(&pixels[0..4], first) && close(&pixels[4..8], second),
            "{format:?}: decoded {:?} and {:?}, expected {first:?} and {second:?}",
            &pixels[0..4],
            &pixels[4..8]
        );
        checked.push(format);
    }
    eprintln!("decoded {checked:?}");
    drop(device);
    assert_eq!(
        validation_error_count(),
        errors_before,
        "the validation layers reported errors"
    );
}

/// A deterministic test image: smooth color gradients, a sine pattern and
/// some noise, like the mix of detail in real textures.
fn test_image(size: u32) -> Vec<u8> {
    let mut seed = 12345u32;
    let mut pixels = Vec::with_capacity((size * size * 4) as usize);
    for y in 0..size {
        for x in 0..size {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let noise = (seed >> 24) as f32 / 255.0 * 24.0 - 12.0;
            let (u, v) = (x as f32 / size as f32, y as f32 / size as f32);
            let wave = (u * 12.0).sin() * (v * 9.0).cos();
            let r = 40.0 + 180.0 * u + 20.0 * wave + noise;
            let g = 60.0 + 150.0 * v - 30.0 * wave + noise;
            let b = 120.0 + 80.0 * (1.0 - u) * v + 40.0 * wave + noise;
            let a = 255.0 * (0.5 + 0.5 * ((u + v) * 7.0).sin());
            pixels.extend([r, g, b, a].map(|c| c.clamp(0.0, 255.0) as u8));
        }
    }
    pixels
}

/// Peak signal-to-noise ratio of `channels` between two RGBA8 images, in dB.
fn psnr(a: &[u8], b: &[u8], channels: &[usize]) -> f64 {
    let mut sum = 0.0;
    let mut count = 0usize;
    for (pa, pb) in a.as_chunks::<4>().0.iter().zip(b.as_chunks::<4>().0) {
        for &c in channels {
            let d = f64::from(pa[c]) - f64::from(pb[c]);
            sum += d * d;
            count += 1;
        }
    }
    let mse = sum / count as f64;
    if mse == 0.0 {
        f64::INFINITY
    } else {
        10.0 * (255.0 * 255.0 / mse).log10()
    }
}

/// The GPU block encoders keep the image close to the source.
#[test]
fn bc_encoding_quality() {
    let _guard = GPU.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let Some(mut device) = device() else { return };
    if !device.info().supports_bc {
        eprintln!("skipped: the GPU cannot sample BC formats");
        return;
    }
    let errors_before = validation_error_count();
    const SIZE: u32 = 64;
    let source = TextureData {
        name: "test".to_owned(),
        width: SIZE,
        height: SIZE,
        format: TextureFormat::Rgba8Unorm,
        mips: tessaly_assets::generate_mips(
            SIZE,
            SIZE,
            TextureFormat::Rgba8Unorm,
            test_image(SIZE),
        ),
    };
    let encoder = TextureEncoder::new(&mut device).unwrap();
    // Format, channels compared, minimum PSNR in dB.
    let cases: [(TextureFormat, &[usize], f64); 4] = [
        (TextureFormat::Bc1Unorm, &[0, 1, 2], 32.0),
        (TextureFormat::Bc3Unorm, &[0, 1, 2, 3], 32.0),
        (TextureFormat::Bc4Unorm, &[0], 42.0),
        (TextureFormat::Bc5Unorm, &[0, 1], 42.0),
    ];
    for (format, channels, minimum) in cases {
        let encoded = encoder.encode(&mut device, &source, format).unwrap();
        assert_eq!(encoded.mips.len(), source.mips.len());
        for (level, mip) in encoded.mips.iter().enumerate() {
            let size = (SIZE >> level).max(1);
            assert_eq!(
                mip.len(),
                format.level_size(size, size),
                "{format:?} level {level}"
            );
        }
        let handle = upload(&mut device, &encoded);
        let decoded = decode_on_gpu(&mut device, handle, SIZE, SIZE);
        device.destroy_texture(handle);
        let quality = psnr(&decoded, &source.mips[0], channels);
        eprintln!("{format:?}: {quality:.1} dB");
        assert!(
            quality >= minimum,
            "{format:?}: {quality:.1} dB, expected at least {minimum} dB"
        );
    }
    encoder.destroy(&mut device);
    drop(device);
    assert_eq!(
        validation_error_count(),
        errors_before,
        "the validation layers reported errors"
    );
}

/// Decodes ASTC 4x4 blocks on the CPU with an independent decoder.
fn decode_astc(blocks: &[u8], width: u32, height: u32) -> Vec<u8> {
    let mut pixels = vec![0; (width * height * 4) as usize];
    let blocks_x = width.div_ceil(4);
    for (index, block) in blocks.as_chunks::<16>().0.iter().enumerate() {
        let (bx, by) = (index as u32 % blocks_x, index as u32 / blocks_x);
        let valid = astc_decode::astc_decode_block(
            block,
            astc_decode::Footprint::ASTC_4X4,
            |x, y, color| {
                let (px, py) = (bx * 4 + x, by * 4 + y);
                if px < width && py < height {
                    let i = ((py * width + px) * 4) as usize;
                    pixels[i..i + 4].copy_from_slice(&color);
                }
            },
        );
        assert!(valid, "block {index} is not a valid ASTC block");
    }
    pixels
}

/// The GPU ASTC encoder keeps the image close to the source, for opaque
/// blocks and blocks with alpha, and its blocks decode the same on the CPU
/// and (where the GPU supports ASTC) on the GPU.
#[test]
fn astc_encoding_quality() {
    let _guard = GPU.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let Some(mut device) = device() else { return };
    let errors_before = validation_error_count();
    const SIZE: u32 = 64;
    let encoder = TextureEncoder::new(&mut device).unwrap();
    let mut opaque = test_image(SIZE);
    for pixel in opaque.as_chunks_mut::<4>().0 {
        pixel[3] = 255;
    }
    // Image, channels compared, minimum PSNR in dB.
    let cases: [(&str, Vec<u8>, &[usize], f64); 2] = [
        ("opaque", opaque, &[0, 1, 2, 3], 35.0),
        ("alpha", test_image(SIZE), &[0, 1, 2, 3], 30.0),
    ];
    for (name, image, channels, minimum) in cases {
        let source = TextureData {
            name: name.to_owned(),
            width: SIZE,
            height: SIZE,
            format: TextureFormat::Rgba8Unorm,
            mips: tessaly_assets::generate_mips(SIZE, SIZE, TextureFormat::Rgba8Unorm, image),
        };
        let encoded = encoder
            .encode(&mut device, &source, TextureFormat::Astc4x4Unorm)
            .unwrap();
        for (level, (mip, original)) in encoded.mips.iter().zip(&source.mips).enumerate() {
            let size = (SIZE >> level).max(1);
            assert_eq!(
                mip.len(),
                TextureFormat::Astc4x4Unorm.level_size(size, size)
            );
            // Every level must decode; small levels have few colors, which
            // one line per block cannot always fit, so only level 0 is scored.
            let decoded = decode_astc(mip, size, size);
            if level == 0 {
                let quality = psnr(&decoded, original, channels);
                eprintln!("ASTC {name}: {quality:.1} dB");
                assert!(
                    quality >= minimum,
                    "ASTC {name}: {quality:.1} dB, expected at least {minimum} dB"
                );
            }
        }
        if device.info().supports_format(Format::Astc4x4Unorm) {
            let handle = upload(&mut device, &encoded);
            let gpu = decode_on_gpu(&mut device, handle, SIZE, SIZE);
            device.destroy_texture(handle);
            let cpu = decode_astc(&encoded.mips[0], SIZE, SIZE);
            let worst = gpu
                .iter()
                .zip(&cpu)
                .map(|(a, b)| a.abs_diff(*b))
                .max()
                .unwrap();
            eprintln!("ASTC {name}: GPU and CPU decodes differ by at most {worst}");
            assert!(
                worst <= 1,
                "the GPU decodes ASTC {name} differently (by {worst})"
            );
        } else {
            eprintln!("ASTC {name}: the GPU cannot sample ASTC, checked on the CPU only");
        }
    }
    encoder.destroy(&mut device);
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

/// An egui interface with text, widgets and an image of a render: checks
/// the font atlas, clipping, blending and user textures.
#[cfg(feature = "egui")]
#[test]
fn egui_ui() {
    use tessaly_render::EguiRenderer;

    run_image_test("egui", |device| {
        let mut ui = EguiRenderer::new(device, FORMAT).unwrap();
        let triangle = TriangleScene::new(device, FORMAT).unwrap();
        let ctx = egui::Context::default();
        let input = || egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(WIDTH as f32, HEIGHT as f32),
            )),
            ..egui::RawInput::default()
        };
        let draw = |ui: &mut egui::Ui| {
            egui::Frame::new()
                .fill(egui::Color32::from_rgb(30, 34, 44))
                .inner_margin(8.0)
                .show(ui, |ui| {
                    ui.heading("Tessaly");
                    ui.label("Text, widgets and a render.");
                    let _ = ui.button("A button");
                    let mut value = 0.4;
                    ui.add(egui::Slider::new(&mut value, 0.0..=1.0));
                    ui.image((egui::TextureId::User(1), egui::vec2(96.0, 96.0)));
                });
        };
        // egui lays some things out in a first pass; draw the second.
        let mut first = ctx.run_ui(input(), draw);
        ui.update_textures(device, &mut first.textures_delta)
            .unwrap();
        ui.free_textures(device, &mut first.textures_delta);
        let mut output = ctx.run_ui(input(), draw);
        ui.update_textures(device, &mut output.textures_delta)
            .unwrap();
        let primitives = ctx.tessellate(output.shapes, output.pixels_per_point);
        assert!(ui.texture_count() > 0, "the font atlas exists");

        let pixels = render(device, |device, graph, target| {
            graph
                .add_pass("clear")
                .color(target, LoadOp::Clear([0.0, 0.0, 0.0, 1.0]), StoreOp::Store)
                .execute(|_, _| {});
            let viewport = graph.create_texture(
                "viewport",
                TextureDesc::new_2d(
                    96,
                    96,
                    FORMAT,
                    TextureUsage::COLOR_ATTACHMENT | TextureUsage::SAMPLED,
                ),
            );
            triangle.add_to_graph(graph, viewport, 1.0, 0.3);
            ui.add_to_graph(
                device,
                graph,
                target,
                WIDTH,
                HEIGHT,
                output.pixels_per_point,
                &primitives,
                &[(1, viewport)],
            )
            .unwrap();
        });
        ui.free_textures(device, &mut output.textures_delta);
        ui.destroy(device);
        triangle.destroy(device);
        pixels
    });
}

#[test]
fn animated_models_are_posed() {
    use tessaly_anim::AnimationPlayer;
    use tessaly_assets::{AnimatedProperty, AnimationData, ChannelData, Interpolation};
    use tessaly_ecs::World;
    use tessaly_math::Transform;
    use tessaly_render::{Model, Models};

    let _guard = GPU.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let Some(mut device) = device() else { return };
    // A cube that slides from x = 0 to x = 4 over two seconds.
    let mut scene = tessaly_render::model::builtin_scene("builtin:cube").unwrap();
    scene.nodes[0].name = "cube".to_owned();
    scene.animations.push(AnimationData {
        name: "slide".to_owned(),
        duration: 2.0,
        channels: vec![ChannelData {
            node: 0,
            property: AnimatedProperty::Translation,
            interpolation: Interpolation::Linear,
            times: vec![0.0, 2.0],
            values: vec![[0.0; 4], [4.0, 0.0, 0.0, 0.0]],
        }],
    });
    let dir = std::env::temp_dir().join(format!("tessaly-anim-model-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("slide.tscene"),
        tessaly_assets::write_scene(&scene),
    )
    .unwrap();

    let mut world = World::new();
    let still = world.spawn((
        Transform::from_translation(Vec3::new(0.0, 10.0, 0.0)),
        Model::new("slide.tscene"),
    ));
    let moving = world.spawn((
        Transform::from_translation(Vec3::new(0.0, 20.0, 0.0)),
        Model::new("slide.tscene"),
        AnimationPlayer {
            time: 1.5,
            ..AnimationPlayer::new("slide")
        },
    ));
    let mut models = Models::new(&dir);
    models.update(&mut device, &world);
    assert!(models.errors().is_empty(), "{:?}", models.errors());
    assert_eq!(models.animation_names("slide.tscene"), Some(vec!["slide"]));
    let positions: Vec<Vec3> = models.scenes()[0]
        .instances
        .iter()
        .map(|i| i.transform.transform_point3(Vec3::ZERO))
        .collect();
    // Without a player the model stays as authored; with one it is three
    // quarters of the way along.
    assert_eq!(
        positions,
        [Vec3::new(0.0, 10.0, 0.0), Vec3::new(3.0, 20.0, 0.0)]
    );
    assert!(models.entity_bounds(still).is_some() && models.entity_bounds(moving).is_some());
    models.destroy(&mut device);
    let _ = std::fs::remove_dir_all(&dir);
}

/// A tube skinned to two joints, its upper half bent sideways by the
/// second joint, on a ground plane.
fn skinned_tube_scene() -> tessaly_assets::SceneData {
    use tessaly_assets::{
        MaterialData, MeshData, NodeData, SceneData, SkinData, SkinWeights, Submesh, Vertex, shapes,
    };
    use tessaly_math::{Aabb, Mat4, Quat, Transform};

    let (segments, rings, radius) = (24_u32, 17_u32, 0.25_f32);
    let mut vertices = Vec::new();
    let mut skin = Vec::new();
    for ring in 0..rings {
        let y = 2.0 * ring as f32 / (rings - 1) as f32;
        // The upper joint's weight rises smoothly around the elbow.
        let s = ((y - 0.7) / 0.6).clamp(0.0, 1.0);
        let upper = s * s * (3.0 - 2.0 * s);
        for segment in 0..=segments {
            let angle = std::f32::consts::TAU * segment as f32 / segments as f32;
            let (sin, cos) = angle.sin_cos();
            vertices.push(Vertex {
                position: [radius * cos, y, radius * sin],
                normal: [cos, 0.0, sin],
                uv: [segment as f32 / segments as f32, y / 2.0],
                ..Vertex::default()
            });
            skin.push(SkinWeights {
                joints: [0, 1, 0, 0],
                weights: [1.0 - upper, upper, 0.0, 0.0],
            });
        }
    }
    let mut indices = Vec::new();
    let row = segments + 1;
    for ring in 0..rings - 1 {
        for segment in 0..segments {
            let a = ring * row + segment;
            let (b, c, d) = (a + 1, a + row, a + row + 1);
            indices.extend([a, c, b, b, c, d]);
        }
    }
    tessaly_assets::generate_tangents(&mut vertices, &indices);
    let tube = MeshData {
        name: "tube".to_owned(),
        bounds: Aabb::from_points(vertices.iter().map(|v| Vec3::from(v.position))),
        submeshes: vec![Submesh {
            first_index: 0,
            index_count: indices.len() as u32,
            material: 0,
        }],
        vertices,
        indices,
        skin,
    };
    let mut scene = SceneData::default();
    for color in [[0.9, 0.35, 0.2, 1.0], [0.7, 0.7, 0.7, 1.0]] {
        scene.materials.push(MaterialData {
            base_color: color,
            metallic: 0.0,
            roughness: 0.5,
            ..MaterialData::default()
        });
    }
    scene.meshes.push(tube);
    scene.meshes.push(shapes::plane(6.0, 1.0, 1));
    let node = |name: &str, parent, transform, mesh, skin| NodeData {
        name: name.to_owned(),
        parent,
        transform,
        mesh,
        skin,
    };
    scene
        .nodes
        .push(node("root", None, Transform::IDENTITY, None, None));
    scene.nodes.push(node(
        "elbow",
        Some(0),
        Transform {
            translation: Vec3::Y,
            rotation: Quat::from_rotation_z(-60f32.to_radians()),
            scale: Vec3::ONE,
        },
        None,
        None,
    ));
    // The skinned node's own transform does not move the mesh.
    scene.nodes.push(node(
        "tube",
        None,
        Transform::from_translation(Vec3::new(100.0, 0.0, 0.0)),
        Some(0),
        Some(0),
    ));
    scene
        .nodes
        .push(node("ground", None, Transform::IDENTITY, Some(1), None));
    scene.skins.push(SkinData {
        name: "arm".to_owned(),
        joints: vec![0, 1],
        inverse_bind: vec![Mat4::IDENTITY, Mat4::from_translation(-Vec3::Y)],
    });
    scene
}

#[test]
fn skinning() {
    use tessaly_render::{Camera, GpuScene, Lighting, SceneRenderer};

    run_image_test("skinning", |device| {
        let mut renderer = SceneRenderer::new(device, FORMAT).unwrap();
        let scene = GpuScene::upload(device, &skinned_tube_scene()).unwrap();
        assert_eq!((scene.instances.len(), scene.skinned.len()), (1, 1));
        // The bent tube's bounds reach to the right of the elbow.
        assert!(scene.bounds().max.x > 0.8, "{:?}", scene.bounds());
        let camera = Camera::look_at(
            Vec3::new(0.5, 2.0, 4.5),
            Vec3::new(0.4, 1.0, 0.0),
            45f32.to_radians(),
        );
        let mut stats = None;
        let pixels = render(device, |device, graph, target| {
            stats = Some(
                renderer
                    .add_to_graph(
                        device,
                        graph,
                        &scene,
                        &camera,
                        &Lighting::default(),
                        target,
                        WIDTH,
                        HEIGHT,
                    )
                    .unwrap(),
            );
        });
        let stats = stats.unwrap();
        assert_eq!((stats.instances, stats.visible_instances), (2, 2));
        scene.destroy(device);
        renderer.destroy(device);
        pixels
    });
}

/// A sphere squashed by a joint's non-uniform scale must be lit like the same
/// sphere squashed by its node's transform: skinned normals need the inverse
/// transpose too, not the joint matrix itself.
#[test]
fn skinned_normals_follow_non_uniform_scale() {
    use tessaly_assets::{MaterialData, NodeData, SceneData, SkinData, SkinWeights, shapes};
    use tessaly_math::{Mat4, Quat, Transform};
    use tessaly_render::{Camera, GpuScene, Lighting, SceneRenderer};

    let _guard = GPU.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let Some(mut device) = device() else { return };
    let errors_before = validation_error_count();
    // Squashed and turned, so that no axis of the scale lines up with the
    // light or the camera.
    let squash = Transform {
        translation: Vec3::new(0.0, 1.0, 0.0),
        rotation: Quat::from_rotation_y(0.6) * Quat::from_rotation_x(0.4),
        scale: Vec3::new(1.6, 0.5, 1.0),
    };
    let sphere = shapes::sphere(32, 64, 0);
    let scene_data = |skinned: bool| {
        let mut scene = SceneData::default();
        scene.materials.push(MaterialData {
            base_color: [0.8, 0.8, 0.8, 1.0],
            metallic: 0.0,
            roughness: 0.4,
            ..MaterialData::default()
        });
        let mut mesh = sphere.clone();
        if skinned {
            mesh.skin = vec![
                SkinWeights {
                    joints: [0, 0, 0, 0],
                    weights: [1.0, 0.0, 0.0, 0.0],
                };
                mesh.vertices.len()
            ];
        }
        scene.meshes.push(mesh);
        let node = |name: &str, transform, mesh, skin| NodeData {
            name: name.to_owned(),
            parent: None,
            transform,
            mesh,
            skin,
        };
        if skinned {
            scene.nodes.push(node("joint", squash, None, None));
            scene
                .nodes
                .push(node("sphere", Transform::IDENTITY, Some(0), Some(0)));
            scene.skins.push(SkinData {
                name: "squash".to_owned(),
                joints: vec![0],
                inverse_bind: vec![Mat4::IDENTITY],
            });
        } else {
            scene.nodes.push(node("sphere", squash, Some(0), None));
        }
        scene
    };
    let camera = Camera::look_at(
        Vec3::new(0.0, 1.5, 3.5),
        Vec3::new(0.0, 1.0, 0.0),
        45f32.to_radians(),
    );
    let mut renderer = SceneRenderer::new(&mut device, FORMAT).unwrap();
    let mut images = Vec::new();
    for skinned in [false, true] {
        let scene = GpuScene::upload(&mut device, &scene_data(skinned)).unwrap();
        assert_eq!(scene.skinned.len(), usize::from(skinned));
        images.push(render(&mut device, |device, graph, target| {
            renderer
                .add_to_graph(
                    device,
                    graph,
                    &scene,
                    &camera,
                    &Lighting::default(),
                    target,
                    WIDTH,
                    HEIGHT,
                )
                .unwrap();
        }));
        scene.destroy(&mut device);
    }
    renderer.destroy(&mut device);
    drop(device);
    assert_eq!(validation_error_count(), errors_before);
    let (rigid, skinned) = (&images[0], &images[1]);
    let (rigid, skinned) = (rigid.as_chunks::<4>().0, skinned.as_chunks::<4>().0);
    let differing = rigid
        .iter()
        .zip(skinned)
        .filter(|(a, b)| a.iter().zip(b.iter()).any(|(x, y)| x.abs_diff(*y) > 8))
        .count();
    let lit = rigid
        .iter()
        .filter(|p| p[0] > 100 && p[1] > 100 && p[2] > 100)
        .count();
    assert!(lit > 1000, "the sphere is not in view: {lit} lit pixels");
    // Rasterization of the two paths may differ along the silhouette.
    assert!(
        differing < 200,
        "{differing} pixels differ between the rigid and the skinned sphere"
    );
}

#[test]
fn models_pose_skinned_meshes() {
    use tessaly_anim::AnimationPlayer;
    use tessaly_assets::{AnimatedProperty, AnimationData, ChannelData, Interpolation};
    use tessaly_ecs::World;
    use tessaly_math::{Quat, Transform};
    use tessaly_render::{Model, Models};

    let _guard = GPU.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let Some(mut device) = device() else { return };
    let mut data = skinned_tube_scene();
    // Straightens the elbow over one second.
    data.animations.push(AnimationData {
        name: "straighten".to_owned(),
        duration: 1.0,
        channels: vec![ChannelData {
            node: 1,
            property: AnimatedProperty::Rotation,
            interpolation: Interpolation::Linear,
            times: vec![0.0, 1.0],
            values: vec![
                Quat::from_rotation_z(-60f32.to_radians()).to_array(),
                Quat::IDENTITY.to_array(),
            ],
        }],
    });
    let dir = std::env::temp_dir().join(format!("tessaly-skin-model-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("arm.tscene"), tessaly_assets::write_scene(&data)).unwrap();

    let mut world = World::new();
    world.spawn((Transform::IDENTITY, Model::new("arm.tscene")));
    world.spawn((
        Transform::from_translation(Vec3::X * 3.0),
        Model::new("arm.tscene"),
        AnimationPlayer {
            time: 1.0,
            looping: false,
            ..AnimationPlayer::new("straighten")
        },
    ));
    let mut models = Models::new(&dir);
    models.update(&mut device, &world);
    assert!(models.errors().is_empty(), "{:?}", models.errors());
    let scene = models.scenes()[0];
    assert_eq!((scene.instances.len(), scene.skinned.len()), (2, 2));
    // The still arm keeps its bent elbow; the animated one is straight, so
    // its elbow joint's skinning matrix is the identity.
    let elbow = |i: usize| scene.skinned[i].joints[1];
    assert!(!elbow(0).abs_diff_eq(tessaly_math::Mat4::IDENTITY, 1e-4));
    assert!(elbow(1).abs_diff_eq(tessaly_math::Mat4::IDENTITY, 1e-4));
    assert_eq!(scene.skinned[1].transform.w_axis.truncate(), Vec3::X * 3.0);
    models.destroy(&mut device);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn ui() {
    use tessaly_render::UiRenderer;
    use tessaly_ui::{Anchor, Color, Ui, UiInput};

    run_image_test("ui", |device| {
        let mut renderer = UiRenderer::new(device, FORMAT).unwrap();
        let mut ui = Ui::default();
        ui.style.text_size = 16.0;
        ui.style.margin = 8.0;
        let screen = [WIDTH as f32, HEIGHT as f32];
        let mut name = "Tessaly".to_owned();
        let mut build = |ui: &mut Ui, pointer: [f32; 2], down: bool| {
            ui.begin(
                screen,
                UiInput {
                    pointer: Some(pointer),
                    down,
                },
            );
            ui.area("hud", Anchor::TopStart, 120.0, Some(ui.style.panel), |ui| {
                ui.label("Health");
                ui.progress_bar(0.7, 8.0);
                ui.row(|ui| {
                    ui.button("a", "Go");
                    ui.button("b", "Stop");
                });
            });
            ui.area("note", Anchor::BottomCenter, 200.0, None, |ui| {
                ui.label("Bidi: abc \u{5d0}\u{5d1} 123");
            });
            ui.area("name", Anchor::TopEnd, 110.0, None, |ui| {
                ui.text_edit("name", &mut name);
            });
            ui.end().clone()
        };
        // Over the first button of the left panel.
        let hover = [30.0, 70.0];
        // The first frame places the areas; a click focuses the text field,
        // and the caret moves three characters back, before the "a".
        build(&mut ui, hover, false);
        build(&mut ui, [200.0, 20.0], true);
        for _ in 0..3 {
            ui.key(tessaly_ui::UiKey::Back);
        }
        let output = build(&mut ui, hover, false);
        assert!(output.indices.len() > 100);
        let pixels = render(device, |device, graph, target| {
            graph
                .add_pass("clear")
                .color(target, LoadOp::Clear([0.3, 0.4, 0.6, 1.0]), StoreOp::Store)
                .execute(|_, _| {});
            renderer
                .add_to_graph(
                    device,
                    graph,
                    target,
                    WIDTH,
                    HEIGHT,
                    &output,
                    ui.atlas_mut(),
                )
                .unwrap();
        });
        assert!(!ui.atlas().is_dirty());
        let _ = Color::WHITE;
        renderer.destroy(device);
        pixels
    });
}
