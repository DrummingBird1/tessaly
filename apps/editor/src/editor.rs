//! The editor's state and user interface.
//!
//! [`Editor::ui`] draws the panels and changes the world; it does not touch
//! the GPU. The application renders the viewport afterwards, from the world
//! and the camera the editor leaves behind.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use egui::{Color32, Key, KeyboardShortcut, Modifiers, PointerButton, RichText, Sense, Ui};
use tessaly_audio::{Audio, AudioSource};
use tessaly_ecs::reflect::{self, Value};
use tessaly_ecs::{Children, Entity, Name, Parent, SceneRegistry, StableId, World};
use tessaly_math::{Aabb, Mat4, Quat, Transform, Vec3};
use tessaly_physics::{CollisionEvent, Physics, PhysicsSettings, step_physics};
use tessaly_render::Models;
use tessaly_render::model::{BUILTIN_MODELS, Model};
use tessaly_script::{Script, ScriptHost, ScriptInput};

use crate::gizmo::{self, Delta, Frame, Handle, HandleShape, Mode, Ray, Space, Start, View};
use crate::history::{self, Change, History};
use crate::inspector::{self, Enums};
use crate::selection::{self, Pick, Selection};
use crate::viewport::{self, OrbitCamera};

/// The `egui::TextureId::User` value of the rendered viewport.
pub const VIEWPORT_TEXTURE: u64 = 1;

/// The extension of scene files.
pub const SCENE_EXTENSION: &str = ".scene.ron";

const UNDO: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::Z);
const REDO: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::Y);
const REDO_SHIFT: KeyboardShortcut =
    KeyboardShortcut::new(Modifiers::COMMAND.plus(Modifiers::SHIFT), Key::Z);
const SAVE: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::S);
const DUPLICATE: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::D);
const SELECT_ALL: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::A);

/// The orange of the selection's outline.
const SELECTED: Color32 = Color32::from_rgb(255, 170, 40);

/// How the viewport's transform handles behave.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GizmoSettings {
    /// Move, rotate or scale.
    pub mode: Mode,
    /// The world's axes or the selection's own.
    pub space: Space,
    /// Whether drags snap without holding Ctrl.
    pub snap: bool,
}

/// A drag of a transform handle in progress.
struct GizmoDrag {
    mode: Mode,
    handle: Handle,
    /// The handles when the drag started.
    frame: Frame,
    view: View,
    /// The pointer's ray when the drag started.
    from: Ray,
    starts: Vec<Start>,
    /// The dragged entities' states before the drag, for undo.
    before: Vec<(u64, Option<history::EntityState>)>,
    /// The change so far.
    delta: Option<Delta>,
}

/// A world being played: the state to return to when it stops.
struct Play {
    snapshot: String,
    paused: bool,
    scripts: Option<ScriptHost>,
    /// The keys held over the viewport, for scripts.
    input: ScriptInput,
}

/// The registry of every component the editor knows.
fn scene_registry() -> SceneRegistry {
    let mut registry = SceneRegistry::new();
    tessaly_physics::register_scene_components(&mut registry);
    tessaly_render::model::register_scene_components(&mut registry);
    tessaly_script::register_scene_components(&mut registry);
    tessaly_audio::register_scene_components(&mut registry);
    tessaly_anim::register_scene_components(&mut registry);
    registry
}

/// What the frame's user interface needs from the renderer.
pub struct FrameInfo<'a> {
    /// The loaded models, for picking and bounds.
    pub models: &'a Models,
    /// Seconds since the last frame.
    pub dt: f32,
    /// A line about the last rendered frame.
    pub stats: String,
}

/// A request from the interface to the application.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Request {
    /// Load every model file again.
    ReloadModels,
    /// Close the editor.
    Quit,
}

/// The files in the project that the editor can use.
#[derive(Default)]
struct AssetList {
    models: Vec<String>,
    scenes: Vec<String>,
    scripts: Vec<String>,
    sounds: Vec<String>,
    filter: String,
    refreshed: Option<Instant>,
}

impl AssetList {
    const MAX_FILES: usize = 5000;

    fn refresh(&mut self, root: &Path) {
        self.models.clear();
        self.scenes.clear();
        let mut stack = vec![root.to_path_buf()];
        let mut seen = 0;
        while let Some(dir) = stack.pop() {
            let Ok(entries) = std::fs::read_dir(&dir) else {
                continue;
            };
            for entry in entries.flatten() {
                seen += 1;
                if seen > Self::MAX_FILES {
                    break;
                }
                let path = entry.path();
                let name = entry.file_name().to_string_lossy().into_owned();
                if name.starts_with('.') || name == "target" {
                    continue;
                }
                if path.is_dir() {
                    stack.push(path);
                    continue;
                }
                let Some(relative) = relative_path(root, &path) else {
                    continue;
                };
                let lower = name.to_ascii_lowercase();
                if lower.ends_with(SCENE_EXTENSION) {
                    self.scenes.push(relative);
                } else if [".gltf", ".glb", ".tscene"]
                    .iter()
                    .any(|ext| lower.ends_with(ext))
                {
                    self.models.push(relative);
                } else if lower.ends_with(".wasm") {
                    self.scripts.push(relative);
                } else if lower.ends_with(".wav") || lower.ends_with(".ogg") {
                    self.sounds.push(relative);
                }
            }
        }
        self.models.sort();
        self.scripts.sort();
        self.sounds.sort();
        self.scenes.sort();
        self.refreshed = Some(Instant::now());
    }
}

/// The held keys, by the names scripts use.
fn script_keys(input: &egui::InputState) -> std::collections::HashSet<String> {
    let mut keys: std::collections::HashSet<String> = input
        .keys_down
        .iter()
        .filter_map(|key| {
            let name = match key {
                Key::Space => "space",
                Key::ArrowUp => "up",
                Key::ArrowDown => "down",
                Key::ArrowLeft => "left",
                Key::ArrowRight => "right",
                other => {
                    let name = other.name();
                    return (name.len() == 1).then(|| name.to_ascii_lowercase());
                }
            };
            Some(name.to_owned())
        })
        .collect();
    if input.modifiers.shift {
        keys.insert("shift".to_owned());
    }
    if input.modifiers.ctrl {
        keys.insert("ctrl".to_owned());
    }
    keys
}

/// `path` relative to `root`, with forward slashes.
pub fn relative_path(root: &Path, path: &Path) -> Option<String> {
    let relative = path.strip_prefix(root).ok()?;
    let parts: Vec<String> = relative
        .components()
        .map(|c| c.as_os_str().to_string_lossy().into_owned())
        .collect();
    Some(parts.join("/"))
}

/// The editor.
pub struct Editor {
    project: PathBuf,
    /// The world being edited, or played.
    pub world: World,
    registry: SceneRegistry,
    history: History,
    /// The selected entities by stable ID.
    pub selection: Selection,
    /// The open scene file, relative to the project.
    scene_path: Option<String>,
    saved_version: u64,
    /// The viewport's camera.
    pub camera: OrbitCamera,
    play: Option<Play>,
    status: Option<(String, bool, Instant)>,
    assets: AssetList,
    save_as: Option<String>,
    /// The viewport's size in pixels in the last frame.
    pub viewport_size: [u32; 2],
    /// Where the viewport was in the last frame, in points.
    viewport_rect: egui::Rect,
    frame_selection: bool,
    requests: Vec<Request>,
    /// The selection in the previous frame.
    last_selection: Selection,
    /// The transform handles' settings.
    pub gizmo: GizmoSettings,
    drag: Option<GizmoDrag>,
    /// Where a box selection started, in screen points.
    box_select: Option<egui::Pos2>,
    /// Whether Play opens the audio device; tests play silently.
    pub audio_device: bool,
}

impl Editor {
    /// An editor for the project in `project`, with an empty world.
    pub fn new(project: PathBuf) -> Self {
        let registry = scene_registry();
        let mut editor = Self {
            project,
            world: World::new(),
            registry,
            history: History::default(),
            selection: Selection::default(),
            scene_path: None,
            saved_version: 0,
            camera: OrbitCamera::default(),
            play: None,
            status: None,
            assets: AssetList::default(),
            save_as: None,
            viewport_size: [1, 1],
            viewport_rect: egui::Rect::NOTHING,
            frame_selection: false,
            requests: Vec::new(),
            last_selection: Selection::default(),
            gizmo: GizmoSettings::default(),
            drag: None,
            box_select: None,
            audio_device: true,
        };
        editor.new_world();
        editor
    }

    /// The project directory.
    pub fn project(&self) -> &Path {
        &self.project
    }

    /// Takes the requests made since the last call.
    pub fn take_requests(&mut self) -> Vec<Request> {
        std::mem::take(&mut self.requests)
    }

    /// Whether the world changed since it was loaded or saved.
    pub fn is_dirty(&self) -> bool {
        self.history.version() != self.saved_version
    }

    fn message(&mut self, text: impl Into<String>) {
        let text = text.into();
        log::info!("{text}");
        self.status = Some((text, false, Instant::now()));
    }

    fn error(&mut self, text: impl Into<String>) {
        let text = text.into();
        log::error!("{text}");
        self.status = Some((text, true, Instant::now()));
    }

    // World changes. Each goes through the history, except while playing.

    /// Runs `edit` on the world and records it for undo, capturing the
    /// entities with stable IDs `ids` before and after.
    pub fn change(
        &mut self,
        label: impl Into<String>,
        ids: &[u64],
        merge_key: Option<String>,
        edit: impl FnOnce(&mut World, &SceneRegistry),
    ) {
        let registry = &self.registry;
        if self.play.is_some() {
            // Changes while playing are thrown away on Stop.
            edit(&mut self.world, registry);
            return;
        }
        let change = Change::record(&mut self.world, registry, label, ids, merge_key, |world| {
            edit(world, registry);
        });
        self.history.push(change);
    }

    /// Creates an entity and selects it. Returns its stable ID.
    pub fn create(&mut self, name: &str, model: Option<&str>, parent: Option<u64>) -> u64 {
        let id = history::next_id(&self.world);
        let translation = if parent.is_some() {
            Vec3::ZERO
        } else {
            self.camera.target
        };
        let model = model.map(Model::new);
        self.change(format!("Create {name}"), &[id], None, |world, _| {
            let entity = world.spawn((
                StableId(id),
                Name::new(name),
                Transform::from_translation(translation),
            ));
            if let Some(model) = model {
                world.insert(entity, model).expect("just spawned");
            }
            if let Some(parent) = parent.and_then(|p| history::find(world, p)) {
                let _ = world.set_parent(entity, parent);
            }
        });
        self.selection.set(Some(id));
        id
    }

    /// The stable IDs of an entity and everything below it.
    fn subtree(&self, id: u64) -> Vec<u64> {
        let mut ids = Vec::new();
        let mut stack: Vec<Entity> = history::find(&self.world, id).into_iter().collect();
        while let Some(entity) = stack.pop() {
            if let Some(stable) = self.world.get::<StableId>(entity) {
                ids.push(stable.0);
            }
            if let Some(children) = self.world.get::<Children>(entity) {
                stack.extend(children.iter());
            }
        }
        ids
    }

    /// Deletes entities and their children, as one undo step.
    pub fn delete(&mut self, ids: &[u64]) {
        let roots = selection::roots(&self.world, ids);
        let mut all: Vec<u64> = Vec::new();
        for &root in &roots {
            for id in self.subtree(root) {
                if !all.contains(&id) {
                    all.push(id);
                }
            }
        }
        if all.is_empty() {
            return;
        }
        let label = match roots.len() {
            1 => "Delete".to_owned(),
            n => format!("Delete {n} entities"),
        };
        self.change(label, &all, None, |world, _| {
            for &root in &roots {
                if let Some(entity) = history::find(world, root) {
                    world.despawn_recursive(entity);
                }
            }
        });
        self.selection.retain(|id| !all.contains(id));
    }

    /// Copies entities and their children next to them, as one undo step,
    /// and selects the copies.
    pub fn duplicate(&mut self, ids: &[u64]) {
        let roots = selection::roots(&self.world, ids);
        let old: Vec<u64> = roots.iter().flat_map(|&root| self.subtree(root)).collect();
        if old.is_empty() {
            return;
        }
        let first_new = history::next_id(&self.world);
        let new_ids: Vec<u64> = (first_new..first_new + old.len() as u64).collect();
        let copy_of = |id: u64| old.iter().position(|&o| o == id).map(|i| new_ids[i]);
        let states: Vec<_> = old
            .iter()
            .map(|&id| history::capture(&self.world, &self.registry, id))
            .collect();
        // References inside the copied entities point to the copies.
        let remap = |value: &Value, name: &str| -> Value {
            match (name, value) {
                ("tessaly::Parent", Value::U64(parent)) => {
                    copy_of(*parent).map_or_else(|| value.clone(), Value::U64)
                }
                _ => value.clone(),
            }
        };
        let copies: Vec<(u64, Option<history::EntityState>)> = new_ids
            .iter()
            .zip(&states)
            .map(|(&new, state)| {
                let state = state.as_ref().map(|state| {
                    state
                        .iter()
                        .map(|(name, value)| (name.clone(), remap(value, name)))
                        .collect()
                });
                (new, state)
            })
            .collect();
        let label = match roots.len() {
            1 => "Duplicate".to_owned(),
            n => format!("Duplicate {n} entities"),
        };
        self.change(label, &new_ids, None, |world, registry| {
            history::apply(world, registry, &copies);
        });
        let selected: Vec<u64> = roots.iter().filter_map(|&root| copy_of(root)).collect();
        self.selection.set_all(&selected);
    }

    /// Moves entities under `parent`, or to the top level, as one undo
    /// step.
    pub fn reparent(&mut self, children: &[u64], parent: Option<u64>) {
        let children: Vec<u64> = children
            .iter()
            .copied()
            .filter(|&child| Some(child) != parent)
            .collect();
        if children.is_empty() {
            return;
        }
        self.change("Move in hierarchy", &children, None, |world, _| {
            for &child in &children {
                let Some(entity) = history::find(world, child) else {
                    continue;
                };
                match parent.and_then(|p| history::find(world, p)) {
                    // A cycle is refused by the world.
                    Some(parent) => {
                        let _ = world.set_parent(entity, parent);
                    }
                    None => {
                        world.remove_parent(entity);
                    }
                }
            }
        });
    }

    /// Selects the entities with the given names. Fails if a name matches
    /// no entity.
    pub fn select_names(&mut self, names: &[&str]) -> Result<(), String> {
        let mut ids = Vec::new();
        for name in names {
            let mut found: Vec<u64> = self
                .world
                .query::<(&Name, &StableId)>()
                .into_iter()
                .filter(|(n, _)| n.as_str() == *name)
                .map(|(_, id)| id.0)
                .collect();
            if found.is_empty() {
                return Err(format!("no entity is named {name:?}"));
            }
            found.sort_unstable();
            ids.extend(found);
        }
        self.selection.set_all(&ids);
        Ok(())
    }

    /// Selects every entity.
    pub fn select_all(&mut self) {
        let mut ids: Vec<u64> = self
            .world
            .query::<&StableId>()
            .into_iter()
            .map(|id| id.0)
            .collect();
        ids.sort_unstable();
        self.selection.set_all(&ids);
    }

    // Transform handles.

    /// The selected entities that the handles move, as they are now: those
    /// with a transform and no selected ancestor.
    fn transform_starts(&self) -> Vec<Start> {
        selection::roots(&self.world, self.selection.ids())
            .into_iter()
            .filter_map(|id| {
                let entity = history::find(&self.world, id)?;
                let local = *self.world.get::<Transform>(entity)?;
                let parent = self
                    .world
                    .get::<Parent>(entity)
                    .map_or(Mat4::IDENTITY, |p| {
                        gizmo::world_matrix(&self.world, p.get())
                    });
                Some(Start { id, local, parent })
            })
            .collect()
    }

    /// The handles' frame for the selection, with axes `size` long: at the
    /// middle of the selected entities, along the world's axes or the
    /// primary selection's. `None` if no selected entity has a transform.
    pub fn gizmo_frame(&self, size: f32) -> Option<Frame> {
        let pivot = gizmo::pivot(
            self.selection
                .ids()
                .iter()
                .filter_map(|&id| self.transformed_world_matrix(id))
                .map(|m| m.w_axis.truncate()),
        )?;
        let mode = self.drag.as_ref().map_or(self.gizmo.mode, |d| d.mode);
        Some(Frame {
            pivot,
            orientation: self.handle_orientation(mode),
            size,
        })
    }

    /// The world matrix of an entity that has a transform.
    fn transformed_world_matrix(&self, id: u64) -> Option<Mat4> {
        let entity = history::find(&self.world, id)?;
        self.world
            .has::<Transform>(entity)
            .then(|| gizmo::world_matrix(&self.world, entity))
    }

    /// The rotation of the axes that handles of `mode` follow: the world's,
    /// or the primary selection's when the space is local or the mode
    /// scales.
    pub fn handle_orientation(&self, mode: Mode) -> Quat {
        let own_axes = self.gizmo.space == Space::Local || mode == Mode::Scale;
        self.selection
            .primary()
            .filter(|_| own_axes)
            .and_then(|id| self.transformed_world_matrix(id))
            .map_or(Quat::IDENTITY, |m| {
                m.to_scale_rotation_translation().1.normalize()
            })
    }

    /// Applies `delta` to the selection around its pivot, as one undo
    /// step.
    pub fn transform_selection(&mut self, delta: &Delta) {
        let starts = self.transform_starts();
        let Some(frame) = self.gizmo_frame(1.0) else {
            return;
        };
        let ids: Vec<u64> = starts.iter().map(|s| s.id).collect();
        let label = match delta {
            Delta::Translate(_) => Mode::Translate.verb(),
            Delta::Rotate(_) => Mode::Rotate.verb(),
            Delta::Scale { .. } => Mode::Scale.verb(),
        };
        self.change(label, &ids, None, |world, _| {
            set_transforms(world, &starts, delta, frame.pivot);
        });
    }

    /// Whether a handle is being dragged.
    #[cfg(test)]
    pub fn is_dragging(&self) -> bool {
        self.drag.is_some()
    }

    /// Starts dragging `handle` of the handles at `frame`, with the pointer
    /// on `from`.
    pub fn begin_drag(&mut self, handle: Handle, frame: Frame, view: View, from: Ray) {
        let starts = self.transform_starts();
        if starts.is_empty() {
            return;
        }
        let before = starts
            .iter()
            .map(|s| (s.id, history::capture(&self.world, &self.registry, s.id)))
            .collect();
        self.drag = Some(GizmoDrag {
            mode: self.gizmo.mode,
            handle,
            frame,
            view,
            from,
            starts,
            before,
            delta: None,
        });
    }

    /// Moves the dragged entities for the pointer on `to`. `snap` rounds
    /// the change to steps.
    pub fn continue_drag(&mut self, to: &Ray, snap: bool) {
        let Some(drag) = &mut self.drag else {
            return;
        };
        let snap = snap.then_some(&gizmo::SNAP);
        if let Some(delta) = gizmo::drag(
            drag.mode,
            drag.handle,
            &drag.frame,
            &drag.view,
            &drag.from,
            to,
            snap,
        ) {
            drag.delta = Some(delta);
            set_transforms(&mut self.world, &drag.starts, &delta, drag.frame.pivot);
        }
    }

    /// Ends the drag as one undo step.
    pub fn end_drag(&mut self) {
        let Some(drag) = self.drag.take() else {
            return;
        };
        if self.play.is_some() {
            return; // Changes while playing are thrown away on Stop.
        }
        let after = drag
            .starts
            .iter()
            .map(|s| (s.id, history::capture(&self.world, &self.registry, s.id)))
            .collect();
        self.history
            .push(Change::between(drag.mode.verb(), drag.before, after));
    }

    /// Ends the drag and puts the entities back where it started.
    pub fn cancel_drag(&mut self) {
        let Some(drag) = self.drag.take() else {
            return;
        };
        for start in &drag.starts {
            if let Some(entity) = history::find(&self.world, start.id) {
                let _ = self.world.insert(entity, start.local);
            }
        }
    }

    /// Sets component `name` of an entity from a value. Quick successive
    /// edits of the same component are one undo step.
    pub fn set_component(&mut self, id: u64, name: &str, value: &Value) {
        let mut result = Ok(());
        let merge = format!("edit {id} {name}");
        self.change(
            format!("Edit {}", short_name(name)),
            &[id],
            Some(merge),
            |world, registry| {
                if let Some(entity) = history::find(world, id) {
                    result = registry.set_value(world, entity, name, value);
                }
            },
        );
        if let Err(err) = result {
            self.error(format!("cannot set {name}: {err}"));
        }
    }

    // Files.

    /// Empties the world.
    pub fn new_world(&mut self) {
        self.stop();
        self.world = World::new();
        self.history.clear();
        self.saved_version = self.history.version();
        self.scene_path = None;
        self.selection.set(None);
        self.drag = None;
    }

    /// Opens a scene file, relative to the project.
    pub fn open(&mut self, path: &str) {
        self.stop();
        let text = match std::fs::read_to_string(self.project.join(path)) {
            Ok(text) => text,
            Err(err) => return self.error(format!("cannot read {path}: {err}")),
        };
        let mut world = World::new();
        if let Err(err) = world.load_scene(&self.registry, &text) {
            return self.error(format!("cannot open {path}: {err}"));
        }
        self.world = world;
        self.history.clear();
        self.saved_version = self.history.version();
        self.scene_path = Some(path.to_owned());
        self.selection.set(None);
        self.drag = None;
        self.frame_selection = true;
        self.message(format!("opened {path}"));
    }

    /// The world as the text of a scene file.
    pub fn scene_text(&mut self) -> Result<String, String> {
        self.world
            .save_scene(&self.registry)
            .map_err(|err| err.to_string())
    }

    /// Saves the world to a scene file, relative to the project.
    pub fn save(&mut self, path: &str) {
        if self.play.is_some() {
            return self.error("stop playing before saving");
        }
        let text = match self.scene_text() {
            Ok(text) => text,
            Err(err) => return self.error(format!("cannot save: {err}")),
        };
        let full = self.project.join(path);
        if let Some(dir) = full.parent()
            && let Err(err) = std::fs::create_dir_all(dir)
        {
            return self.error(format!("cannot create {}: {err}", dir.display()));
        }
        match std::fs::write(&full, text) {
            Ok(()) => {
                self.scene_path = Some(path.to_owned());
                self.saved_version = self.history.version();
                self.assets.refreshed = None;
                self.message(format!("saved {path}"));
            }
            Err(err) => self.error(format!("cannot write {path}: {err}")),
        }
    }

    // Play.

    /// Starts playing the world: physics and transforms run each frame.
    pub fn play(&mut self) {
        if self.play.is_some() {
            return;
        }
        self.end_drag();
        let snapshot = match self.world.save_scene(&self.registry) {
            Ok(snapshot) => snapshot,
            Err(err) => return self.error(format!("cannot play: {err}")),
        };
        match Physics::new(PhysicsSettings::default()) {
            Ok(physics) => {
                self.world.insert_resource(physics);
            }
            Err(err) => return self.error(format!("cannot start physics: {err}")),
        }
        self.world.add_event::<CollisionEvent>();
        let audio = if self.audio_device {
            Audio::new(&self.project)
        } else {
            Audio::silent(&self.project)
        };
        self.world.insert_resource(audio);
        let scripts = match ScriptHost::new(&self.project, scene_registry()) {
            Ok(host) => Some(host),
            Err(err) => {
                self.error(format!("scripts do not run: {err}"));
                None
            }
        };
        self.play = Some(Play {
            snapshot,
            paused: false,
            scripts,
            input: ScriptInput::default(),
        });
        self.message("playing");
    }

    /// Stops playing and restores the world as it was before.
    pub fn stop(&mut self) {
        let Some(play) = self.play.take() else {
            return;
        };
        self.drag = None;
        let mut world = World::new();
        match world.load_scene(&self.registry, &play.snapshot) {
            Ok(_) => self.world = world,
            Err(err) => self.error(format!("cannot restore the world: {err}")),
        }
        self.message("stopped");
    }

    /// Advances the world by `dt` seconds: the simulation while playing,
    /// and transform propagation always.
    pub fn update(&mut self, dt: f32) {
        if let Some(play) = &mut self.play
            && !play.paused
        {
            step_physics(&mut self.world, dt);
            if let Some(scripts) = &mut play.scripts {
                scripts.update(&mut self.world, &play.input, dt);
            }
            tessaly_anim::advance_animations(&mut self.world, dt);
            self.world.update_events();
        }
        tessaly_ecs::propagate_transforms(&mut self.world);
        if self.play.as_ref().is_some_and(|play| !play.paused) {
            // Without a listener in the scene, the viewport's camera hears.
            if self
                .world
                .query::<&tessaly_audio::AudioListener>()
                .into_iter()
                .next()
                .is_some()
            {
                tessaly_audio::update_audio(&mut self.world, dt);
            } else {
                let position = self.camera.position();
                let forward = (self.camera.target - position).normalize_or(Vec3::NEG_Z);
                let right = forward.cross(Vec3::Y).normalize_or(Vec3::X);
                tessaly_audio::update_audio_at(&mut self.world, dt, position, right);
            }
        }
    }

    /// Recompiles a script whose file changed, while playing.
    pub fn reload_script(&mut self, path: &str) {
        if let Some(scripts) = self.play.as_mut().and_then(|p| p.scripts.as_mut()) {
            scripts.reload(path);
            self.message(format!("reloaded {path}"));
        }
    }

    /// Decodes a sound again after its file changed, while playing.
    pub fn reload_sound(&mut self, path: &str) {
        if let Some(audio) = self.world.resource_mut::<Audio>() {
            audio.reload(path);
        }
    }

    /// The scripts that failed to compile while playing.
    pub fn script_errors(&self) -> Vec<(String, String)> {
        self.play
            .as_ref()
            .and_then(|p| p.scripts.as_ref())
            .map(|s| {
                s.errors()
                    .into_iter()
                    .map(|(path, error)| (path.to_owned(), error.to_string()))
                    .collect()
            })
            .unwrap_or_default()
    }

    // The user interface.

    /// Draws the editor's panels for one frame.
    pub fn ui(&mut self, ui: &mut Ui, info: &FrameInfo<'_>) {
        if self
            .assets
            .refreshed
            .is_none_or(|t| t.elapsed() > Duration::from_secs(3))
        {
            self.assets.refresh(&self.project);
        }
        self.shortcuts(ui);
        egui::Panel::top("menu").show(ui, |ui| self.menu_bar(ui));
        egui::Panel::bottom("status")
            .resizable(false)
            .show(ui, |ui| self.status_bar(ui, info));
        egui::Panel::bottom("assets")
            .resizable(true)
            .default_size(150.0)
            .show(ui, |ui| self.assets_panel(ui));
        egui::Panel::left("hierarchy")
            .resizable(true)
            .default_size(240.0)
            .show(ui, |ui| self.hierarchy(ui));
        egui::Panel::right("inspector")
            .resizable(true)
            .default_size(320.0)
            .show(ui, |ui| self.inspector(ui));
        egui::CentralPanel::no_frame().show(ui, |ui| self.viewport(ui, info));
        self.save_as_window(ui);
        if self.selection != self.last_selection {
            // Edits of another entity start a new undo step.
            self.history.seal();
            self.last_selection = self.selection.clone();
        }
    }

    fn shortcuts(&mut self, ui: &mut Ui) {
        let typing = ui.ctx().egui_wants_keyboard_input();
        // Keys without modifiers, unless they fly the camera (right button
        // held) or type into a field.
        let plain = |i: &egui::InputState, key: Key| {
            !typing && i.modifiers.is_none() && !i.pointer.secondary_down() && i.key_pressed(key)
        };
        let (undo, redo, save, duplicate, delete, frame, select_all, mode, space) =
            ui.input_mut(|i| {
                let mode = [
                    (Key::W, Mode::Translate),
                    (Key::E, Mode::Rotate),
                    (Key::R, Mode::Scale),
                ]
                .into_iter()
                .find(|&(key, _)| plain(i, key))
                .map(|(_, mode)| mode);
                (
                    i.consume_shortcut(&UNDO),
                    i.consume_shortcut(&REDO_SHIFT) || i.consume_shortcut(&REDO),
                    i.consume_shortcut(&SAVE),
                    i.consume_shortcut(&DUPLICATE),
                    !typing && i.key_pressed(Key::Delete),
                    plain(i, Key::F),
                    !typing && i.consume_shortcut(&SELECT_ALL),
                    mode,
                    plain(i, Key::X),
                )
            });
        if let Some(mode) = mode
            && self.drag.is_none()
        {
            self.gizmo.mode = mode;
        }
        if space && self.drag.is_none() {
            self.gizmo.space = match self.gizmo.space {
                Space::World => Space::Local,
                Space::Local => Space::World,
            };
        }
        if frame {
            self.frame_selection = true;
        }
        if save {
            self.save_or_ask();
        }
        // Nothing else changes the world while a handle is dragged.
        if typing || self.drag.is_some() {
            return;
        }
        if undo {
            self.undo();
        }
        if redo {
            self.redo();
        }
        if select_all {
            self.select_all();
        }
        if self.selection.is_empty() {
            return;
        }
        let selected = self.selection.ids().to_vec();
        if duplicate {
            self.duplicate(&selected);
        }
        if delete {
            self.delete(&selected);
        }
    }

    /// Reverts the last change.
    pub fn undo(&mut self) {
        if self.play.is_some() {
            return;
        }
        if let Some(label) = self.history.undo(&mut self.world, &self.registry) {
            self.message(format!("undid {label}"));
        }
    }

    /// Applies the last undone change again.
    pub fn redo(&mut self) {
        if self.play.is_some() {
            return;
        }
        if let Some(label) = self.history.redo(&mut self.world, &self.registry) {
            self.message(format!("redid {label}"));
        }
    }

    fn save_or_ask(&mut self) {
        match self.scene_path.clone() {
            Some(path) => self.save(&path),
            None => self.save_as = Some(format!("scenes/untitled{SCENE_EXTENSION}")),
        }
    }

    fn menu_bar(&mut self, ui: &mut Ui) {
        egui::MenuBar::new().ui(ui, |ui| {
            ui.menu_button("File", |ui| {
                if ui.button("New").clicked() {
                    self.new_world();
                }
                ui.menu_button("Open", |ui| {
                    if self.assets.scenes.is_empty() {
                        ui.weak(format!("no {SCENE_EXTENSION} files in the project"));
                    }
                    for path in self.assets.scenes.clone() {
                        if ui.button(&path).clicked() {
                            self.open(&path);
                        }
                    }
                });
                if ui.button("Save").clicked() {
                    self.save_or_ask();
                }
                if ui.button("Save as…").clicked() {
                    self.save_as = Some(
                        self.scene_path
                            .clone()
                            .unwrap_or_else(|| format!("scenes/untitled{SCENE_EXTENSION}")),
                    );
                }
                ui.separator();
                if ui.button("Reload models").clicked() {
                    self.requests.push(Request::ReloadModels);
                }
                if ui.button("Quit").clicked() {
                    self.requests.push(Request::Quit);
                }
            });
            ui.menu_button("Edit", |ui| {
                let undo = self.history.undo_label().map(str::to_owned);
                let redo = self.history.redo_label().map(str::to_owned);
                let playing = self.play.is_some();
                if ui
                    .add_enabled(
                        undo.is_some() && !playing,
                        egui::Button::new(format!("Undo {}", undo.unwrap_or_default())),
                    )
                    .clicked()
                {
                    self.undo();
                }
                if ui
                    .add_enabled(
                        redo.is_some() && !playing,
                        egui::Button::new(format!("Redo {}", redo.unwrap_or_default())),
                    )
                    .clicked()
                {
                    self.redo();
                }
                ui.separator();
                let selected = self.selection.ids().to_vec();
                if ui
                    .add_enabled(!selected.is_empty(), egui::Button::new("Duplicate"))
                    .clicked()
                {
                    self.duplicate(&selected);
                }
                if ui
                    .add_enabled(!selected.is_empty(), egui::Button::new("Delete"))
                    .clicked()
                {
                    self.delete(&selected);
                }
                ui.separator();
                if ui.button("Select all").clicked() {
                    self.select_all();
                }
                if ui
                    .add_enabled(!selected.is_empty(), egui::Button::new("Select none"))
                    .clicked()
                {
                    self.selection.set(None);
                }
            });
            ui.menu_button("Create", |ui| self.create_menu(ui, None));
            ui.menu_button("View", |ui| {
                if ui.button("Frame selection (F)").clicked() {
                    self.frame_selection = true;
                }
                if ui.button("Reset camera").clicked() {
                    self.camera = OrbitCamera::default();
                }
            });
            ui.separator();
            match &mut self.play {
                None => {
                    if ui.button("Play").clicked() {
                        self.play();
                    }
                }
                Some(play) => {
                    let label = if play.paused { "Resume" } else { "Pause" };
                    if ui.button(label).clicked() {
                        play.paused = !play.paused;
                    }
                    if ui.button("Stop").clicked() {
                        self.stop();
                    }
                }
            }
            ui.separator();
            let name = self.scene_path.as_deref().unwrap_or("untitled");
            let dirty = if self.is_dirty() { " *" } else { "" };
            ui.label(format!("{name}{dirty}"));
            if self.play.is_some() {
                ui.label(
                    RichText::new("playing: changes are discarded on Stop")
                        .color(Color32::from_rgb(240, 180, 60)),
                );
            }
        });
    }

    fn create_menu(&mut self, ui: &mut Ui, parent: Option<u64>) {
        if ui.button("Empty").clicked() {
            self.create("Entity", None, parent);
        }
        for path in BUILTIN_MODELS {
            let name = path.trim_start_matches("builtin:");
            let mut title = name.to_owned();
            title[..1].make_ascii_uppercase();
            if ui.button(&title).clicked() {
                self.create(&title, Some(path), parent);
            }
        }
    }

    fn status_bar(&mut self, ui: &mut Ui, info: &FrameInfo<'_>) {
        ui.horizontal(|ui| {
            if let Some((text, error, at)) = &self.status
                && at.elapsed() < Duration::from_secs(8)
            {
                let color = if *error {
                    Color32::from_rgb(240, 90, 80)
                } else {
                    ui.visuals().text_color()
                };
                ui.label(RichText::new(text).color(color));
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.weak(&info.stats);
                let errors = info.models.errors();
                if !errors.is_empty() {
                    let text = format!("{} model(s) failed to load", errors.len());
                    ui.label(RichText::new(text).color(Color32::from_rgb(240, 90, 80)))
                        .on_hover_text(
                            errors
                                .iter()
                                .map(|(path, reason)| format!("{path}: {reason}"))
                                .collect::<Vec<_>>()
                                .join("\n"),
                        );
                }
                let errors = self.script_errors();
                if !errors.is_empty() {
                    let text = format!("{} script(s) failed to load", errors.len());
                    // Each reason names its script.
                    let reasons: Vec<&str> =
                        errors.iter().map(|(_, reason)| reason.as_str()).collect();
                    ui.label(RichText::new(text).color(Color32::from_rgb(240, 90, 80)))
                        .on_hover_text(reasons.join(
                            "
",
                        ));
                }
            });
        });
    }

    fn assets_panel(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            ui.strong("Assets");
            ui.weak(self.project.file_name().map_or_else(
                || self.project.display().to_string(),
                |name| name.to_string_lossy().into_owned(),
            ))
            .on_hover_text(self.project.display().to_string());
            ui.add(
                egui::TextEdit::singleline(&mut self.assets.filter)
                    .hint_text("filter")
                    .desired_width(160.0),
            );
            if ui
                .small_button("Refresh")
                .on_hover_text("Refresh")
                .clicked()
            {
                self.assets.refreshed = None;
            }
        });
        let filter = self.assets.filter.to_ascii_lowercase();
        let matches =
            |path: &String| filter.is_empty() || path.to_ascii_lowercase().contains(&filter);
        let models: Vec<String> = self
            .assets
            .models
            .iter()
            .filter(|p| matches(p))
            .cloned()
            .collect();
        let scenes: Vec<String> = self
            .assets
            .scenes
            .iter()
            .filter(|p| matches(p))
            .cloned()
            .collect();
        let scripts: Vec<String> = self
            .assets
            .scripts
            .iter()
            .chain(&self.assets.sounds)
            .filter(|p| matches(p))
            .cloned()
            .collect();
        egui::ScrollArea::vertical().show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                for path in &scenes {
                    let response = ui.button(path.as_str()).on_hover_text("Click to open");
                    if response.clicked() {
                        self.open(path);
                    }
                }
                for path in &models {
                    let response = ui
                        .button(path.as_str())
                        .on_hover_text("Click to add to the world");
                    if response.clicked() {
                        let name = Path::new(path).file_stem().map_or_else(
                            || "Model".to_owned(),
                            |s| s.to_string_lossy().into_owned(),
                        );
                        self.create(&name, Some(path), None);
                    }
                }
                for path in &scripts {
                    let selected = self.selection.ids().to_vec();
                    let response = ui
                        .add_enabled(!selected.is_empty(), egui::Button::new(path.as_str()))
                        .on_hover_text("Click to add to the selected entities")
                        .on_disabled_hover_text("Select an entity to add this file to it");
                    if response.clicked() {
                        let is_script = path.ends_with(".wasm");
                        let label = if is_script { "Add script" } else { "Add sound" };
                        self.change(label, &selected, None, |world, _| {
                            for &id in &selected {
                                if let Some(entity) = history::find(world, id) {
                                    let _ = if is_script {
                                        world.insert(entity, Script::new(path.clone()))
                                    } else {
                                        world.insert(
                                            entity,
                                            AudioSource::new(path.clone()).looping(),
                                        )
                                    };
                                }
                            }
                        });
                    }
                }
                if scenes.is_empty() && models.is_empty() && scripts.is_empty() {
                    ui.weak("No models, scenes, scripts or sounds here.");
                }
            });
        });
    }

    fn hierarchy(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            ui.strong("Hierarchy");
            ui.menu_button("+", |ui| self.create_menu(ui, None));
        });
        ui.separator();
        let mut roots: Vec<(u64, Entity)> = self
            .world
            .query::<(Entity, &StableId)>()
            .into_iter()
            .filter(|(e, _)| !self.world.has::<Parent>(*e))
            .map(|(e, id)| (id.0, e))
            .collect();
        roots.sort_unstable();
        let mut actions = Vec::new();
        egui::ScrollArea::vertical().show(ui, |ui| {
            for (_, entity) in roots {
                self.hierarchy_node(ui, entity, &mut actions);
            }
            // Dropping on the empty space below moves to the top level.
            let rest = ui.allocate_response(
                ui.available_size().max(egui::vec2(1.0, 24.0)),
                Sense::click(),
            );
            if let Some(dragged) = rest.dnd_release_payload::<u64>() {
                actions.push(TreeAction::Reparent(self.acted_on(*dragged), None));
            }
            if rest.clicked() {
                let pick = Pick::from_modifiers(ui.input(|i| i.modifiers));
                actions.push(TreeAction::Click(pick, None));
            }
        });
        for action in actions {
            match action {
                TreeAction::Click(pick, id) => self.selection.click(pick, id),
                TreeAction::Reparent(children, parent) => self.reparent(&children, parent),
                TreeAction::Delete(ids) => self.delete(&ids),
                TreeAction::Duplicate(ids) => self.duplicate(&ids),
                TreeAction::CreateChild(id) => {
                    self.create("Entity", None, Some(id));
                }
            }
        }
    }

    /// The entities an action on `id` in the hierarchy applies to: the
    /// selection if `id` is part of it, and `id` alone otherwise.
    fn acted_on(&self, id: u64) -> Vec<u64> {
        if self.selection.contains(id) {
            selection::roots(&self.world, self.selection.ids())
        } else {
            vec![id]
        }
    }

    fn hierarchy_node(&self, ui: &mut Ui, entity: Entity, actions: &mut Vec<TreeAction>) {
        let Some(id) = self.world.get::<StableId>(entity).map(|s| s.0) else {
            return;
        };
        let label = entity_label(&self.world, entity, id);
        let children: Vec<Entity> = self
            .world
            .get::<Children>(entity)
            .map(|c| c.iter().collect())
            .unwrap_or_default();
        let selected = self.selection.contains(id);
        let primary = self.selection.primary() == Some(id) && self.selection.len() > 1;
        let show_label = |ui: &mut Ui, actions: &mut Vec<TreeAction>| {
            let text = if primary {
                RichText::new(label.as_str()).strong()
            } else {
                RichText::new(label.as_str())
            };
            let response = ui
                .selectable_label(selected, text)
                .interact(Sense::click_and_drag());
            if response.clicked() {
                let pick = Pick::from_modifiers(ui.input(|i| i.modifiers));
                actions.push(TreeAction::Click(pick, Some(id)));
            }
            if response.drag_started() {
                response.dnd_set_drag_payload(id);
            }
            if let Some(dragged) = response.dnd_release_payload::<u64>() {
                actions.push(TreeAction::Reparent(self.acted_on(*dragged), Some(id)));
            }
            response.context_menu(|ui| {
                let targets = self.acted_on(id);
                let many = if targets.len() > 1 {
                    format!(" {} entities", targets.len())
                } else {
                    String::new()
                };
                if ui.button("Add child").clicked() {
                    actions.push(TreeAction::CreateChild(id));
                }
                if ui.button(format!("Duplicate{many}")).clicked() {
                    actions.push(TreeAction::Duplicate(targets.clone()));
                }
                if ui.button("Move to top level").clicked() {
                    actions.push(TreeAction::Reparent(targets.clone(), None));
                }
                if ui.button(format!("Delete{many}")).clicked() {
                    actions.push(TreeAction::Delete(targets));
                }
            });
        };
        if children.is_empty() {
            ui.horizontal(|ui| {
                ui.add_space(18.0);
                show_label(ui, actions);
            });
        } else {
            let header_id = ui.make_persistent_id(("node", id));
            egui::collapsing_header::CollapsingState::load_with_default_open(
                ui.ctx(),
                header_id,
                true,
            )
            .show_header(ui, |ui| show_label(ui, actions))
            .body(|ui| {
                for child in children {
                    self.hierarchy_node(ui, child, actions);
                }
            });
        }
    }

    fn inspector(&mut self, ui: &mut Ui) {
        ui.strong("Inspector");
        ui.separator();
        let Some(id) = self.selection.primary() else {
            ui.weak("Select an entity in the hierarchy or the viewport.");
            return;
        };
        let Some(entity) = history::find(&self.world, id) else {
            self.selection.retain(|&s| s != id);
            return;
        };
        egui::ScrollArea::vertical().show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.weak(format!("ID {id}"));
            });
            if self.selection.len() > 1 {
                ui.weak(format!(
                    "{} entities selected; this is the last one picked.",
                    self.selection.len()
                ));
            }
            let names = self.registry.components_of(&self.world, entity);
            let mut remove = None;
            for name in &names {
                let Ok(Some(mut value)) = self.registry.get_value(&self.world, entity, name) else {
                    continue;
                };
                let header = egui::CollapsingHeader::new(short_name(name))
                    .id_salt(("component", id, *name))
                    .default_open(true);
                header.show(ui, |ui| {
                    let changed = match *name {
                        "tessaly::Transform" => edit_transform_value(ui, &mut value),
                        "tessaly::Parent" => {
                            ui.weak(parent_label(&self.world, &value));
                            false
                        }
                        _ => {
                            let enums = self
                                .registry
                                .enum_variants(name, &value)
                                .map(Enums::new)
                                .unwrap_or_else(|_| Enums::new(Vec::new()));
                            inspector::edit_value(ui, &mut value, &enums)
                        }
                    };
                    if changed {
                        self.set_component(id, name, &value);
                    }
                    if ui.small_button("Remove").clicked() {
                        remove = Some(*name);
                    }
                });
            }
            if let Some(name) = remove {
                self.change(
                    format!("Remove {}", short_name(name)),
                    &[id],
                    None,
                    |world, registry| {
                        if let Some(entity) = history::find(world, id) {
                            registry.remove(world, entity, name);
                        }
                    },
                );
            }
            ui.separator();
            let missing: Vec<&'static str> = self
                .registry
                .names()
                .filter(|n| !names.contains(n) && *n != "tessaly::Parent")
                .collect();
            ui.menu_button("Add component", |ui| {
                for name in missing {
                    if ui.button(short_name(name)).clicked() {
                        let mut result = Ok(());
                        self.change(
                            format!("Add {}", short_name(name)),
                            &[id],
                            None,
                            |world, registry| {
                                if let Some(entity) = history::find(world, id) {
                                    result = registry.insert_default(world, entity, name);
                                }
                            },
                        );
                        if let Err(err) = result {
                            self.error(format!("cannot add {name}: {err}"));
                        }
                    }
                }
            });
        });
    }

    /// The handles for the selection as the camera sees them now, or none.
    fn handles(&self, camera: &OrbitCamera, rect: egui::Rect) -> (Option<Frame>, Vec<HandleShape>) {
        let size = [rect.width(), rect.height()];
        let to_screen = |p: Vec3| {
            camera
                .project(p, size)
                .map(|[x, y]| rect.min + egui::vec2(x, y))
        };
        let view = camera.view();
        let frame = self.gizmo_frame(1.0).and_then(|frame| {
            // Axes of the same length on screen wherever the selection is.
            let center = to_screen(frame.pivot)?;
            let side = to_screen(frame.pivot + view.right)?;
            let per_unit = (side - center).length();
            (per_unit > 1e-4).then(|| Frame {
                size: gizmo::HANDLE_POINTS / per_unit,
                ..frame
            })
        });
        let mode = self.drag.as_ref().map_or(self.gizmo.mode, |d| d.mode);
        let handles = frame
            .map(|frame| gizmo::layout(mode, &frame, &view, to_screen))
            .unwrap_or_default();
        (frame, handles)
    }

    /// The bounds of a selected entity: its model's, or a small box at its
    /// position. The flag tells whether its model is still loading.
    fn selected_bounds(&self, info: &FrameInfo<'_>, entity: Entity) -> (Aabb, bool) {
        let model_bounds = info.models.entity_bounds(entity);
        let bounds = model_bounds.unwrap_or_else(|| {
            let center = gizmo::world_matrix(&self.world, entity).w_axis.truncate();
            Aabb {
                min: center - Vec3::splat(0.1),
                max: center + Vec3::splat(0.1),
            }
        });
        let loading = model_bounds.is_none()
            && self
                .world
                .get::<tessaly_render::Model>(entity)
                .is_some_and(|model| {
                    info.models
                        .errors()
                        .iter()
                        .all(|(p, _)| *p != model.path.as_str())
                });
        (bounds, loading)
    }

    /// The entities whose middle is inside `area` on screen.
    fn entities_in(
        &self,
        area: egui::Rect,
        info: &FrameInfo<'_>,
        to_screen: impl Fn(Vec3) -> Option<egui::Pos2>,
    ) -> Vec<u64> {
        let mut ids: Vec<u64> = self
            .world
            .query::<(Entity, &StableId)>()
            .into_iter()
            .filter(|&(entity, _)| {
                let middle = info.models.entity_bounds(entity).map_or_else(
                    || gizmo::world_matrix(&self.world, entity).w_axis.truncate(),
                    |bounds| bounds.center(),
                );
                to_screen(middle).is_some_and(|p| area.contains(p))
            })
            .map(|(_, id)| id.0)
            .collect();
        ids.sort_unstable();
        ids
    }

    fn viewport(&mut self, ui: &mut Ui, info: &FrameInfo<'_>) {
        let rect = ui.available_rect_before_wrap();
        let pixels_per_point = ui.ctx().pixels_per_point();
        self.viewport_size = [
            (rect.width() * pixels_per_point).round().max(1.0) as u32,
            (rect.height() * pixels_per_point).round().max(1.0) as u32,
        ];
        self.viewport_rect = rect;
        let response = ui.allocate_rect(rect, Sense::click_and_drag());
        ui.painter().image(
            egui::TextureId::User(VIEWPORT_TEXTURE),
            rect,
            egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
            Color32::WHITE,
        );
        let size = [rect.width(), rect.height()];
        if let Some(play) = &mut self.play {
            play.input.keys = if response.hovered() {
                ui.input(script_keys)
            } else {
                Default::default()
            };
        }
        if self.camera.handle_input(ui, &response, info.dt) {
            ui.ctx().request_repaint();
        }
        let camera = self.camera.clone();
        let to_screen = |p: Vec3| {
            camera
                .project(p, size)
                .map(|[x, y]| rect.min + egui::vec2(x, y))
        };
        let ray_at = |pos: egui::Pos2| {
            let local = pos - rect.min;
            camera.pointer_ray([local.x, local.y], size)
        };
        let (modifiers, escape, primary_down, latest) = ui.input(|i| {
            (
                i.modifiers,
                i.key_pressed(Key::Escape),
                i.pointer.primary_down(),
                i.pointer.latest_pos(),
            )
        });

        // Dragging a handle, or a box to select with.
        let (frame, handles) = self.handles(&camera, rect);
        if response.drag_started_by(PointerButton::Primary)
            && let Some(origin) = ui
                .input(|i| i.pointer.press_origin())
                .or(response.interact_pointer_pos())
        {
            match (frame, gizmo::hit(&handles, origin)) {
                (Some(frame), Some(handle)) => {
                    self.begin_drag(handle, frame, camera.view(), ray_at(origin));
                }
                _ => self.box_select = Some(origin),
            }
        }
        let released = response.drag_stopped() || !primary_down;
        if self.drag.is_some() {
            if escape {
                self.cancel_drag();
            } else {
                if let Some(pointer) = latest {
                    let snap = self.gizmo.snap || modifiers.command || modifiers.ctrl;
                    self.continue_drag(&ray_at(pointer), snap);
                }
                if released {
                    self.end_drag();
                }
            }
        }
        if let Some(start) = self.box_select {
            let area = egui::Rect::from_two_pos(start, latest.unwrap_or(start));
            if escape {
                self.box_select = None;
            } else if released {
                self.box_select = None;
                let ids = self.entities_in(area, info, to_screen);
                self.selection
                    .pick_many(Pick::from_modifiers(modifiers), &ids);
            } else {
                let painter = ui.painter_at(rect);
                painter.rect_filled(area, 0.0, Color32::from_white_alpha(20));
                painter.rect_stroke(
                    area,
                    0.0,
                    egui::Stroke::new(1.0, Color32::from_gray(220)),
                    egui::StrokeKind::Inside,
                );
            }
        }

        // Clicking picks; Ctrl toggles and Shift adds.
        if response.clicked_by(PointerButton::Primary)
            && let Some(pointer) = response.interact_pointer_pos()
            && gizmo::hit(&handles, pointer).is_none()
        {
            let (origin, direction) = {
                let ray = ray_at(pointer);
                (ray.origin, ray.direction)
            };
            let picked = info
                .models
                .pick(origin, direction)
                .and_then(|(entity, _)| self.world.get::<StableId>(entity))
                .map(|id| id.0);
            self.selection
                .click(Pick::from_modifiers(modifiers), picked);
        }

        // The outline of each selected entity, the primary one brightest.
        let painter = ui.painter_at(rect);
        let mut framed: Option<Aabb> = None;
        let mut loading = false;
        let primary = self.selection.primary();
        for &id in self.selection.ids().iter().rev().take(256) {
            let Some(entity) = history::find(&self.world, id) else {
                continue;
            };
            let (bounds, still_loading) = self.selected_bounds(info, entity);
            loading |= still_loading;
            framed = Some(framed.map_or(bounds, |f| f.union(bounds)));
            let stroke = if Some(id) == primary {
                egui::Stroke::new(1.5, SELECTED)
            } else {
                egui::Stroke::new(1.0, SELECTED.gamma_multiply(0.6))
            };
            for (a, b) in viewport::box_edges(&bounds) {
                if let (Some(a), Some(b)) = (to_screen(a), to_screen(b)) {
                    painter.line_segment([a, b], stroke);
                }
            }
        }
        if self.frame_selection {
            // Models load during the first frames: wait until they have
            // bounds.
            let bounds = match framed {
                Some(bounds) if !loading => Some(bounds),
                Some(_) => None,
                None => Some(info.models.bounds()).filter(|b| !b.is_empty()),
            };
            if let Some(bounds) = bounds {
                self.camera.frame(&bounds);
                self.frame_selection = false;
            }
        }

        // The handles, where the selection is after this frame's drag.
        let (_, handles) = self.handles(&self.camera, rect);
        let highlight = match &self.drag {
            Some(drag) => Some(drag.handle),
            None if self.box_select.is_none() => {
                response.hover_pos().and_then(|p| gizmo::hit(&handles, p))
            }
            None => None,
        };
        gizmo::paint(&painter, &handles, highlight);
        if let Some(drag) = &self.drag
            && let (Some(delta), Some(pointer)) = (&drag.delta, latest)
        {
            let text = format!("{} {}", drag.mode.verb(), describe_delta(delta));
            let galley =
                painter.layout_no_wrap(text, egui::FontId::monospace(12.0), Color32::WHITE);
            let at = pointer + egui::vec2(18.0, 14.0);
            painter.rect_filled(
                egui::Rect::from_min_size(at, galley.size()).expand(3.0),
                3.0,
                Color32::from_black_alpha(170),
            );
            painter.galley(at, galley, Color32::WHITE);
        }

        self.gizmo_toolbar(ui, rect);
        let hint = painter.layout_no_wrap(
            "Click: select (Ctrl toggles, Shift adds) · Left drag: box select or handles · W/E/R: move/rotate/scale · X: world/local · Ctrl: snap · Esc: cancel\nRight drag: orbit · Middle or Shift+right drag: pan · Wheel: zoom · Right drag + WASDQE: fly · F: frame"
                .to_owned(),
            egui::FontId::proportional(12.0),
            Color32::from_gray(230),
        );
        let origin = rect.left_bottom() + egui::vec2(8.0, -6.0 - hint.size().y);
        painter.rect_filled(
            egui::Rect::from_min_size(origin, hint.size()).expand(4.0),
            4.0,
            Color32::from_black_alpha(150),
        );
        painter.galley(origin, hint, Color32::from_gray(230));
    }

    /// The buttons for the handles' mode, axes and snapping, over the
    /// viewport's top left corner.
    fn gizmo_toolbar(&mut self, ui: &Ui, rect: egui::Rect) {
        egui::Area::new(ui.scope_id().with("gizmo toolbar"))
            .order(egui::Order::Middle)
            .fixed_pos(rect.left_top() + egui::vec2(8.0, 8.0))
            .show(ui.ctx(), |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        for mode in [Mode::Translate, Mode::Rotate, Mode::Scale] {
                            ui.selectable_value(&mut self.gizmo.mode, mode, mode.label());
                        }
                        ui.separator();
                        let space = match self.gizmo.space {
                            Space::World => "World (X)",
                            Space::Local => "Local (X)",
                        };
                        if ui
                            .button(space)
                            .on_hover_text(
                                "Handles along the world's axes or the selection's own. \
                                 Scaling always uses the selection's own.",
                            )
                            .clicked()
                        {
                            self.gizmo.space = match self.gizmo.space {
                                Space::World => Space::Local,
                                Space::Local => Space::World,
                            };
                        }
                        ui.toggle_value(&mut self.gizmo.snap, "Snap").on_hover_text(
                            "Snap to 0.25 units, 15° and steps of 0.1 in scale. \
                             Holding Ctrl while dragging snaps too.",
                        );
                    });
                });
            });
    }

    fn save_as_window(&mut self, ui: &mut Ui) {
        let Some(mut path) = self.save_as.take() else {
            return;
        };
        let mut open = true;
        let mut done = false;
        egui::Window::new("Save as")
            .collapsible(false)
            .resizable(false)
            .open(&mut open)
            .show(ui.ctx(), |ui| {
                ui.label("Path in the project:");
                let edit = ui.text_edit_singleline(&mut path);
                let enter = edit.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                if ui.button("Save").clicked() || enter {
                    done = true;
                }
            });
        if done {
            let mut path = path.trim().replace('\\', "/");
            if !path.ends_with(SCENE_EXTENSION) {
                path.push_str(SCENE_EXTENSION);
            }
            if path.contains("..") || Path::new(&path).is_absolute() {
                self.error("the scene must be inside the project");
                self.save_as = Some(path);
            } else {
                self.save(&path);
            }
        } else if open {
            self.save_as = Some(path);
        }
    }
}

enum TreeAction {
    Click(Pick, Option<u64>),
    Reparent(Vec<u64>, Option<u64>),
    Delete(Vec<u64>),
    Duplicate(Vec<u64>),
    CreateChild(u64),
}

/// Sets the transforms of the entities in `starts` to `delta` applied
/// around `pivot`.
fn set_transforms(world: &mut World, starts: &[Start], delta: &Delta, pivot: Vec3) {
    for start in starts {
        if let Some(entity) = history::find(world, start.id) {
            let _ = world.insert(entity, gizmo::apply(start, delta, pivot));
        }
    }
}

/// A short description of a change, shown while dragging.
fn describe_delta(delta: &Delta) -> String {
    match delta {
        Delta::Translate(v) => format!("{:+.2}, {:+.2}, {:+.2}", v.x, v.y, v.z),
        Delta::Rotate(q) => format!("{:+.1}°", q.to_axis_angle().1.to_degrees()),
        Delta::Scale { factors: f, .. } => format!("×{:.2}, {:.2}, {:.2}", f.x, f.y, f.z),
    }
}

/// The part of a registered name after the last `::`.
fn short_name(name: &str) -> &str {
    name.rsplit("::").next().unwrap_or(name)
}

fn entity_label(world: &World, entity: Entity, id: u64) -> String {
    match world.get::<Name>(entity) {
        Some(name) if !name.as_str().is_empty() => name.to_string(),
        _ => format!("Entity {id}"),
    }
}

fn parent_label(world: &World, value: &Value) -> String {
    match value {
        Value::U64(id) => match history::find(world, *id) {
            Some(entity) => format!("Child of {}", entity_label(world, entity, *id)),
            None => format!("Child of entity {id}"),
        },
        _ => "Child of an entity outside the world".to_owned(),
    }
}

/// Edits a transform value with angles for its rotation.
fn edit_transform_value(ui: &mut Ui, value: &mut Value) -> bool {
    let Ok(mut transform) = reflect::from_value::<Transform>(value) else {
        return false;
    };
    if !inspector::edit_transform(ui, &mut transform) {
        return false;
    }
    match reflect::to_value(&transform) {
        Ok(new) => {
            *value = new;
            true
        }
        Err(_) => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gizmo::tests::same_rotation;

    fn editor() -> (Editor, PathBuf) {
        let dir = std::env::temp_dir().join(format!(
            "tessaly-editor-test-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        (Editor::new(dir.clone()), dir)
    }

    #[test]
    fn created_entities_save_and_open() {
        let (mut editor, dir) = editor();
        let parent = editor.create("Cube", Some("builtin:cube"), None);
        let child = editor.create("Child", None, Some(parent));
        assert!(editor.is_dirty());
        editor.save("scenes/test.scene.ron");
        assert!(!editor.is_dirty());
        assert!(dir.join("scenes/test.scene.ron").is_file());

        editor.new_world();
        assert!(history::find(&editor.world, parent).is_none());
        editor.open("scenes/test.scene.ron");
        let (parent, child) = (
            history::find(&editor.world, parent).unwrap(),
            history::find(&editor.world, child).unwrap(),
        );
        assert_eq!(
            editor.world.get::<Parent>(child).map(Parent::get),
            Some(parent)
        );
        assert_eq!(
            editor.world.get::<Model>(parent).map(|m| m.path.as_str()),
            Some("builtin:cube")
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn delete_duplicate_and_reparent_undo() {
        let (mut editor, dir) = editor();
        let a = editor.create("A", None, None);
        let b = editor.create("B", None, Some(a));
        editor.duplicate(&[a]);
        let copy = editor.selection.primary().unwrap();
        assert_ne!(copy, a);
        let copy_entity = history::find(&editor.world, copy).unwrap();
        let copy_children = editor.world.get::<Children>(copy_entity).unwrap();
        assert_eq!(copy_children.as_slice().len(), 1);
        assert_ne!(
            copy_children.as_slice()[0],
            history::find(&editor.world, b).unwrap()
        );

        editor.reparent(&[b], None);
        assert!(
            !editor
                .world
                .has::<Parent>(history::find(&editor.world, b).unwrap())
        );
        editor.undo();
        assert!(
            editor
                .world
                .has::<Parent>(history::find(&editor.world, b).unwrap())
        );

        editor.delete(&[a]);
        assert!(history::find(&editor.world, a).is_none());
        assert!(history::find(&editor.world, b).is_none());
        editor.undo();
        assert!(history::find(&editor.world, b).is_some());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn components_are_edited_added_and_removed() {
        let (mut editor, dir) = editor();
        let id = editor.create("Box", Some("builtin:cube"), None);
        editor.change("add body", &[id], None, |world, registry| {
            let entity = history::find(world, id).unwrap();
            registry
                .insert_default(world, entity, "tessaly::RigidBody")
                .unwrap();
        });
        let entity = history::find(&editor.world, id).unwrap();
        let mut name = editor
            .registry
            .get_value(&editor.world, entity, "tessaly::Name")
            .unwrap()
            .unwrap();
        if let Value::Struct {
            fields: reflect::Fields::Newtype(inner),
            ..
        } = &mut name
        {
            **inner = Value::String("Crate".to_owned());
        }
        editor.set_component(id, "tessaly::Name", &name);
        assert_eq!(editor.world.get::<Name>(entity).unwrap().as_str(), "Crate");
        editor.undo();
        assert_eq!(editor.world.get::<Name>(entity).unwrap().as_str(), "Box");
        editor.undo();
        assert!(!editor.world.has::<tessaly_physics::RigidBody>(entity));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn playing_runs_physics_and_stop_restores() {
        let (mut editor, dir) = editor();
        let id = editor.create("Ball", Some("builtin:sphere"), None);
        editor.change("make dynamic", &[id], None, |world, registry| {
            let entity = history::find(world, id).unwrap();
            registry
                .insert_default(world, entity, "tessaly::RigidBody")
                .unwrap();
            registry
                .insert_default(world, entity, "tessaly::Collider")
                .unwrap();
        });
        let start = editor
            .world
            .get::<Transform>(history::find(&editor.world, id).unwrap())
            .unwrap()
            .translation;
        editor.play();
        for _ in 0..30 {
            editor.update(1.0 / 60.0);
        }
        let fallen = editor
            .world
            .get::<Transform>(history::find(&editor.world, id).unwrap())
            .unwrap()
            .translation;
        assert!(fallen.y < start.y - 0.1, "{fallen} vs {start}");
        editor.stop();
        let back = editor
            .world
            .get::<Transform>(history::find(&editor.world, id).unwrap())
            .unwrap()
            .translation;
        assert_eq!(back, start);
        assert!(editor.world.resource::<Physics>().is_none());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn the_interface_runs_headless() {
        let (mut editor, dir) = editor();
        editor.create("Cube", Some("builtin:cube"), None);
        let models = Models::new(dir.clone());
        let ctx = egui::Context::default();
        let info = FrameInfo {
            models: &models,
            dt: 1.0 / 60.0,
            stats: String::new(),
        };
        let input = || egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1280.0, 720.0),
            )),
            ..egui::RawInput::default()
        };
        for _ in 0..3 {
            let mut output = ctx.run_ui(input(), |ui| editor.ui(ui, &info));
            output.textures_delta.clear();
        }
        assert!(editor.viewport_size[0] > 100 && editor.viewport_size[1] > 100);
        let _ = std::fs::remove_dir_all(dir);
    }

    /// Places the entity with stable ID `id`, as one undo step.
    fn place(editor: &mut Editor, id: u64, translation: Vec3) {
        editor.change("place", &[id], None, |world, _| {
            let entity = history::find(world, id).unwrap();
            world
                .insert(entity, Transform::from_translation(translation))
                .unwrap();
        });
    }

    fn local(editor: &Editor, id: u64) -> Transform {
        *editor
            .world
            .get::<Transform>(history::find(&editor.world, id).unwrap())
            .unwrap()
    }

    fn near(a: Vec3, b: Vec3) -> bool {
        (a - b).length() < 1e-4
    }

    #[test]
    fn a_multi_entity_rotation_is_one_undo_step() {
        let (mut editor, dir) = editor();
        let a = editor.create("A", None, None);
        let b = editor.create("B", None, None);
        let c = editor.create("C", None, Some(a));
        place(&mut editor, a, Vec3::new(-1.0, 0.0, 0.0));
        place(&mut editor, b, Vec3::new(1.0, 0.0, 0.0));
        place(&mut editor, c, Vec3::new(1.0, 0.0, 0.0));
        let before = editor.scene_text().unwrap();
        // C is A's child, at the origin: the pivot is the origin.
        editor.selection.set_all(&[a, c, b]);
        let frame = editor.gizmo_frame(1.0).unwrap();
        assert!(near(frame.pivot, Vec3::ZERO), "{}", frame.pivot);

        let quarter = Quat::from_rotation_y(std::f32::consts::FRAC_PI_2);
        editor.transform_selection(&Delta::Rotate(quarter));
        assert!(near(
            local(&editor, a).translation,
            Vec3::new(0.0, 0.0, 1.0)
        ));
        assert!(near(
            local(&editor, b).translation,
            Vec3::new(0.0, 0.0, -1.0)
        ));
        // C moves with its parent: its own transform does not change.
        assert_eq!(local(&editor, c).translation, Vec3::new(1.0, 0.0, 0.0));
        assert!(same_rotation(local(&editor, b).rotation, quarter));
        assert_eq!(editor.history.undo_label(), Some("Rotate"));

        let after = editor.scene_text().unwrap();
        editor.undo();
        assert_eq!(editor.scene_text().unwrap(), before);
        editor.redo();
        assert_eq!(editor.scene_text().unwrap(), after);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_handle_drag_is_one_undo_step_and_escape_cancels() {
        let (mut editor, dir) = editor();
        let a = editor.create("A", None, None);
        let b = editor.create("B", None, None);
        place(&mut editor, b, Vec3::new(2.0, 0.0, 0.0));
        editor.selection.set_all(&[a, b]);
        let frame = editor.gizmo_frame(1.0).unwrap();
        let view = gizmo::View {
            forward: Vec3::NEG_Z,
            right: Vec3::X,
            up: Vec3::Y,
        };
        let ray = |x: f32| Ray {
            origin: Vec3::new(x, 0.0, 10.0),
            direction: Vec3::NEG_Z,
        };
        let undo_steps = |editor: &mut Editor| {
            let mut steps = 0;
            while editor.history.undo_label().is_some() {
                editor.undo();
                steps += 1;
            }
            steps
        };

        editor.begin_drag(Handle::Axis(0), frame, view, ray(1.0));
        for step in 1..=5 {
            editor.continue_drag(&ray(1.0 + step as f32 * 0.3), true);
        }
        editor.end_drag();
        // 1.5 snaps to 1.5; both move by it, in one step.
        assert_eq!(local(&editor, a).translation, Vec3::new(1.5, 0.0, 0.0));
        assert_eq!(local(&editor, b).translation, Vec3::new(3.5, 0.0, 0.0));
        assert_eq!(editor.history.undo_label(), Some("Move"));
        editor.undo();
        assert_eq!(local(&editor, a).translation, Vec3::ZERO);
        assert_eq!(local(&editor, b).translation, Vec3::new(2.0, 0.0, 0.0));
        editor.redo();

        // A cancelled drag leaves nothing behind.
        editor.begin_drag(Handle::Axis(0), frame, view, ray(1.0));
        editor.continue_drag(&ray(4.0), false);
        assert!(editor.is_dragging());
        editor.cancel_drag();
        assert!(!editor.is_dragging());
        assert_eq!(local(&editor, a).translation, Vec3::new(1.5, 0.0, 0.0));
        // Redo, then create, create, place: four steps.
        assert_eq!(undo_steps(&mut editor), 4);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn delete_and_duplicate_act_on_the_whole_selection() {
        let (mut editor, dir) = editor();
        let a = editor.create("A", None, None);
        let child = editor.create("Child", None, Some(a));
        let b = editor.create("B", None, None);
        let c = editor.create("C", None, None);
        editor.selection.set_all(&[a, child, b]);

        editor.duplicate(editor.selection.ids().to_vec().as_slice());
        assert_eq!(editor.world.len(), 7, "A, its child and B are copied");
        let copies = editor.selection.ids().to_vec();
        assert_eq!(copies.len(), 2, "the copies of A and B are selected");
        assert!(copies.iter().all(|id| ![a, child, b, c].contains(id)));
        assert_eq!(editor.history.undo_label(), Some("Duplicate 2 entities"));

        editor.selection.set_all(&[a, b]);
        editor.delete(&[a, b]);
        assert!(editor.selection.is_empty());
        assert_eq!(editor.world.len(), 4, "A, its child and B are gone");
        assert!(history::find(&editor.world, c).is_some());
        editor.undo();
        assert_eq!(editor.world.len(), 7);
        let child_entity = history::find(&editor.world, child).unwrap();
        assert_eq!(
            editor.world.get::<Parent>(child_entity).map(Parent::get),
            history::find(&editor.world, a)
        );

        editor.reparent(&[b, c], Some(a));
        assert!(
            editor
                .world
                .has::<Parent>(history::find(&editor.world, c).unwrap())
        );
        editor.undo();
        assert!(
            !editor
                .world
                .has::<Parent>(history::find(&editor.world, c).unwrap())
        );

        // The copy of B has its name too.
        assert!(editor.select_names(&["B", "C"]).is_ok());
        assert_eq!(editor.selection.len(), 3);
        assert_eq!(editor.selection.ids()[0], b);
        assert_eq!(editor.selection.primary(), Some(c));
        assert!(editor.select_names(&["nobody"]).is_err());
        editor.select_all();
        assert_eq!(editor.selection.len(), 7);
        let _ = std::fs::remove_dir_all(dir);
    }

    /// Runs one frame of the interface with `events`.
    fn frame(editor: &mut Editor, ctx: &egui::Context, models: &Models, events: Vec<egui::Event>) {
        let info = FrameInfo {
            models,
            dt: 1.0 / 60.0,
            stats: String::new(),
        };
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1280.0, 720.0),
            )),
            events,
            ..egui::RawInput::default()
        };
        let mut output = ctx.run_ui(input, |ui| editor.ui(ui, &info));
        output.textures_delta.clear();
    }

    #[test]
    fn dragging_a_handle_with_the_pointer_moves_the_selection() {
        let (mut editor, dir) = editor();
        let a = editor.create("A", None, None);
        let b = editor.create("B", None, None);
        place(&mut editor, b, Vec3::new(2.0, 0.0, 0.0));
        editor.selection.set_all(&[a, b]);
        let models = Models::new(dir.clone());
        let ctx = egui::Context::default();
        for _ in 0..2 {
            frame(&mut editor, &ctx, &models, Vec::new());
        }
        // Every mode lays its handles out.
        for mode in [Mode::Rotate, Mode::Scale, Mode::Translate] {
            editor.gizmo.mode = mode;
            let (_, handles) = editor.handles(&editor.camera, editor.viewport_rect);
            assert!(handles.len() >= 4, "{mode:?}: {}", handles.len());
        }
        let (_, handles) = editor.handles(&editor.camera, editor.viewport_rect);
        let x_axis = handles
            .iter()
            .find(|h| h.handle == Handle::Axis(0))
            .expect("the X axis is visible");
        let gizmo::Shape::Segment([start, end]) = x_axis.shapes[0] else {
            panic!("{:?}", x_axis.shapes);
        };
        let grab = start + (end - start) * 0.5;
        let along = (end - start).normalized();
        let pointer = |pos: egui::Pos2, pressed: Option<bool>| match pressed {
            None => egui::Event::PointerMoved(pos),
            Some(pressed) => egui::Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            },
        };
        frame(&mut editor, &ctx, &models, vec![pointer(grab, None)]);
        frame(&mut editor, &ctx, &models, vec![pointer(grab, Some(true))]);
        for step in 1..=4 {
            let pos = grab + along * (15.0 * step as f32);
            frame(&mut editor, &ctx, &models, vec![pointer(pos, None)]);
        }
        assert!(editor.is_dragging());
        let end_pos = grab + along * 60.0;
        frame(
            &mut editor,
            &ctx,
            &models,
            vec![pointer(end_pos, Some(false))],
        );
        assert!(!editor.is_dragging());

        let (ta, tb) = (local(&editor, a).translation, local(&editor, b).translation);
        assert!(ta.x > 0.1, "A moved along X: {ta}");
        assert!(near(tb - ta, Vec3::new(2.0, 0.0, 0.0)), "{ta} {tb}");
        assert_eq!((ta.y, ta.z), (0.0, 0.0));
        assert_eq!(editor.history.undo_label(), Some("Move"));
        editor.undo();
        assert_eq!(local(&editor, a).translation, Vec3::ZERO);
        let _ = std::fs::remove_dir_all(dir);
    }

    /// A windmill: a tower with four sails on a hub, and a "spin"
    /// animation that turns the hub once every four seconds.
    fn windmill() -> tessaly_assets::SceneData {
        use tessaly_assets::{
            AnimatedProperty, AnimationData, ChannelData, Interpolation, MaterialData, NodeData,
            SceneData, shapes,
        };
        use tessaly_math::Quat;

        let mut scene = SceneData::default();
        for (name, color) in [
            ("wood", [0.55, 0.38, 0.22, 1.0]),
            ("sail", [0.92, 0.9, 0.84, 1.0]),
        ] {
            scene.materials.push(MaterialData {
                name: name.to_owned(),
                base_color: color,
                metallic: 0.0,
                roughness: 0.7,
                ..MaterialData::default()
            });
        }
        scene.meshes.push(shapes::cylinder(0.35, 3.0, 24, 1.0, 0));
        scene
            .meshes
            .push(shapes::cuboid(Vec3::new(0.15, 0.15, 0.2), 1.0, 0));
        scene
            .meshes
            .push(shapes::cuboid(Vec3::new(0.16, 0.95, 0.02), 1.0, 1));
        let node =
            |name: &str, parent: Option<u32>, transform: Transform, mesh: Option<u32>| NodeData {
                name: name.to_owned(),
                parent,
                transform,
                mesh,
                skin: None,
            };
        scene.nodes.push(node(
            "tower",
            None,
            Transform::from_translation(Vec3::new(0.0, 1.5, 0.0)),
            Some(0),
        ));
        scene.nodes.push(node(
            "hub",
            Some(0),
            Transform::from_translation(Vec3::new(0.0, 1.3, 0.45)),
            Some(1),
        ));
        for i in 0..4 {
            let angle = i as f32 * std::f32::consts::FRAC_PI_2;
            let rotation = Quat::from_rotation_z(angle);
            scene.nodes.push(node(
                &format!("sail {}", i + 1),
                Some(1),
                Transform {
                    translation: rotation * Vec3::new(0.0, 1.1, 0.1),
                    rotation,
                    scale: Vec3::ONE,
                },
                Some(2),
            ));
        }
        // A quarter turn per second: keys less than half a turn apart.
        let times: Vec<f32> = (0..=4).map(|k| k as f32).collect();
        let values = times
            .iter()
            .map(|&t| Quat::from_rotation_z(-t * std::f32::consts::FRAC_PI_2).to_array())
            .collect();
        scene.animations.push(AnimationData {
            name: "spin".to_owned(),
            duration: 4.0,
            channels: vec![ChannelData {
                node: 1,
                property: AnimatedProperty::Rotation,
                interpolation: Interpolation::Linear,
                times,
                values,
            }],
        });
        scene
    }

    /// The demo project in `apps/editor/demo`.
    fn demo_dir() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("demo")
    }

    /// Writes `demo/scenes/demo.scene.ron`. Run it after changing the demo:
    /// `cargo test -p tessaly_editor -- --ignored write_demo_scene`.
    #[test]
    #[ignore = "writes the demo scene"]
    fn write_demo_scene() {
        use tessaly_physics::{Collider, RigidBody};

        let placed = |translation, scale| Transform {
            translation,
            scale,
            ..Transform::IDENTITY
        };
        // One second of a low hum, whole cycles so it loops without a click.
        let rate = 22_050;
        let samples: Vec<f32> = (0..rate)
            .map(|i| {
                let t = i as f32 / rate as f32 * std::f32::consts::TAU;
                0.3 * (110.0 * t).sin() + 0.12 * (220.0 * t).sin() + 0.05 * (330.0 * t).sin()
            })
            .collect();
        let sounds = demo_dir().join("sounds");
        std::fs::create_dir_all(&sounds).unwrap();
        let wav = tessaly_audio::Sound::from_samples(rate, 1, samples).to_wav();
        std::fs::write(sounds.join("hum.wav"), wav).unwrap();
        let models = demo_dir().join("models");
        std::fs::create_dir_all(&models).unwrap();
        std::fs::write(
            models.join("windmill.tscene"),
            tessaly_assets::write_scene(&windmill()),
        )
        .unwrap();

        let mut editor = Editor::new(demo_dir());
        let ground = editor.create("Ground", Some("builtin:plane"), None);
        let mut boxes = Vec::new();
        for (i, (x, y)) in [(0.0, 0.5), (1.1, 0.5), (0.55, 1.5)]
            .into_iter()
            .enumerate()
        {
            boxes.push((
                editor.create(&format!("Crate {}", i + 1), Some("builtin:cube"), None),
                x,
                y,
            ));
        }
        let ball = editor.create("Ball", Some("builtin:sphere"), None);
        let pillar = editor.create("Pillar", Some("builtin:cylinder"), None);
        let lamp = editor.create("Lamp", Some("builtin:sphere"), Some(pillar));
        let windmill = editor.create("Windmill", Some("models/windmill.tscene"), None);
        editor.change(
            "set up",
            &[ground, ball, pillar, lamp, windmill],
            None,
            |world, _| {
                let set = |world: &mut World, id: u64, transform: Transform| {
                    let entity = history::find(world, id).unwrap();
                    world.insert(entity, transform).unwrap();
                    entity
                };
                let ground = set(
                    world,
                    ground,
                    placed(Vec3::ZERO, Vec3::new(10.0, 1.0, 10.0)),
                );
                world.insert(ground, RigidBody::fixed()).unwrap();
                world
                    .insert(ground, Collider::cuboid(0.5, 0.01, 0.5))
                    .unwrap();
                let ball = set(
                    world,
                    ball,
                    Transform::from_translation(Vec3::new(-1.5, 4.0, 0.3)).with_scale(0.8),
                );
                world
                    .insert(ball, RigidBody::dynamic().with_restitution(0.5))
                    .unwrap();
                world.insert(ball, Collider::sphere(0.5)).unwrap();
                world
                    .insert(ball, Script::new("scripts/bouncer.wasm"))
                    .unwrap();
                let pillar = set(
                    world,
                    pillar,
                    placed(Vec3::new(3.0, 1.0, -1.0), Vec3::new(0.6, 2.0, 0.6)),
                );
                world.insert(pillar, RigidBody::fixed()).unwrap();
                world
                    .insert(
                        pillar,
                        Collider::Cylinder {
                            half_height: 0.5,
                            radius: 0.5,
                        },
                    )
                    .unwrap();
                let lamp = set(
                    world,
                    lamp,
                    placed(Vec3::new(0.0, 0.65, 0.0), Vec3::new(1.2, 0.3, 1.2)),
                );
                world
                    .insert(lamp, Script::new("scripts/spinner.wasm"))
                    .unwrap();
                let hum = AudioSource {
                    min_distance: 2.0,
                    max_distance: 30.0,
                    ..AudioSource::new("sounds/hum.wav")
                        .looping()
                        .with_volume(0.5)
                };
                world.insert(lamp, hum).unwrap();
                let windmill = set(
                    world,
                    windmill,
                    Transform::from_translation(Vec3::new(0.5, 0.0, -4.0)),
                );
                world
                    .insert(windmill, tessaly_anim::AnimationPlayer::new("spin"))
                    .unwrap();
            },
        );
        let ids: Vec<u64> = boxes.iter().map(|b| b.0).collect();
        editor.change("crates", &ids, None, |world, _| {
            for &(id, x, y) in &boxes {
                let entity = history::find(world, id).unwrap();
                world
                    .insert(entity, Transform::from_translation(Vec3::new(x, y, 0.0)))
                    .unwrap();
                world.insert(entity, RigidBody::dynamic()).unwrap();
                world
                    .insert(entity, Collider::cuboid(0.5, 0.5, 0.5))
                    .unwrap();
            }
        });
        editor.save("scenes/demo.scene.ron");
    }

    #[test]
    fn the_demo_scene_opens_and_plays() {
        let mut editor = Editor::new(demo_dir());
        editor.audio_device = false;
        editor.open("scenes/demo.scene.ron");
        assert_eq!(editor.world.len(), 8, "the demo scene has eight entities");
        let id = |editor: &Editor, name: &str| {
            editor
                .world
                .query::<(&Name, &StableId)>()
                .into_iter()
                .find(|(n, _)| n.as_str() == name)
                .map(|(_, id)| id.0)
                .unwrap()
        };
        let (ball, lamp) = (id(&editor, "Ball"), id(&editor, "Lamp"));
        let transform = |editor: &Editor, id: u64| {
            *editor
                .world
                .get::<Transform>(history::find(&editor.world, id).unwrap())
                .unwrap()
        };
        let start = transform(&editor, ball).translation;
        editor.play();
        let mut heights = Vec::new();
        for _ in 0..180 {
            editor.update(1.0 / 60.0);
            heights.push(transform(&editor, ball).translation.y);
        }
        assert!(
            editor.script_errors().is_empty(),
            "{:?}",
            editor.script_errors()
        );
        let audio = editor.world.resource::<Audio>().unwrap();
        assert!(audio.errors().is_empty(), "{:?}", audio.errors());
        // The ball falls, and its script kicks it up when it lands.
        let (lowest, at) = heights
            .iter()
            .enumerate()
            .map(|(i, &y)| (y, i))
            .fold((f32::MAX, 0), |a, b| if b.0 < a.0 { b } else { a });
        assert!(lowest < start.y - 2.0 && lowest > 0.0, "{heights:?}");
        assert!(
            heights[at..].iter().any(|&y| y > lowest + 0.3),
            "the ball bounces: {heights:?}"
        );
        // The windmill turns.
        let windmill = history::find(&editor.world, id(&editor, "Windmill")).unwrap();
        let player = editor
            .world
            .get::<tessaly_anim::AnimationPlayer>(windmill)
            .unwrap();
        assert!((player.time - 3.0).abs() < 1e-3, "{}", player.time);
        // The lamp's script spins it.
        assert_ne!(
            transform(&editor, lamp).rotation,
            tessaly_math::Quat::IDENTITY
        );
        editor.stop();
        assert!(!editor.is_dirty());
        assert_eq!(
            transform(&editor, lamp).rotation,
            tessaly_math::Quat::IDENTITY
        );
    }

    #[test]
    fn the_demo_scripts_are_the_compiled_ones() {
        let compiled = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../crates/tessaly_script/scripts/compiled");
        for script in ["bouncer.wasm", "spinner.wasm"] {
            assert!(
                std::fs::read(demo_dir().join("scripts").join(script)).unwrap()
                    == std::fs::read(compiled.join(script)).unwrap(),
                "copy {script} from crates/tessaly_script/scripts/compiled to                  apps/editor/demo/scripts"
            );
        }
    }

    #[test]
    fn relative_paths_use_forward_slashes() {
        let root = Path::new("project");
        assert_eq!(
            relative_path(root, &root.join("a").join("b.gltf")).as_deref(),
            Some("a/b.gltf")
        );
        assert_eq!(relative_path(root, Path::new("elsewhere/c.gltf")), None);
        assert_eq!(short_name("tessaly::Transform"), "Transform");
    }
}
