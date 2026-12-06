# 4. Scenes and assets

A game's content comes from files: scenes that say which entities exist,
and models, sounds and scripts that the entities use. This chapter covers
scenes and models. Chapters 7 and 8 cover scripts and sounds.

A project keeps its files in one directory, and every component refers to
files by paths relative to it, with forward slashes:

```text
assets/
  models/robot.tscene
  scenes/island.scene.ron
  scripts/beacon.wasm
  sounds/chime.wav
```

## Scenes

A scene is a text file in [RON](https://github.com/ron-rs/ron) that lists
entities and their components. The editor (`apps/editor`) writes scenes,
and you can also edit them by hand or diff them in version control:

```ron
(
    entities: [
        (
            id: 1,
            components: {
                "tessaly::Model": (path: "models/crate.tscene"),
                "tessaly::Name": ("Crate"),
                "tessaly::Transform": (
                    translation: (0.0, 0.5, 0.0),
                    rotation: (0.0, 0.0, 0.0, 1.0),
                    scale: (1.0, 1.0, 1.0),
                ),
            },
        ),
    ],
)
```

Each entity has a *stable ID*, `id`, which stays the same across saves.
Entities refer to each other by these IDs, for example in
`"tessaly::Parent": 3`. Scripts use them too. Components are listed by
the name they were registered under. Entities and components are sorted,
so saving the same world twice gives the same text.

A `SceneRegistry` says which component types a scene may contain.
`tessaly::scene_registry()` knows every engine component:

| Name in the scene | Type |
|---|---|
| `tessaly::Transform`, `tessaly::Name`, `tessaly::Parent` | `math::Transform`, `ecs::Name`, `ecs::Parent` |
| `tessaly::Model` | `render::Model` |
| `tessaly::Camera`, `tessaly::Light` | `render::view::SceneCamera`, `render::view::SceneLight` (chapter 5) |
| `tessaly::RigidBody`, `tessaly::Collider`, `tessaly::Velocity` | the `physics` components |
| `tessaly::AudioSource`, `tessaly::AudioListener` | the `audio` components |
| `tessaly::AnimationPlayer` | `anim::AnimationPlayer` |
| `tessaly::Script` | `script::Script`, with the `script` feature |

Your game registers its own components. They need serde's `Serialize` and
`Deserialize`, so add `serde = { version = "1", features = ["derive"] }`
to your `Cargo.toml`:

```rust
use serde::{Deserialize, Serialize};
use tessaly::prelude::*;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
struct Health {
    current: u32,
    max: u32,
}

fn registry() -> tessaly::ecs::SceneRegistry {
    let mut registry = tessaly::scene_registry();
    // `register_default` also lets the editor add the component with its
    // `Default` value; `register` does not.
    registry.register_default::<Health>("game::Health");
    registry
}

fn main() -> tessaly::Result<()> {
    let registry = registry();

    let mut world = World::new();
    world.spawn((
        Name::new("Player"),
        Transform::IDENTITY,
        Health { current: 7, max: 10 },
    ));
    // `save_scene` gives a `StableId` to each saved entity that has none.
    let text = world.save_scene(&registry)?;
    assert!(text.contains("\"game::Health\""));

    let mut loaded = World::new();
    let entities = loaded.load_scene(&registry, &text)?;
    assert_eq!(
        loaded.get::<Health>(entities[0]),
        Some(&Health { current: 7, max: 10 })
    );
    Ok(())
}
```

`load_scene` adds the scene's entities to the world and returns them. A
component name that the registry does not know is an error, and so is
text that is not valid RON. The error gives the line and the column.
Load a scene from a file like this:

```rust no_run
use tessaly::prelude::*;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let text = std::fs::read_to_string("assets/scenes/island.scene.ron")?;
    let mut world = World::new();
    world.load_scene(&tessaly::scene_registry(), &text)?;
    tessaly::ecs::propagate_transforms(&mut world);
    Ok(())
}
```

From version 1.0, scenes written by a 1.x release load in every later 1.x
release (chapter 13).

A component that holds an `Entity` must translate it to and from stable
IDs. Implement `MapEntities` for it and register it with
`register_with_entities`.

## Editing scenes in the editor

`cargo run -p tessaly_editor -- <project directory>` opens the editor on a
project; `--open scenes/level.scene.ron` opens a scene in it. The
hierarchy, the inspector and the viewport edit the same world, and every
change can be undone with Ctrl+Z and redone with Ctrl+Y.

- **Selecting.** Click an entity in the hierarchy or the viewport. Ctrl+click
  adds or removes one entity, Shift+click adds one, and dragging with the
  left button over empty space in the viewport selects every entity whose
  middle is in the box. Ctrl+A selects everything. The inspector shows the
  entity picked last.
- **Moving, turning and scaling.** The selection gets handles in the
  viewport. W, E and R (or the buttons over the viewport) switch between
  moving, rotating and scaling. Drag an arrow to move along one axis, a
  square to move in a plane, or the dot to move parallel to the screen; drag
  a ring to turn around its axis, or the outer ring to turn around the view
  direction; drag a box to scale along one axis, or the middle box to scale
  evenly. Several entities move, turn and scale around their common middle,
  and a child moves with a selected parent.
- **Axes and snapping.** X switches the handles between the world's axes
  and the selected entity's own; scaling always uses the entity's own axes.
  Hold Ctrl while dragging, or turn on Snap, to snap to 0.25 units, 15° or
  steps of 0.1 in scale. Esc cancels a drag.
- **Duplicating and deleting.** Ctrl+D and Delete act on the whole
  selection, with the children of each selected entity.

Each drag, duplicate or delete is one undo step, however many entities it
touches.

## Models

`Model::new("models/robot.tscene")` on an entity draws a model file at the
entity's place. `render::Models` loads each file once, the first time an
entity uses it, and draws every entity that uses it (chapter 2 shows the
calls). It reads two kinds of files:

- **glTF 2.0** (`.gltf` or `.glb`), the format that Blender, Maya and most
  other tools export. The engine imports it when it loads, and compresses
  its textures on the GPU each time. That is convenient while you work, but
  slow for a large scene.
- **Cooked scenes** (`.tscene`), Tessaly's own binary format. They load
  quickly, because everything is ready for the GPU: meshes with tangents,
  textures with all their mip levels in the GPU's compressed format,
  materials, the node hierarchy, animations and skins.

Ship cooked scenes. `tessaly_cook` turns a glTF file into one:

```sh
cargo run --release -p tessaly_cook -- robot.gltf assets/models/robot.tscene
cargo run --release -p tessaly_cook -- robot.gltf assets/models/robot.tscene --target mobile
```

`--target desktop`, the default, compresses textures to the BC formats that
desktop GPUs read. `--target mobile` compresses them to ASTC 4x4 for phones
and tablets. Both run on the GPU and need a Vulkan 1.3 device. Any desktop
GPU can encode ASTC, even one that cannot sample it. `--target none` keeps
textures uncompressed and needs no GPU. A game that ships on desktop and on
mobile cooks its models twice, once for each target.

A model that fails to load is not drawn. `Models::errors()` lists the
failures with their reasons, so a game can show them during development.
`Models::reload(device, path)` loads a file again after it changed.

Cooked files carry a format version (`tessaly::assets::FORMAT_VERSION`).
When a new release changes the format, the engine refuses older files with
`Error::CookedVersion`, which names both versions. It never misreads them.
Cook the files again with the new `tessaly_cook`.

## Assets in code

`tessaly::assets` holds the data behind the files. `SceneData` has meshes,
materials, textures, nodes, animations and skins. You can import, build and
cook it in code, for example in a build script or a level generator:

```rust
use tessaly::assets::{MaterialData, SceneData, read_scene, shapes, write_scene};

fn main() -> tessaly::Result<()> {
    // A red sphere, built in code instead of imported.
    let scene = SceneData {
        meshes: vec![shapes::sphere(16, 32, 0)],
        materials: vec![MaterialData {
            base_color: [0.8, 0.1, 0.1, 1.0],
            roughness: 0.4,
            ..MaterialData::default()
        }],
        ..SceneData::default()
    };
    // `write_scene` gives the bytes of a `.tscene` file.
    let bytes = write_scene(&scene);
    assert_eq!(read_scene(&bytes)?, scene);
    Ok(())
}
```

`import_gltf(path)` reads a glTF file into a `SceneData`. `shapes` builds
spheres, boxes, planes and cylinders.

Next: [rendering and materials](05-rendering.md).
