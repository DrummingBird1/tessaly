# 5. Rendering and materials

`tessaly::render` draws 3D scenes on Vulkan, Direct3D 12 and Metal through
one interface, the RHI (`tessaly::rhi`). A game normally uses three of its
parts:

- `AnyDevice` (in `tessaly::gpu`), the GPU device of whichever graphics API
  the platform has;
- `Models`, which loads the model files of `Model` components and places
  them where their entities are;
- `SceneRenderer`, which draws them with physically based shading.

Chapter 2 puts them together. This chapter explains what they draw and how
to change it.

## What the scene renderer does

Each frame, `SceneRenderer::add_scenes_to_graph` adds these passes to the
frame's render graph:

1. **Skinning** of animated characters on the GPU (chapter 9).
2. **Culling.** Instances outside the camera's view are skipped.
3. **Shadows.** The sun casts cascaded shadow maps: four shadow maps, from
   near the camera to far away.
4. **Light culling.** Point and spot lights are sorted into clusters, small
   boxes of the view (Clustered Forward+). Each pixel then shades only the
   lights near it.
5. **The scene pass.** Every visible mesh is drawn with the glTF
   metallic-roughness material model into a 16-bit floating-point target.
6. **Tone mapping**, into the window's backbuffer or any other target.

It returns `RenderStats`: how many instances and lights the frame had, how
many instances were visible, and how many draw calls it made.

## The camera

```rust
use tessaly::prelude::*;
use tessaly::render::Camera;

fn main() {
    // At (0, 2, 8), looking at the origin, with a field of view of 60°
    // across the shorter side of the window.
    let mut camera = Camera::look_at(Vec3::new(0.0, 2.0, 8.0), Vec3::ZERO, 60f32.to_radians());
    // Near and far planes: 0.05 and 500 by default.
    camera.far = 2000.0;
    let projection = camera.projection(16.0 / 9.0);
    assert!(projection.is_finite());
}
```

The field of view spans the shorter side of the window. A window in
portrait orientation, such as a phone held upright, therefore shows as much
as one in landscape. `FpsCamera` is a ready-made first-person controller,
which the examples use to walk through scenes: feed it a `CameraInput` each
frame and draw with `fps_camera.camera()`.

Tessaly's coordinates are right-handed, with +Y up and -Z forward. A
camera at the origin with no rotation looks along -Z.

## Light

`Lighting` describes the frame's light:

```rust
use tessaly::prelude::*;
use tessaly::render::{Lighting, Light};

fn main() {
    let lighting = Lighting {
        // Towards the sun, low in the west: an evening light.
        sun_direction: Vec3::new(-0.8, 0.3, 0.2),
        sun_radiance: Vec3::new(3.4, 2.0, 1.1),
        // Ambient light from the sky above and the ground below.
        sky: Vec3::new(0.26, 0.24, 0.38),
        ground: Vec3::new(0.09, 0.07, 0.07),
        exposure: 1.0,
        lights: vec![
            // A warm lamp: position, color, intensity and range.
            Light::point(Vec3::new(0.0, 2.0, 0.0), Vec3::new(1.0, 0.7, 0.4), 12.0, 10.0),
            // A spot light pointing down, with a soft edge.
            Light::spot(
                Vec3::new(4.0, 5.0, 0.0),
                Vec3::NEG_Y,
                Vec3::ONE,
                40.0,
                12.0,
                15f32.to_radians(),
                25f32.to_radians(),
            ),
        ],
    };
    assert_eq!(lighting.lights.len(), 2);
}
```

Colors are linear, not sRGB. `Lighting::default()` is a neutral daylight.
A frame can have up to 1024 point and spot lights (`render::lights::MAX_LIGHTS`),
and one cluster shades at most 63 of them. Light intensity follows glTF's
`KHR_lights_punctual`: it falls off with the square of the distance and
ends at `range`.

The sun's shadows are set on the renderer, between frames:

```rust no_run
use tessaly::gpu::{AnyDevice, Backend, DeviceOptions};
use tessaly::render::SceneRenderer;
use tessaly::rhi::Format;

fn main() -> tessaly::Result<()> {
    let mut device = AnyDevice::new_headless(Backend::Auto, &DeviceOptions::default())?;
    let mut renderer = SceneRenderer::new(&mut device, Format::Rgba8Srgb)?;
    // Sharper shadows that reach farther, at a cost in GPU time.
    renderer.shadows.resolution = 2048;
    renderer.shadows.max_distance = 120.0;
    // Or none at all.
    renderer.shadows.enabled = false;
    renderer.destroy(&mut device);
    Ok(())
}
```

## Cameras and lights in scenes

A scene made in the editor keeps its camera and its lights on entities:
`SceneCamera` and `SceneLight` from `render::view`, saved as
`tessaly::Camera` and `tessaly::Light`. They look along the entity's −Z
axis. `scene_camera` and `scene_lighting` turn them into the `Camera` and
the `Lighting` of a frame:

```rust
use tessaly::prelude::*;
use tessaly::render::view::{SceneCamera, SceneLight, scene_camera, scene_lighting};

fn main() {
    let mut world = World::new();
    world.spawn((
        Transform::from_translation(Vec3::new(0.0, 2.0, 8.0)),
        SceneCamera::new(60.0),
    ));
    // A sun that shines straight down, and a warm lamp.
    world.spawn((
        Transform::from_rotation(Quat::from_rotation_x(-std::f32::consts::FRAC_PI_2)),
        SceneLight::sun(Vec3::ONE, 3.0),
    ));
    world.spawn((
        Transform::from_translation(Vec3::new(0.0, 2.0, 0.0)),
        SceneLight::point(Vec3::new(1.0, 0.7, 0.4), 12.0, 10.0),
    ));
    tessaly::ecs::propagate_transforms(&mut world);

    let camera = scene_camera(&world).expect("the scene has a camera");
    let lighting = scene_lighting(&world);
    assert_eq!(camera.position, Vec3::new(0.0, 2.0, 8.0));
    assert!(lighting.sun_direction.y > 0.99);
    assert_eq!(lighting.lights.len(), 1);
}
```

The first camera, by stable ID, is used, and the first sun; without a sun
the default daylight stays. `play::ScenePlayer` (chapter 11) draws with
them.

## Materials

Materials come from the model files and follow glTF's metallic-roughness
model. The `MaterialData` of `tessaly::assets` has:

- a base color and its texture (sRGB);
- metalness and roughness, and their texture (blue and green channels);
- a normal map, with a scale;
- an ambient occlusion map, with a strength;
- an emitted color and its texture, for things that glow;
- an alpha mode: `Opaque`, `Mask(cutoff)` for foliage and fences, or
  `Blend`, and whether back faces are drawn.

Set them in Blender (Principled BSDF) or any other tool that exports glTF,
and they come through `tessaly_cook` unchanged. `Blend` materials are drawn
as opaque for now, and the renderer logs a warning. Transparency sorted by
depth comes in a later release.

## Drawing into a texture

`AnyDevice::new_headless` opens a device without a window. The scene
renderer draws into any texture: a screenshot, a mirror, a minimap.
`read_texture` copies a texture back to memory:

```rust no_run
use tessaly::gpu::{AnyDevice, Backend, DeviceOptions};
use tessaly::render::{Camera, Lighting, RenderGraph, SceneRenderer, TransientTextures};
use tessaly::rhi::{Access, Device, Format, TextureDesc, TextureUsage};

fn main() -> tessaly::Result<()> {
    let (width, height) = (1280, 720);
    let mut device = AnyDevice::new_headless(Backend::from_env(), &DeviceOptions::default())?;
    let target = device.create_texture(
        &TextureDesc::new_2d(
            width,
            height,
            Format::Rgba8Srgb,
            TextureUsage::COLOR_ATTACHMENT | TextureUsage::TRANSFER_SRC,
        ),
        "screenshot",
    )?;
    let mut renderer = SceneRenderer::new(&mut device, Format::Rgba8Srgb)?;
    let mut transients = TransientTextures::new();

    // A headless device always has a frame to record into.
    device.begin_frame()?;
    let mut graph = RenderGraph::new();
    let output = graph.import_texture("screenshot", target, Access::Undefined, Some(Access::TransferSrc));
    let camera = Camera::look_at([0.0, 2.0, 8.0].into(), [0.0; 3].into(), 1.0);
    // No scenes: the frame shows only the ambient sky.
    renderer.add_scenes_to_graph(
        &mut device,
        &mut graph,
        &[],
        &camera,
        &Lighting::default(),
        output,
        width,
        height,
    )?;
    graph.execute(&mut device, &mut transients)?;
    device.end_frame()?;
    device.wait_idle()?;

    let pixels = device.read_texture(target, Access::TransferSrc)?;
    assert_eq!(pixels.len(), (width * height * 4) as usize);

    renderer.destroy(&mut device);
    transients.clear(&mut device);
    device.destroy_texture(target);
    Ok(())
}
```

Beacons saves its screenshots this way (`--screenshot`), and so do the
engine's image tests.

## Your own passes

The scene renderer is built on the render graph, which games can use too.
A pass declares the textures it reads and writes. The graph orders the
passes, creates the textures that live only during the frame, and puts the
barriers between them:

```rust no_run
use tessaly::render::{RenderGraph, TextureId};
use tessaly::rhi::{CommandList, LoadOp, Pipeline, StoreOp};

/// Draws a full-screen triangle over `target`, keeping what was there.
fn overlay(graph: &mut RenderGraph<'_>, target: TextureId, pipeline: Pipeline) {
    graph
        .add_pass("overlay")
        .color(target, LoadOp::Load, StoreOp::Store)
        .execute(move |cmd, _| {
            cmd.bind_pipeline(pipeline);
            cmd.draw(0..3, 0..1);
        });
}
```

Shaders are written in [Slang](https://shader-slang.org).
`tessaly_shader` compiles each one to SPIR-V for Vulkan, DXIL for
Direct3D 12 and Metal source, and `render::include_shader!` embeds the
results in the game. Every resource is reached through bindless arrays
(`shaders/bindless.slang` in `tessaly_render`). The examples `triangle` and
`textured_mesh` in `crates/tessaly_render/examples` are the smallest
complete programs that do this.

The pass API (`add_pass`, `PassBuilder` and `PassContext`) is **unstable**:
it may change in a minor release (chapter 13). The scene renderer, `Models`
and the types above are stable.

## Hot reload

The `viewer` example, built with the `hot-reload` feature of
`tessaly_render`, reloads models when their files change and compiles
shaders again when their sources change:

```sh
cargo run -p tessaly_render --features hot-reload --example viewer -- scene.gltf --watch
```

In a game, `Models::reload(device, path)` loads one file again, and
`SceneRenderer::reload_shader` replaces one of its shaders with new
SPIR-V. Shader hot reload works on Vulkan only.

Next: [physics](06-physics.md).
