# RFC 0006: Hot-reload for assets and shaders

- **Status:** Draft
- **Author(s):** Tessaly contributors
- **Pull request:** the M3 pull request that adds hot-reload

## Summary

Let a running application see edits to its shaders and scenes without a
restart. A file watcher in `tessaly_core`, a shader reloader in
`tessaly_shader` and a way to swap the scene renderer's pipelines are the
pieces; the `viewer` example puts them together. All of it is behind a
`hot-reload` feature that shipped games leave off.

## Motivation

Iterating on a shader or a scene by restarting takes seconds per change and
loses the camera and the state of the world. Mainstream engines reload both
in place, and the editor (M4) builds on it.

## Design

### Watching files

`tessaly_core::watch::FileWatcher` (feature `hot-reload`) wraps the `notify`
crate. `watch(path)` adds a file or directory, recursively, and `changed()`,
called once per frame, returns the files that were created or written. A
file is reported once its changes have been quiet for a debounce time
(100 ms by default), so an editor that saves in several steps causes one
reload, not three. Polling keeps the watcher free of callbacks into engine
code: the caller decides when to reload, typically between frames.

### Shaders

`tessaly_shader::ShaderReloader` (feature `hot-reload`) watches a shader
directory laid out like `crates/tessaly_render/shaders`. `poll()` returns
the shaders to swap in, each with its name (the file stem) and either the
new SPIR-V or the compiler's errors. A changed file with entry points is
recompiled on its own; a changed shared module recompiles every file with
entry points, since any of them may import it. That is coarse but always
correct, and with a handful of shaders it takes about a second. The
checked-in SPIR-V is not touched: `tessaly-shaderc build` remains the step
before a commit, and the manifest test still catches a forgotten one.

`SceneRenderer` keeps the SPIR-V it was built from in a public
`SceneShaders` value (`SceneShaders::embedded()` is the default) and builds
its six pipelines together. `reload_shader(device, name, spirv)` builds a
complete new set from the changed shaders and swaps it in only if every
pipeline was created; otherwise the renderer keeps what it had. The old
pipelines are destroyed through the device's deferred destruction, so
frames still in flight are unaffected. `SceneRenderer::with_shaders` starts
a renderer from shaders other than the built-in ones.

### Scenes

Reloading a scene is replacing its `GpuScene`: load the new `SceneData`,
upload it, and destroy the old one, again deferred. The `viewer` example
watches the scene's directory, so edits to a glTF file or its buffers and
textures reload it, and loads cooked `.tscene` files as they are. A scene
that fails to load or upload leaves the old one on screen and logs why.

### The viewer

`cargo run -p tessaly_render --features hot-reload --example viewer -- scene.gltf --watch`
shows a glTF or `.tscene` file with an FPS camera placed to see the whole
scene, reloads it when it changes, and recompiles the renderer's shaders
when their sources change. Without `--watch`, or without the feature, it is
a plain viewer.

## Performance and safety

- Without the feature nothing changes: no watcher thread, no extra crates.
- With it, `notify` runs one watcher thread per `FileWatcher`; polling is a
  channel read per frame.
- Recompiling runs `slangc` on the calling thread and stalls that frame for
  the compile time. Moving it to a job is possible later; for a development
  tool, a visible stall that ends with the new shader is acceptable.
- No `unsafe` code.

## Alternatives

- **Reloading through an asset server with handles** (as `bevy_asset`):
  everything that holds a handle sees the new asset. It is the right end
  state, together with the editor's asset browser, but it is a large design
  of its own (asset IDs, dependency tracking, async loading). This RFC adds
  the pieces such a server would use.
- **Recompiling only the shaders that include a changed module**, using the
  dependency lists `slangc` already writes: faster with many shaders. Easy
  to add when the shader count grows.
- **Callbacks from the watcher thread:** immediate, but engine state would
  have to be shared with that thread. Polling once per frame is simpler and
  the delay is one frame.

## Migration

None. `SceneRenderer::new` keeps working; examples that take no arguments
now reject unknown ones explicitly through `Example::ARGUMENTS`.

## Unresolved questions

- The asset server and handles mentioned above, with the editor in M4.
- Hot-reload on Android, where files live inside the APK: probably through
  a development file server on the host.
