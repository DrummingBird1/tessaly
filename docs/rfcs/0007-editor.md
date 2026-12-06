# RFC 0007: The editor alpha

- **Status:** Draft
- **Author(s):** Tessaly contributors
- **Pull request:** the M4 pull requests that add the editor

## Summary

Build `apps/editor` as [ADR 0008](../adr/0008-early-editor-egui.md) decides:
egui on top of the engine, in one process. It has a 3D viewport, a scene
hierarchy, an inspector, an asset browser, undo and redo, and
play-in-editor. Three pieces of engine work make it possible and are useful
on their own:

1. `EguiRenderer` in `tessaly_render` (feature `egui`) draws egui with the
   render graph.
2. `tessaly_ecs::reflect` gives every component registered for scenes a
   generic value form, which the inspector edits and undo stores.
3. A `Name` component and a `Model` component let a saved scene refer to
   meshes by asset path.

## Motivation

The engine has a world model (M3) but no way to build a world except in
code. An editor is how artists and designers adopt an engine, and building
it now shapes the engine's interfaces while they can still change.

## Design

### Drawing egui

`EguiRenderer::new(device, format)` creates one pipeline (`egui.slang`).
Each frame the application runs egui and then:

- `update_textures(device, &mut delta)` creates or patches egui's textures.
  Every change makes a new texture and destroys the old one through deferred
  destruction, so frames in flight never see a texture change under them.
  egui changes its textures rarely (the font atlas grows), so the simple
  approach costs little.
- `add_to_graph(device, graph, target, width, height, pixels_per_point,
  primitives, user_textures)` adds a pass that draws the meshes over
  `target`. Vertices and indices go to host-visible buffers in a ring of
  `frames_in_flight + 1` slots. Each mesh's clip rectangle becomes a
  scissor rectangle, through a new `CommandList::set_scissor`.
- `user_textures` maps `egui::TextureId::User(n)` to graph textures. The
  editor renders its 3D viewport into a graph texture and shows it as an
  ordinary egui image, so the viewport is a panel like the others.
- `free_textures(device, &mut delta)` after drawing.

egui blends in gamma space with premultiplied alpha. The shader combines
colors in gamma space and converts the result to linear when the target is
an sRGB format, as egui's own renderers do. Textures that sample as linear
(renders, sRGB images) are converted to gamma first.

Input stays out of the engine: the editor uses `egui-winit`, which supports
the winit version the engine already uses.

### Reflection through serde

The inspector needs to show and edit components it does not know. Rather
than a new reflection trait and derive macro, the editor reuses what scenes
already require: every component in a `SceneRegistry` is `Serialize +
DeserializeOwned`.

`tessaly_ecs::reflect::Value` is a tree that serde can write any component
into and read back from: booleans, numbers, strings, sequences, maps,
structs with field names, and enum variants with their names. Unlike
`ron::Value` or JSON values, it keeps struct and variant names, so an enum
such as `Collider::Sphere { radius }` round-trips and the inspector can
offer the other variants.

`SceneRegistry` gains:

- `components_of(world, entity)`: the registered names an entity has.
- `get_value(world, entity, name) -> Option<Value>`.
- `set_value(world, entity, name, &Value) -> Result<(), ReflectError>`,
  which replaces the component, as loading a scene does.
- `remove(world, entity, name)`.
- `register_default::<T>()` for components the inspector may add.

The inspector draws a `Value` with egui widgets (drag values for numbers,
check boxes, text fields, combo boxes for enum variants, collapsible
sections for structs and sequences) and writes the edited value back.
Components that refer to entities keep using `MapEntities`; the inspector
shows such references as stable IDs.

### Names and models

- `Name(String)` in `tessaly_ecs`, registered as `tessaly::Name`, labels
  entities in the hierarchy.
- `Model { path: String }` in `tessaly_render`, registered as
  `tessaly::Model`, draws every mesh of a glTF or `.tscene` file at the
  entity's `GlobalTransform`. The editor keeps one `GpuScene` per path and
  builds the frame's instances from the entities. Saved scenes therefore
  hold asset paths, not mesh data.

### The editor

`cargo run -p tessaly_editor -- [project directory]` opens a window with:

- **Viewport:** the world rendered with `SceneRenderer`, an orbit and fly
  camera while the pointer is over it, and picking by clicking (a ray
  against each model's bounds). Moving the selection uses drag values in
  the inspector for now; gizmos come later.
- **Hierarchy:** the entities as a tree of `Parent` and `Children`, with
  names. Select, create, delete, and drag to reparent.
- **Inspector:** the selected entity's components through reflection; add
  and remove components.
- **Asset browser:** the project directory's files. Dropping a glTF or
  `.tscene` file into the world creates an entity with a `Model`.
- **Undo and redo:** every change is a command that knows how to apply and
  revert itself, stored with values and stable IDs, never `Entity`
  handles, so a command still applies after its entity was deleted and
  restored. Typing into a field merges into one command per edit.
- **Play-in-editor:** Play saves the world to a scene in memory and runs the
  game systems (physics, transform propagation) each frame; Stop loads the
  saved scene back. Edits made while playing are discarded, as in other
  engines.
- **Files:** New, Open and Save of `.scene.ron` files in the project.

The editor is an application, not a library: its code lives in
`apps/editor` and depends on the engine crates. Reusable parts move into
the engine when a second user appears.

### Delivery

1. The egui renderer, `set_scissor` and this RFC.
2. Reflection, `Name`, and the registry methods.
3. The editor: viewport, hierarchy, inspector, undo, files.
4. `Model`, the asset browser and play-in-editor.

## Performance and safety

- Nothing changes for applications that leave the `egui` feature off.
- The egui pass costs one draw per egui mesh; the editor's interface has a
  few hundred meshes at most.
- Reflection goes through serde and allocates; it runs only for the
  selected entity in the editor, never in a game's frame.
- The only new `unsafe` code is the byte view of vertex data, as in the
  existing passes.

## Alternatives

- **A `Reflect` trait with a derive macro** (as `bevy_reflect`): field
  access without serialization and a richer type registry. It is a large
  system to design and every component would need a second derive. Serde
  is already required for scenes; reflection can grow its own trait later
  if the inspector needs more than values.
- **egui-wgpu or egui-ash:** both bring their own GPU abstraction or
  descriptor management next to the engine's. A pass of about four hundred
  lines in the engine's own graph is simpler and shares bindless textures.
- **Editing the RON text of a component:** no code for widgets, but a poor
  editing experience and no structure for undo.

## Migration

None. `CommandList` gains `set_scissor`, which only backends implement.

## Unresolved questions

- Gizmos for moving, rotating and scaling in the viewport. (Resolved after
  M5: the editor draws them with egui's painter over the viewport, and
  changes the selection through the same undo history; see the
  development log.)
- How games add their own systems to play-in-editor: probably a plugin
  interface, together with scripting in M5.
- Asset IDs that survive moving a file, with the asset server that hot-reload
  (RFC 0006) left open.
