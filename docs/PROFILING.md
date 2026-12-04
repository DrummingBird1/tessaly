# Profiling

Tessaly measures two things: how long the GPU spends on each render-graph
pass, and, optionally, what the CPU does each frame, using the
[Tracy](https://github.com/wolfpld/tracy) profiler.

## GPU pass timings

Every Vulkan frame writes timestamp queries at the start and end of the frame
and of every debug label. The render graph opens a debug label for each
pass. The results are read when the frame slot is reused, after the GPU has
finished with it, so reading them never waits for the GPU.
`Device::gpu_timings()` returns the timings of the most recent finished
frame: the frame first, then its passes in order, each with its nesting
depth.

The examples log them every 600 frames:

```text
frames drawn: 1200, validation errors: 0, 0.63 ms per frame, GPU: 0.38 ms (shadows 0.04, light culling 0.00, scene 0.33, tonemap 0.01)
```

Devices without timestamp support on their graphics queue return no timings.

## Tracy

Build with the `tracy` feature of `tessaly_render` (or of `tessaly_core`, for
other crates):

```sh
cargo run --release -p tessaly_render --features tracy --example atrium
```

Then start the Tracy viewer (version 0.15, the protocol of `tracy-client` 0.19.1)
and connect to `127.0.0.1`. The client listens on localhost only and
records only while a viewer is connected. Without the feature, every hook
compiles to nothing.

What you see:

- One Tracy frame per rendered frame.
- CPU zones for the render graph and each pass it records.
- Plots of the GPU time of the frame and of each pass, in milliseconds.

Without the viewer's window, `tracy-capture` from the same release records
a trace to a file, and `tracy-csvexport` turns it into statistics:

```sh
cargo run --release -p tessaly_render --features tracy --example atrium &
tracy-capture -a 127.0.0.1 -o atrium.tracy -s 5
tracy-csvexport atrium.tracy          # time per zone
tracy-csvexport -F atrium.tracy       # frame times
tracy-csvexport -u -p atrium.tracy    # every zone and plot value
```

Add your own zones with `tessaly_core::profile_scope!("name")`. The zone ends
at the end of the enclosing block.
