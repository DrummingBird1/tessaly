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
use tessaly_math::{Aabb, Transform, Vec3};
use tessaly_physics::{CollisionEvent, Physics, PhysicsSettings, step_physics};
use tessaly_render::Models;
use tessaly_render::model::{BUILTIN_MODELS, Model};
use tessaly_script::{Script, ScriptHost, ScriptInput};

use crate::history::{self, Change, History};
use crate::inspector::{self, Enums};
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
    /// The stable ID of the selected entity.
    pub selection: Option<u64>,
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
    frame_selection: bool,
    requests: Vec<Request>,
    /// The selection in the previous frame.
    last_selection: Option<u64>,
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
            selection: None,
            scene_path: None,
            saved_version: 0,
            camera: OrbitCamera::default(),
            play: None,
            status: None,
            assets: AssetList::default(),
            save_as: None,
            viewport_size: [1, 1],
            frame_selection: false,
            requests: Vec::new(),
            last_selection: None,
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
        self.selection = Some(id);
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

    /// Deletes an entity and its children.
    pub fn delete(&mut self, id: u64) {
        let ids = self.subtree(id);
        self.change("Delete", &ids, None, |world, _| {
            if let Some(entity) = history::find(world, id) {
                world.despawn_recursive(entity);
            }
        });
        if self.selection.is_some_and(|s| ids.contains(&s)) {
            self.selection = None;
        }
    }

    /// Copies an entity and its children next to it, and selects the copy.
    pub fn duplicate(&mut self, id: u64) {
        let ids = self.subtree(id);
        let first_new = history::next_id(&self.world);
        let new_ids: Vec<u64> = (first_new..first_new + ids.len() as u64).collect();
        let states: Vec<_> = ids
            .iter()
            .map(|&old| history::capture(&self.world, &self.registry, old))
            .collect();
        // References inside the copied entities point to the copies.
        let remap = |value: &Value, name: &str| -> Value {
            match (name, value) {
                ("tessaly::Parent", Value::U64(parent)) => ids
                    .iter()
                    .position(|old| old == parent)
                    .map_or_else(|| value.clone(), |i| Value::U64(new_ids[i])),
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
        self.change("Duplicate", &new_ids, None, |world, registry| {
            history::apply(world, registry, &copies);
        });
        self.selection = Some(first_new);
    }

    /// Moves `child` under `parent`, or to the top level.
    pub fn reparent(&mut self, child: u64, parent: Option<u64>) {
        if parent == Some(child) {
            return;
        }
        self.change("Move in hierarchy", &[child], None, |world, _| {
            let Some(entity) = history::find(world, child) else {
                return;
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
        });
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
        self.selection = None;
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
        self.selection = None;
        self.frame_selection = true;
        self.message(format!("opened {path}"));
    }

    /// Saves the world to a scene file, relative to the project.
    pub fn save(&mut self, path: &str) {
        if self.play.is_some() {
            return self.error("stop playing before saving");
        }
        let text = match self.world.save_scene(&self.registry) {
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
            self.last_selection = self.selection;
        }
    }

    fn shortcuts(&mut self, ui: &mut Ui) {
        let typing = ui.ctx().egui_wants_keyboard_input();
        let (undo, redo, save, duplicate, delete, frame) = ui.input_mut(|i| {
            (
                i.consume_shortcut(&UNDO),
                i.consume_shortcut(&REDO_SHIFT) || i.consume_shortcut(&REDO),
                i.consume_shortcut(&SAVE),
                i.consume_shortcut(&DUPLICATE),
                !typing && i.key_pressed(Key::Delete),
                !typing && i.key_pressed(Key::F) && i.modifiers.is_none(),
            )
        });
        if undo && !typing {
            self.undo();
        }
        if redo && !typing {
            self.redo();
        }
        if save {
            self.save_or_ask();
        }
        if let Some(id) = self.selection {
            if duplicate {
                self.duplicate(id);
            }
            if delete {
                self.delete(id);
            }
        }
        if frame {
            self.frame_selection = true;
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
                let selected = self.selection;
                if ui
                    .add_enabled(selected.is_some(), egui::Button::new("Duplicate"))
                    .clicked()
                    && let Some(id) = selected
                {
                    self.duplicate(id);
                }
                if ui
                    .add_enabled(selected.is_some(), egui::Button::new("Delete"))
                    .clicked()
                    && let Some(id) = selected
                {
                    self.delete(id);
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
                    let selected = self.selection;
                    let response = ui
                        .add_enabled(selected.is_some(), egui::Button::new(path.as_str()))
                        .on_hover_text("Click to add to the selected entity")
                        .on_disabled_hover_text("Select an entity to add this file to it");
                    if response.clicked()
                        && let Some(id) = selected
                    {
                        let is_script = path.ends_with(".wasm");
                        let path = path.clone();
                        let label = if is_script { "Add script" } else { "Add sound" };
                        self.change(label, &[id], None, |world, _| {
                            if let Some(entity) = history::find(world, id) {
                                let _ = if is_script {
                                    world.insert(entity, Script::new(path))
                                } else {
                                    world.insert(entity, AudioSource::new(path).looping())
                                };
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
                actions.push(TreeAction::Reparent(*dragged, None));
            }
            if rest.clicked() {
                actions.push(TreeAction::Select(None));
            }
        });
        for action in actions {
            match action {
                TreeAction::Select(id) => self.selection = id,
                TreeAction::Reparent(child, parent) => self.reparent(child, parent),
                TreeAction::Delete(id) => self.delete(id),
                TreeAction::Duplicate(id) => self.duplicate(id),
                TreeAction::CreateChild(id) => {
                    self.create("Entity", None, Some(id));
                }
            }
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
        let selected = self.selection == Some(id);
        let show_label = |ui: &mut Ui, actions: &mut Vec<TreeAction>| {
            let response = ui
                .selectable_label(selected, label.as_str())
                .interact(Sense::click_and_drag());
            if response.clicked() {
                actions.push(TreeAction::Select(Some(id)));
            }
            if response.drag_started() {
                response.dnd_set_drag_payload(id);
            }
            if let Some(dragged) = response.dnd_release_payload::<u64>() {
                actions.push(TreeAction::Reparent(*dragged, Some(id)));
            }
            response.context_menu(|ui| {
                if ui.button("Add child").clicked() {
                    actions.push(TreeAction::CreateChild(id));
                }
                if ui.button("Duplicate").clicked() {
                    actions.push(TreeAction::Duplicate(id));
                }
                if ui.button("Move to top level").clicked() {
                    actions.push(TreeAction::Reparent(id, None));
                }
                if ui.button("Delete").clicked() {
                    actions.push(TreeAction::Delete(id));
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
        let Some(id) = self.selection else {
            ui.weak("Select an entity in the hierarchy or the viewport.");
            return;
        };
        let Some(entity) = history::find(&self.world, id) else {
            self.selection = None;
            return;
        };
        egui::ScrollArea::vertical().show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.weak(format!("ID {id}"));
            });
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

    fn viewport(&mut self, ui: &mut Ui, info: &FrameInfo<'_>) {
        let rect = ui.available_rect_before_wrap();
        let pixels_per_point = ui.ctx().pixels_per_point();
        self.viewport_size = [
            (rect.width() * pixels_per_point).round().max(1.0) as u32,
            (rect.height() * pixels_per_point).round().max(1.0) as u32,
        ];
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
        if response.clicked_by(PointerButton::Primary)
            && let Some(pointer) = response.interact_pointer_pos()
        {
            let local = pointer - rect.min;
            let (origin, direction) = self.camera.ray([local.x, local.y], size);
            self.selection = info
                .models
                .pick(origin, direction)
                .and_then(|(entity, _)| self.world.get::<StableId>(entity))
                .map(|id| id.0);
        }
        // Model files dropped from the asset list are not supported yet;
        // the outline of the selection is drawn over the image.
        if let Some(id) = self.selection
            && let Some(entity) = history::find(&self.world, id)
        {
            let model_bounds = info.models.entity_bounds(entity);
            let bounds = model_bounds.unwrap_or_else(|| {
                let center = self
                    .world
                    .get::<tessaly_ecs::GlobalTransform>(entity)
                    .map_or(Vec3::ZERO, |g| g.0.w_axis.truncate());
                Aabb {
                    min: center - Vec3::splat(0.1),
                    max: center + Vec3::splat(0.1),
                }
            });
            // A model that is still loading has no bounds yet: wait for it.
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
            if self.frame_selection && !loading {
                self.camera.frame(&bounds);
                self.frame_selection = false;
            }
            let stroke = egui::Stroke::new(1.5, Color32::from_rgb(255, 170, 40));
            let painter = ui.painter_at(rect);
            for (a, b) in viewport::box_edges(&bounds) {
                if let (Some(a), Some(b)) =
                    (self.camera.project(a, size), self.camera.project(b, size))
                {
                    painter.line_segment(
                        [
                            rect.min + egui::vec2(a[0], a[1]),
                            rect.min + egui::vec2(b[0], b[1]),
                        ],
                        stroke,
                    );
                }
            }
        } else if self.frame_selection {
            // Models load during the first frames: wait until they have bounds.
            let bounds = info.models.bounds();
            if !bounds.is_empty() {
                self.camera.frame(&bounds);
                self.frame_selection = false;
            }
        }
        let painter = ui.painter_at(rect);
        let hint = painter.layout_no_wrap(
            "Right drag: orbit · Middle or Shift+right drag: pan · Wheel: zoom · Right drag + WASDQE: fly · F: frame"
                .to_owned(),
            egui::FontId::proportional(12.0),
            Color32::from_gray(230),
        );
        let origin = rect.left_top() + egui::vec2(8.0, 6.0);
        painter.rect_filled(
            egui::Rect::from_min_size(origin, hint.size()).expand(4.0),
            4.0,
            Color32::from_black_alpha(150),
        );
        painter.galley(origin, hint, Color32::from_gray(230));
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
    Select(Option<u64>),
    Reparent(u64, Option<u64>),
    Delete(u64),
    Duplicate(u64),
    CreateChild(u64),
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
        editor.duplicate(a);
        let copy = editor.selection.unwrap();
        assert_ne!(copy, a);
        let copy_entity = history::find(&editor.world, copy).unwrap();
        let copy_children = editor.world.get::<Children>(copy_entity).unwrap();
        assert_eq!(copy_children.as_slice().len(), 1);
        assert_ne!(
            copy_children.as_slice()[0],
            history::find(&editor.world, b).unwrap()
        );

        editor.reparent(b, None);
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

        editor.delete(a);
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
