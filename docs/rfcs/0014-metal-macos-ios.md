# RFC 0014: The Metal backend, macOS and iOS

- **Status:** Accepted (2026-12-04)
- **Author(s):** Tessaly contributors
- **Pull request:** [#40](https://github.com/solvaris-studio/tessaly/pull/40)

## Summary

Add `tessaly_rhi_metal`, an implementation of the RHI on Metal 3, and run
the engine on macOS and iOS: the examples and the editor on macOS, and the
examples app and the demo game on iOS. It reuses the multi-target shaders
and `AnyDevice` of RFC 0013. On iOS, scripts run in wasmtime's interpreter,
because iOS does not let applications generate machine code.

## Motivation

ADR 0003 lists macOS and iOS among the five 1.0 platforms, and ADR 0004
gives them a Metal backend. Today the engine builds and passes its CPU
tests on macOS in CI, but nothing draws: Apple platforms have no Vulkan
driver of their own, and MoltenVK lacks parts of Vulkan 1.3 the backend
needs. Without this work, 1.0 would ship without two of its five platforms.

## Design

### Requirements

- Metal 3: Apple silicon Macs, Intel Macs whose AMD or Intel GPU supports
  Metal 3, and iPhones and iPads with an A13 chip or newer.
- macOS 13 and iOS 16 or newer.
- Argument buffers tier 2, for bindless resources.

### Crate

`crates/tessaly_rhi_metal` builds on every target and is empty outside
Apple platforms. It uses the `objc2-metal`, `objc2-quartz-core` and
`objc2-foundation` crates (MIT, Apache-2.0 or Zlib), which replace the
older `metal` crate. Its surface mirrors the other backends:
`MetalDevice::new(window, width, height, &ContextDesc)` and
`new_headless`.

### Mapping the RHI

| RHI | Metal |
|---|---|
| Bindless arrays | Three argument buffers, for textures, samplers and buffers, written with `gpuResourceID` and `gpuAddress`. Every resource lives in an `MTLHeap`, and each encoder makes the heaps resident with `useHeap`. |
| Push constants | `setBytes` at the buffer index the Slang reflection assigns to them. |
| `Access` and barriers | Heap resources are untracked. A barrier inside a compute or render encoder becomes a memory barrier between the given stages; across encoders the backend uses `MTLFence`s. Layout changes do not exist in Metal and are ignored. |
| `begin_rendering` | A render command encoder; commands outside rendering go to a compute or blit encoder opened on demand. |
| Vertex buffers | Buffer slots from 16 up, so they do not collide with the argument buffers. |
| Frames in flight | A `MTLSharedEvent` with increasing values. |
| GPU timings | Counter sample buffers with stage boundary timestamps; on GPUs without them, timings are empty, as the RHI allows. |
| Window | A `CAMetalLayer` from the window's `raw-window-handle`. |

Metal's clip space is y-up with depth from 0 to 1, as the RHI's.

### Shaders

`slangc -target metal` writes Metal Shading Language source, checked in
next to the SPIR-V and DXIL. The device compiles it with
`newLibraryWithSource` when a pipeline is created, so the engine builds
without Xcode's Metal compiler. A later step can ship precompiled
`.metallib` files and binary archives, which load faster. How Slang lays
out the unbounded arrays of `bindless.slang` for Metal is the first thing
to settle; if it cannot express them, `bindless.slang` gets a Metal branch.

### Textures

Apple GPUs read ASTC, and Apple silicon Macs read BC as well; the device
reports both, and `tessaly_cook` keeps choosing by target (`mobile` for
iOS, `desktop` for macOS).

### macOS

The examples and the editor run through winit, as on Windows and Linux.
`AnyDevice` with `Backend::Auto` picks Metal on Apple platforms. The Vulkan
backend keeps building on macOS, for anyone who installs MoltenVK.

### iOS

- The examples app (`android_app` today) becomes one mobile example for
  Android and iOS, with the same lifecycle handling: the surface goes away
  when the app goes to the background and is recreated when it returns.
- A small script, `tools/ios/bundle.sh`, wraps the binary into an `.app`
  with an `Info.plist`. It runs on macOS with Xcode's command-line tools
  and needs no other tools. It builds for the simulator and, with the
  developer's own signing identity, for devices.
- Touch input arrives as winit touch events; the UI crate already takes
  pointer input.
- Audio uses cpal's Core Audio backend; the app sets an `AVAudioSession`
  category so sound follows the silent switch, as games are expected to.
- Jolt is C++ and builds with the iOS SDK's compiler through the `cc`
  crate, as it does for Android.
- iOS forbids writing machine code at run time, so wasmtime's Cranelift
  compiler cannot run there. On iOS `tessaly_script` uses Pulley,
  wasmtime's portable interpreter. Scripts run several times slower than
  compiled ones, which is acceptable for game logic.

### Testing

Nothing Apple can be checked on the development machine, which runs
Windows. CI does it:

1. Build and lint for `aarch64-apple-darwin`, `aarch64-apple-ios` and
   `aarch64-apple-ios-sim`.
2. Compile the checked-in MSL with Xcode's `metal` compiler, which checks
   the shaders even without a GPU.
3. On the macOS runner, report which Metal device exists. GitHub's macOS
   runners are virtual machines, and whether their paravirtual GPU
   supports Metal 3 and argument buffers tier 2 is not documented. If it
   does, the image tests run on it, and the examples run in the iOS
   simulator; if not, the backend is verified by compiling and by tests
   that need no GPU, and the RFC's last step says so.

No step installs anything on a real phone. Running on an iPhone needs the
project lead's Apple developer account and is left to them.

## Performance and safety

Calls to Metal go through `objc2`, whose generated bindings are mostly
`unsafe`; each block gets a `// SAFETY:` comment. Untracked heap resources
put synchronization in the backend's hands, as in Vulkan, so the barrier
mapping is where bugs would hide; the image tests with Metal's API
validation (`MTL_DEBUG_LAYER=1`) are the check. Compiling MSL at pipeline
creation costs tens of milliseconds per pipeline on the first run.

## Alternatives

- **MoltenVK**: no new backend, but it lacks parts of Vulkan 1.3 the
  backend needs, adds a translation layer, and is the reason ADR 0004 asks
  for Metal.
- **The `metal` crate**: simpler to use, but no longer maintained in
  favour of `objc2-metal`.
- **Tracked resources** without heaps: Metal synchronizes for us, but
  `useResource` per resource per encoder costs time with thousands of
  bindless textures.
- **Precompiling scripts for iOS**: still needs executable memory that iOS
  does not grant to applications.

## Migration

None for existing code. The `android_app` example is renamed to
`mobile_app`; its command lines in CONTRIBUTING.md change.

## Unresolved questions

- What GitHub's macOS runners can run, settled by the first CI step.
- Whether Slang can express the bindless arrays for Metal unchanged.
- Shipping precompiled shader libraries and binary archives.
- App Store packaging, icons and signing, which belong to games, not the
  engine.

## Decision

Accepted by the project lead on 2026-12-04. The lead waived the 7-day
comment period for the M6 RFCs so that the milestone's work can start at
once; the RFC process otherwise applies unchanged. Questions left open
above are settled in the pull requests that implement this RFC and
recorded in the development log.
