//! Entities that show a model file, for worlds built in the editor.
//!
//! An entity with a [`Model`] component draws every mesh of a glTF or
//! cooked `.tscene` file, placed by the entity's `GlobalTransform` (or its
//! `Transform` if it has no `GlobalTransform`). [`Models`] loads each file
//! once and turns the world's model entities into instances every frame;
//! [`SceneRenderer::add_scenes_to_graph`](crate::SceneRenderer::add_scenes_to_graph)
//! then draws them.
//!
//! An entity that also has an [`AnimationPlayer`] is drawn in the pose of
//! its player's animation, sampled from the model file's animations.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use tessaly_anim::{AnimationPlayer, node_matrices, pose, skin_matrices};
use tessaly_assets::{AnimationData, MaterialData, NodeData, SceneData, SkinData, shapes};
use tessaly_ecs::{Entity, GlobalTransform, SceneRegistry, World};
use tessaly_math::{Aabb, Mat4, Transform, Vec3};
use tessaly_rhi::{Device, Error, Result};

use crate::encode::{CookTarget, encode_scene};
use crate::scene::{GpuScene, Instance, SkinnedInstance};

/// Shows the model at `path`, relative to the directory [`Models`] was
/// created for, with forward slashes (`"props/crate.gltf"`), or one of the
/// [`BUILTIN_MODELS`] (`"builtin:cube"`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Model {
    /// The model file: `.gltf`, `.glb` or `.tscene`.
    pub path: String,
}

impl Model {
    /// A model component for `path`.
    pub fn new(path: impl Into<String>) -> Self {
        Self { path: path.into() }
    }
}

/// Registers the renderer's components with a scene registry: [`Model`]
/// as `tessaly::Model`, and the cameras and lights of [`view`](crate::view),
/// [`SceneCamera`](crate::view::SceneCamera) as `tessaly::Camera` and
/// [`SceneLight`](crate::view::SceneLight) as `tessaly::Light`.
pub fn register_scene_components(registry: &mut SceneRegistry) {
    registry
        .register_default::<Model>("tessaly::Model")
        .register_default::<crate::view::SceneCamera>("tessaly::Camera")
        .register_default::<crate::view::SceneLight>("tessaly::Light");
}

/// The paths of the built-in models, which need no file.
pub const BUILTIN_MODELS: [&str; 4] = [
    "builtin:cube",
    "builtin:sphere",
    "builtin:plane",
    "builtin:cylinder",
];

/// A built-in model: a unit shape with a plain material, or `None` for an
/// unknown name. Paths in [`BUILTIN_MODELS`] are accepted.
pub fn builtin_scene(path: &str) -> Option<SceneData> {
    let mesh = match path {
        "builtin:cube" => shapes::cuboid(Vec3::splat(0.5), 1.0, 0),
        "builtin:sphere" => shapes::sphere(24, 48, 0),
        "builtin:plane" => shapes::plane(1.0, 1.0, 0),
        "builtin:cylinder" => shapes::cylinder(0.5, 1.0, 32, 1.0, 0),
        _ => return None,
    };
    let mut scene = SceneData::default();
    scene.materials.push(MaterialData {
        name: "default".to_owned(),
        base_color: [0.8, 0.8, 0.8, 1.0],
        metallic: 0.0,
        roughness: 0.6,
        ..MaterialData::default()
    });
    scene.meshes.push(mesh);
    scene.nodes.push(NodeData {
        name: path.trim_start_matches("builtin:").to_owned(),
        parent: None,
        transform: Transform::IDENTITY,
        mesh: Some(0),
        skin: None,
    });
    Some(scene)
}

/// Reads a scene file: a cooked `.tscene` as it is, or a glTF file imported
/// with its textures compressed for this device.
pub fn load_scene_file<D: Device>(device: &mut D, path: &Path) -> Result<SceneData> {
    let failed = |e: &dyn std::fmt::Display| Error::Backend(format!("{}: {e}", path.display()));
    if path.extension().is_some_and(|ext| ext == "tscene") {
        let bytes = std::fs::read(path).map_err(|e| failed(&e))?;
        tessaly_assets::read_scene(&bytes).map_err(|e| failed(&e))
    } else {
        let mut data = tessaly_assets::import_gltf(path).map_err(|e| failed(&e))?;
        let target = CookTarget::native(device.info());
        encode_scene(device, &mut data, target)?;
        Ok(data)
    }
}

/// The node hierarchy of a model file and its animations.
struct Rig {
    nodes: Vec<NodeData>,
    animations: Vec<AnimationData>,
    /// For each node, the skin its mesh is drawn with, if it is skinned.
    node_skins: Vec<Option<SkinData>>,
    /// The skinned instances of the file itself, in the rest pose.
    base_skinned: Vec<SkinnedInstance>,
}

/// A model entity: where it is and how it is posed.
type User<'w> = (Entity, Mat4, Option<&'w AnimationPlayer>);

enum Entry {
    Loaded {
        scene: GpuScene,
        /// The instances of the file itself, before entity transforms.
        base: Vec<Instance>,
        /// The bounds of `base`.
        bounds: Aabb,
        /// What posing animated entities needs.
        rig: Box<Rig>,
    },
    Failed(String),
}

/// The loaded model files and the model entities of the last
/// [`update`](Self::update).
pub struct Models {
    root: PathBuf,
    entries: HashMap<String, Entry>,
    /// World-space bounds of each model entity drawn in the last update.
    placed: Vec<(Entity, Aabb)>,
}

impl std::fmt::Debug for Models {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Models")
            .field("root", &self.root)
            .field("models", &self.entries.len())
            .field("placed", &self.placed.len())
            .finish_non_exhaustive()
    }
}

impl Models {
    /// Models whose paths are relative to `root`.
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self {
            root: root.into(),
            entries: HashMap::new(),
            placed: Vec::new(),
        }
    }

    /// The directory that model paths are relative to.
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Loads the files of new model entities and sets every loaded scene's
    /// instances from the entities that use it. A file that fails to load
    /// is reported by [`errors`](Self::errors) and not tried again until
    /// [`reload`](Self::reload).
    pub fn update<D: Device>(&mut self, device: &mut D, world: &World) {
        let mut users: BTreeMap<String, Vec<User<'_>>> = BTreeMap::new();
        for (entity, model) in world.query::<(Entity, &Model)>() {
            let matrix = world.get::<GlobalTransform>(entity).map_or_else(
                || {
                    world
                        .get::<Transform>(entity)
                        .map_or(Mat4::IDENTITY, Transform::to_matrix)
                },
                |global| global.0,
            );
            users.entry(model.path.clone()).or_default().push((
                entity,
                matrix,
                world.get::<AnimationPlayer>(entity),
            ));
        }
        for path in users.keys() {
            if !self.entries.contains_key(path) {
                let entry = self.load(device, path);
                self.entries.insert(path.clone(), entry);
            }
        }
        self.placed.clear();
        for (path, entry) in &mut self.entries {
            let Entry::Loaded {
                scene,
                base,
                bounds,
                rig,
            } = entry
            else {
                continue;
            };
            scene.instances.clear();
            scene.skinned.clear();
            for &(entity, matrix, player) in users.get(path).map_or(&[][..], Vec::as_slice) {
                match player.filter(|_| !rig.animations.is_empty()) {
                    Some(player) => {
                        let posed =
                            node_matrices(&rig.nodes, &pose(&rig.nodes, &rig.animations, player));
                        for ((node, skin), transform) in
                            rig.nodes.iter().zip(&rig.node_skins).zip(&posed)
                        {
                            let Some(mesh) = node.mesh else { continue };
                            match skin {
                                Some(skin) => scene.skinned.push(SkinnedInstance {
                                    mesh,
                                    transform: matrix,
                                    joints: skin_matrices(skin, &posed),
                                }),
                                None => scene.instances.push(Instance {
                                    mesh,
                                    transform: matrix * *transform,
                                }),
                            }
                        }
                    }
                    None => {
                        scene.instances.extend(base.iter().map(|instance| Instance {
                            mesh: instance.mesh,
                            transform: matrix * instance.transform,
                        }));
                        scene
                            .skinned
                            .extend(rig.base_skinned.iter().map(|s| SkinnedInstance {
                                transform: matrix * s.transform,
                                ..s.clone()
                            }));
                    }
                }
                // Animated models keep the bounds of their rest pose.
                self.placed.push((entity, bounds.transformed(&matrix)));
            }
        }
    }

    fn load<D: Device>(&self, device: &mut D, path: &str) -> Entry {
        let data = match builtin_scene(path) {
            Some(data) => Ok(data),
            None if path.starts_with("builtin:") => {
                Err(Error::InvalidUsage(format!("no built-in model {path}")))
            }
            None => load_scene_file(device, &self.root.join(path)),
        };
        match data.and_then(|data| Ok((GpuScene::upload(device, &data)?, data))) {
            Ok((scene, data)) => {
                let base = scene.instances.clone();
                let base_skinned = scene.skinned.clone();
                let node_skins = data
                    .nodes
                    .iter()
                    .map(|node| {
                        let skinned = node
                            .mesh
                            .is_some_and(|m| !data.meshes[m as usize].skin.is_empty());
                        node.skin
                            .filter(|_| skinned)
                            .and_then(|s| data.skins.get(s as usize).cloned())
                    })
                    .collect();
                let bounds = scene.bounds();
                log::info!("loaded model {path}");
                Entry::Loaded {
                    scene,
                    base,
                    bounds,
                    rig: Box::new(Rig {
                        nodes: data.nodes,
                        animations: data.animations,
                        node_skins,
                        base_skinned,
                    }),
                }
            }
            Err(err) => {
                log::error!("cannot load model {path}: {err}");
                Entry::Failed(err.to_string())
            }
        }
    }

    /// The scenes to draw this frame: those with at least one instance.
    pub fn scenes(&self) -> Vec<&GpuScene> {
        let mut scenes: Vec<(&String, &GpuScene)> = self
            .entries
            .iter()
            .filter_map(|(path, entry)| match entry {
                Entry::Loaded { scene, .. }
                    if !scene.instances.is_empty() || !scene.skinned.is_empty() =>
                {
                    Some((path, scene))
                }
                _ => None,
            })
            .collect();
        // A stable order, so frames are reproducible.
        scenes.sort_by_key(|(path, _)| *path);
        scenes.into_iter().map(|(_, scene)| scene).collect()
    }

    /// The files that failed to load, with the reasons.
    pub fn errors(&self) -> Vec<(&str, &str)> {
        let mut errors: Vec<(&str, &str)> = self
            .entries
            .iter()
            .filter_map(|(path, entry)| match entry {
                Entry::Failed(reason) => Some((path.as_str(), reason.as_str())),
                Entry::Loaded { .. } => None,
            })
            .collect();
        errors.sort_unstable();
        errors
    }

    /// The names of the animations of the model at `path`, if it is loaded.
    pub fn animation_names(&self, path: &str) -> Option<Vec<&str>> {
        match self.entries.get(path)? {
            Entry::Loaded { rig, .. } => {
                Some(rig.animations.iter().map(|a| a.name.as_str()).collect())
            }
            Entry::Failed(_) => None,
        }
    }

    /// The world-space bounds of every model entity drawn in the last
    /// update, and of all of them together.
    pub fn bounds(&self) -> Aabb {
        self.placed
            .iter()
            .map(|(_, bounds)| *bounds)
            .fold(Aabb::EMPTY, Aabb::union)
    }

    /// The bounds of one model entity from the last update.
    pub fn entity_bounds(&self, entity: Entity) -> Option<Aabb> {
        self.placed
            .iter()
            .find(|(e, _)| *e == entity)
            .map(|(_, bounds)| *bounds)
    }

    /// The model entity whose bounds a ray hits first, with the distance
    /// along `direction` (which need not be normalized).
    pub fn pick(&self, origin: Vec3, direction: Vec3) -> Option<(Entity, f32)> {
        self.placed
            .iter()
            .filter_map(|&(entity, bounds)| {
                ray_hits_aabb(origin, direction, &bounds).map(|t| (entity, t))
            })
            .min_by(|a, b| a.1.total_cmp(&b.1))
    }

    /// Forgets a file so the next update loads it again, for example after
    /// it changed on disk. The old scene is destroyed once the GPU is done
    /// with it.
    pub fn reload<D: Device>(&mut self, device: &mut D, path: &str) {
        if let Some(Entry::Loaded { scene, .. }) = self.entries.remove(path) {
            scene.destroy(device);
        }
    }

    /// Forgets every file, as [`reload`](Self::reload) does.
    pub fn reload_all<D: Device>(&mut self, device: &mut D) {
        let paths: Vec<String> = self.entries.keys().cloned().collect();
        for path in paths {
            self.reload(device, &path);
        }
    }

    /// Destroys every loaded scene.
    pub fn destroy<D: Device>(mut self, device: &mut D) {
        self.reload_all(device);
    }
}

/// The distance along `direction` at which a ray enters `bounds`, or 0 if
/// it starts inside; `None` if it misses or the box is behind it.
fn ray_hits_aabb(origin: Vec3, direction: Vec3, bounds: &Aabb) -> Option<f32> {
    if bounds.is_empty() {
        return None;
    }
    let inverse = direction.recip();
    let t1 = (bounds.min - origin) * inverse;
    let t2 = (bounds.max - origin) * inverse;
    let near = t1.min(t2).max_element().max(0.0);
    let far = t1.max(t2).min_element();
    (near <= far && !near.is_nan()).then_some(near)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rays_hit_boxes_in_front() {
        let bounds = Aabb {
            min: Vec3::splat(-1.0),
            max: Vec3::splat(1.0),
        };
        let hit = ray_hits_aabb(Vec3::new(0.0, 0.0, 5.0), Vec3::NEG_Z, &bounds);
        assert_eq!(hit, Some(4.0));
        assert_eq!(
            ray_hits_aabb(Vec3::new(0.0, 0.0, 5.0), Vec3::Z, &bounds),
            None
        );
        assert_eq!(
            ray_hits_aabb(Vec3::new(3.0, 0.0, 5.0), Vec3::NEG_Z, &bounds),
            None
        );
        // Axis-parallel rays divide by zero in the other axes.
        assert_eq!(ray_hits_aabb(Vec3::ZERO, Vec3::X, &bounds), Some(0.0));
        assert_eq!(ray_hits_aabb(Vec3::ZERO, Vec3::X, &Aabb::EMPTY), None);
    }
}
