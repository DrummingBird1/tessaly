# 12. Profiling

A game that misses its frame rate needs answers to two questions: is the
CPU or the GPU too slow, and what in it is too slow? Tessaly measures both.
[docs/PROFILING.md](../PROFILING.md) has the details for engine
developers.

## GPU time per pass

The render graph wraps each pass in a debug label, and the device times
each label on the GPU. `Device::gpu_timings()` returns the timings of the
last finished frame: first the whole frame, then each pass, in milliseconds.
Reading them never waits for the GPU, because they come from a frame that
has already finished.

```rust no_run
use tessaly::gpu::{AnyDevice, Backend, DeviceOptions};
use tessaly::rhi::Device;

fn main() -> tessaly::Result<()> {
    let device = AnyDevice::new_headless(Backend::from_env(), &DeviceOptions::default())?;
    // ... draw some frames ...
    for timing in device.gpu_timings() {
        let indent = "  ".repeat(timing.depth as usize);
        println!("{indent}{}: {:.2} ms", timing.name, timing.milliseconds);
    }
    Ok(())
}
```

The engine's examples print them every 600 frames:

```text
frames drawn: 1200, validation errors: 0, 0.63 ms per frame, GPU: 0.38 ms (shadows 0.04, light culling 0.00, scene 0.33, tonemap 0.01)
```

Vulkan and Direct3D 12 report timings. Metal reports none yet.

## The CPU with Tracy

[Tracy](https://github.com/wolfpld/tracy) shows what every thread did
in each frame. Build with the `tracy` feature:

```sh
cargo run --release --features tessaly/tracy
```

Start the Tracy viewer (version 0.15) and connect to `127.0.0.1`. The game
listens on localhost only, and records only while a viewer is connected.
Without the feature, the hooks compile to nothing, so they can stay in a
shipped game.

Mark your own code with zones, and mark the end of each frame:

```rust
use tessaly::core::{profile_scope, profiling};

fn update_enemies() {
    // A zone named "enemies", from here to the end of the function.
    profile_scope!("enemies");
    // ...
}

fn main() {
    profiling::start();
    for _ in 0..3 {
        update_enemies();
        profiling::plot("enemies alive", 12.0);
        profiling::frame_mark();
    }
}
```

The engine already marks its render graph and each pass, and it plots the
GPU time of each pass. A frame in Tracy therefore shows the CPU's work next
to the GPU's times.

## What to look for

- **GPU time close to the frame time:** the GPU limits the frame. Look at
  which pass is slow. Many lights in one place slow the scene pass.
  Shadows cost more with a higher `shadows.resolution` and
  `shadows.max_distance`. Textures that are not compressed use more memory
  bandwidth, so cook your models (chapter 4).
- **GPU time well under the frame time:** the CPU limits the frame. Tracy
  shows where. Common causes are physics with many bodies, scripts that
  run out of fuel, and model files loaded in the middle of play. Load
  models before play starts by spawning their entities early.
- **Release builds.** Measure with `--release`. Debug builds are many
  times slower, and validation layers slow them further.
- **Vertical sync.** The frame rate is capped at the display's refresh
  rate, so "60 frames per second" can hide a lot of unused time. GPU
  timings and Tracy show the real cost.

Next: [upgrading](13-upgrading.md).
