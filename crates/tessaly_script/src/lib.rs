//! WebAssembly scripting (RFC 0008).
//!
//! An entity gets behaviour from a [`Script`] component that names a
//! WebAssembly component built against `wit/tessaly.wit`. Each instance
//! exports `start`, `update` and `on-collision`, and imports functions that
//! read and change the world through stable entity IDs. [`ScriptHost`] runs
//! them:
//!
//! ```no_run
//! use tessaly_ecs::{SceneRegistry, World};
//! use tessaly_script::{ScriptHost, ScriptInput};
//!
//! let mut registry = SceneRegistry::new();
//! tessaly_script::register_scene_components(&mut registry);
//! let mut host = ScriptHost::new("my_game", registry).unwrap();
//! let mut world = World::new();
//! // ... load a scene whose entities have `tessaly::Script` components ...
//! host.update(&mut world, &ScriptInput::default(), 1.0 / 60.0);
//! ```
//!
//! Scripts run one at a time on the calling thread, in stable-ID order, so
//! a run is reproducible. A script that traps or runs out of fuel is
//! disabled and logged; the others keep running.

mod error;
mod host;

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use tessaly_ecs::{EventCursor, Events, SceneRegistry, StableId, World};
use tessaly_physics::CollisionEvent;
use wasmtime::component::{Component, Linker};
use wasmtime::{Config, Engine, Store};

use crate::host::{HostState, bindings::Script as Bindings};

#[allow(deprecated)]
pub use error::ScriptError;
pub use error::{Error, Result};

/// Instructions a script may run per call before it is stopped, so an
/// endless loop becomes an error instead of a hang.
pub const DEFAULT_FUEL: u64 = 200_000_000;

/// Makes an entity run a script: a WebAssembly component at `path`,
/// relative to the project.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Script {
    /// The `.wasm` file, relative to the project, with `/` separators.
    pub path: String,
}

impl Script {
    /// A script component for the file at `path`.
    pub fn new(path: impl Into<String>) -> Self {
        Self { path: path.into() }
    }
}

/// Registers [`Script`] with a scene registry, saved as `tessaly::Script`.
pub fn register_scene_components(registry: &mut SceneRegistry) {
    registry.register_default::<Script>("tessaly::Script");
}

/// What scripts can see of the player's input this frame.
#[derive(Clone, Debug, Default)]
pub struct ScriptInput {
    /// The keys held down, by the names `key-down` uses: a lowercase letter
    /// or digit, "space", "shift", "ctrl", "up", "down", "left" or "right".
    pub keys: HashSet<String>,
}

/// A running script.
struct Instance {
    path: String,
    store: Store<HostState>,
    bindings: Bindings,
    started: bool,
    /// Set when a call trapped: the instance does nothing until reloaded.
    failed: bool,
}

/// Compiles and runs the scripts of a world.
pub struct ScriptHost {
    engine: Engine,
    linker: Linker<HostState>,
    project: PathBuf,
    registry: Arc<SceneRegistry>,
    /// Compiled components by path, or why they failed to compile.
    components: HashMap<String, Result<Component>>,
    /// Instances by stable ID, in the order they run.
    instances: BTreeMap<u64, Instance>,
    collisions: EventCursor<CollisionEvent>,
    fuel: u64,
    time: f64,
}

impl std::fmt::Debug for ScriptHost {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ScriptHost")
            .field("project", &self.project)
            .field("instances", &self.instances.len())
            .field("fuel", &self.fuel)
            .finish_non_exhaustive()
    }
}

impl ScriptHost {
    /// A host for the scripts of the project in `project`, reading and
    /// writing components through `registry`.
    pub fn new(project: impl AsRef<Path>, registry: SceneRegistry) -> Result<Self> {
        let mut config = Config::new();
        // Same results on every machine: NaNs have one bit pattern and
        // relaxed SIMD picks one behaviour. Threads are not built in.
        config.cranelift_nan_canonicalization(true);
        config.relaxed_simd_deterministic(true);
        config.consume_fuel(true);
        // iOS does not let apps write machine code at run time, so scripts
        // run in Pulley, wasmtime's portable interpreter (RFC 0014). The
        // interpreter checks memory bounds itself, needing neither signal
        // handlers nor large address-space reservations, which iOS limits.
        #[cfg(target_os = "ios")]
        {
            config.target("pulley64")?;
            config.signals_based_traps(false);
            config.memory_reservation(0);
            config.memory_guard_size(0);
        }
        let engine = Engine::new(&config)?;
        let mut linker = Linker::new(&engine);
        host::add_to_linker(&mut linker)?;
        Ok(Self {
            engine,
            linker,
            project: project.as_ref().to_path_buf(),
            registry: Arc::new(registry),
            components: HashMap::new(),
            instances: BTreeMap::new(),
            collisions: EventCursor::default(),
            fuel: DEFAULT_FUEL,
            time: 0.0,
        })
    }

    /// Sets how many instructions a script may run per call.
    pub fn set_fuel(&mut self, fuel: u64) {
        self.fuel = fuel;
    }

    /// The registry scripts read and write components through.
    pub fn registry(&self) -> &SceneRegistry {
        &self.registry
    }

    /// How many script instances exist.
    pub fn instance_count(&self) -> usize {
        self.instances.len()
    }

    /// The scripts that failed to compile, with the reasons.
    pub fn errors(&self) -> Vec<(&str, &Error)> {
        let mut errors: Vec<_> = self
            .components
            .iter()
            .filter_map(|(path, result)| Some((path.as_str(), result.as_ref().err()?)))
            .collect();
        errors.sort_unstable_by_key(|(path, _)| *path);
        errors
    }

    /// Compiles the script at `path` again, after its file changed, and
    /// restarts its instances.
    pub fn reload(&mut self, path: &str) {
        if self.components.remove(path).is_some() {
            log::info!("reloading script {path}");
        }
        self.instances.retain(|_, instance| instance.path != path);
    }

    /// Runs the scripts for one frame of `dt` seconds:
    ///
    /// 1. Starts instances for new `Script` components and drops those
    ///    whose entity or component went away.
    /// 2. Calls `on-collision` for the collisions that started since the
    ///    last update, when the world has `Events<CollisionEvent>`.
    /// 3. Calls `start` on new instances, then `update` on all of them, in
    ///    stable-ID order.
    pub fn update(&mut self, world: &mut World, input: &ScriptInput, dt: f32) {
        self.time += f64::from(dt);
        self.sync(world);
        // Copied once per frame and shared by every call.
        let input = Arc::new(input.keys.clone());
        let input = &input;

        let mut collisions = Vec::new();
        if let Some(events) = world.resource::<Events<CollisionEvent>>() {
            for event in self.collisions.read(events) {
                if let CollisionEvent::Started(a, b) = *event {
                    let id = |e| world.get::<StableId>(e).map(|id| id.0);
                    if let (Some(a), Some(b)) = (id(a), id(b)) {
                        collisions.push((a, b));
                        collisions.push((b, a));
                    }
                }
            }
        }
        let new: Vec<u64> = self
            .instances
            .iter_mut()
            .filter(|(_, instance)| !instance.started)
            .map(|(&id, instance)| {
                instance.started = true;
                id
            })
            .collect();
        for id in new {
            self.call(world, input, id, |bindings, store| {
                bindings.call_start(store, id)
            });
        }
        for (id, other) in collisions {
            self.call(world, input, id, |bindings, store| {
                bindings.call_on_collision(store, id, other)
            });
        }
        let ids: Vec<u64> = self.instances.keys().copied().collect();
        for id in ids {
            self.call(world, input, id, |bindings, store| {
                bindings.call_update(store, id, dt)
            });
        }
    }

    /// Creates and drops instances to match the world's `Script`s.
    fn sync(&mut self, world: &World) {
        let scripts: BTreeMap<u64, String> = world
            .query::<(&StableId, &Script)>()
            .into_iter()
            .map(|(id, script)| (id.0, script.path.clone()))
            .collect();
        self.instances
            .retain(|id, instance| scripts.get(id) == Some(&instance.path));
        for (id, path) in scripts {
            if self.instances.contains_key(&id) {
                continue;
            }
            let Some(component) = self.component(&path) else {
                continue;
            };
            let mut store = Store::new(
                &self.engine,
                HostState::new(self.registry.clone(), path.clone()),
            );
            // Instantiating runs the module's initialization, which uses fuel.
            let instantiated = store
                .set_fuel(self.fuel)
                .and_then(|()| Bindings::instantiate(&mut store, &component, &self.linker));
            match instantiated {
                Ok(bindings) => {
                    self.instances.insert(
                        id,
                        Instance {
                            path,
                            store,
                            bindings,
                            started: false,
                            failed: false,
                        },
                    );
                }
                Err(err) => {
                    log::error!("cannot start script {path}: {err:#}");
                    let error = Error::Compile {
                        path: PathBuf::from(&path),
                        message: format!("{err:#}"),
                    };
                    self.components.insert(path, Err(error));
                }
            }
        }
    }

    /// The compiled script at `path`, compiling it on first use.
    fn component(&mut self, path: &str) -> Option<Component> {
        let engine = &self.engine;
        let project = &self.project;
        let result = self.components.entry(path.to_owned()).or_insert_with(|| {
            let file = project.join(path);
            let compiled = match std::fs::read(&file) {
                Ok(bytes) => Component::new(engine, bytes).map_err(|e| Error::Compile {
                    path: PathBuf::from(path),
                    message: format!("{e:#}"),
                }),
                Err(err) => Err(Error::Read {
                    path: file,
                    source: Arc::new(err),
                }),
            };
            match &compiled {
                Ok(_) => log::info!("compiled script {path}"),
                Err(err) => log::error!("script {path}: {err}"),
            }
            compiled
        });
        result.as_ref().ok().cloned()
    }

    /// Calls into the instance of entity `id`, with the world moved into
    /// its store for the duration of the call.
    fn call(
        &mut self,
        world: &mut World,
        input: &Arc<HashSet<String>>,
        id: u64,
        f: impl FnOnce(&Bindings, &mut Store<HostState>) -> wasmtime::Result<()>,
    ) {
        let Some(instance) = self.instances.get_mut(&id) else {
            return;
        };
        if instance.failed {
            return;
        }
        let state = instance.store.data_mut();
        state.world = std::mem::take(world);
        state.input = Arc::clone(input);
        state.time = self.time;
        let result = instance
            .store
            .set_fuel(self.fuel)
            .and_then(|()| f(&instance.bindings, &mut instance.store));
        *world = std::mem::take(&mut instance.store.data_mut().world);
        if let Err(err) = result {
            log::error!(
                "script {} on entity {id} failed and is stopped: {err:#}",
                instance.path
            );
            instance.failed = true;
        }
    }
}
