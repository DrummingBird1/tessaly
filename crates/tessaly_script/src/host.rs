//! The functions scripts import, implemented on the world.

use std::collections::HashSet;
use std::sync::Arc;

use tessaly_ecs::{Entity, Name, SceneRegistry, StableId, World};
use tessaly_math::{Quat, Transform, Vec3};
use tessaly_physics::{Physics, Velocity};
use wasmtime::component::{HasSelf, Linker};

pub mod bindings {
    wasmtime::component::bindgen!({ path: "wit", world: "script" });
}

use bindings::tessaly::script::{input, physics, scene, types};

/// What a script's calls can reach. The world is moved in for each call
/// and moved out afterwards.
pub struct HostState {
    pub world: World,
    /// The keys held down, shared by every instance for one frame.
    pub input: Arc<HashSet<String>>,
    pub time: f64,
    registry: Arc<SceneRegistry>,
    path: String,
}

impl HostState {
    pub fn new(registry: Arc<SceneRegistry>, path: String) -> Self {
        Self {
            world: World::new(),
            input: Arc::default(),
            time: 0.0,
            registry,
            path,
        }
    }

    fn entity(&self, id: u64) -> Option<Entity> {
        self.world
            .query::<(Entity, &StableId)>()
            .into_iter()
            .find(|(_, stable)| stable.0 == id)
            .map(|(entity, _)| entity)
    }
}

pub fn add_to_linker(linker: &mut Linker<HostState>) -> wasmtime::Result<()> {
    bindings::Script::add_to_linker::<HostState, HasSelf<HostState>>(linker, |state| state)
}

fn to_vec3(v: types::Vec3) -> Vec3 {
    Vec3::new(v.x, v.y, v.z)
}

fn from_vec3(v: Vec3) -> types::Vec3 {
    types::Vec3 {
        x: v.x,
        y: v.y,
        z: v.z,
    }
}

impl types::Host for HostState {}

impl scene::Host for HostState {
    fn log(&mut self, message: String) {
        log::info!("[{}] {message}", self.path);
    }

    fn find(&mut self, name: String) -> Option<u64> {
        // The lowest ID wins, so the answer does not depend on storage order.
        self.world
            .query::<(&Name, &StableId)>()
            .into_iter()
            .filter(|(n, _)| n.as_str() == name)
            .map(|(_, id)| id.0)
            .min()
    }

    fn name(&mut self, entity: u64) -> Option<String> {
        let entity = self.entity(entity)?;
        self.world
            .get::<Name>(entity)
            .map(|n| n.as_str().to_owned())
    }

    fn spawn(&mut self, name: String) -> u64 {
        let id = self
            .world
            .query::<&StableId>()
            .into_iter()
            .map(|id| id.0 + 1)
            .max()
            .unwrap_or(1);
        self.world
            .spawn((StableId(id), Name::new(name), Transform::IDENTITY));
        id
    }

    fn despawn(&mut self, entity: u64) {
        if let Some(entity) = self.entity(entity) {
            self.world.despawn_recursive(entity);
        }
    }

    fn get_transform(&mut self, entity: u64) -> Option<types::Transform> {
        let t = *self.world.get::<Transform>(self.entity(entity)?)?;
        Some(types::Transform {
            translation: from_vec3(t.translation),
            rotation: types::Quat {
                x: t.rotation.x,
                y: t.rotation.y,
                z: t.rotation.z,
                w: t.rotation.w,
            },
            scale: from_vec3(t.scale),
        })
    }

    fn set_transform(&mut self, entity: u64, transform: types::Transform) {
        let Some(entity) = self.entity(entity) else {
            return;
        };
        let r = transform.rotation;
        let rotation = Quat::from_xyzw(r.x, r.y, r.z, r.w);
        let transform = Transform {
            translation: to_vec3(transform.translation),
            // A script's rounding must not turn into a shear.
            rotation: if rotation.length_squared() > 1e-12 {
                rotation.normalize()
            } else {
                Quat::IDENTITY
            },
            scale: to_vec3(transform.scale),
        };
        let _ = self.world.insert(entity, transform);
    }

    fn get_component(&mut self, entity: u64, component: String) -> Option<String> {
        let entity = self.entity(entity)?;
        self.registry
            .get_ron(&self.world, entity, &component)
            .inspect_err(|err| log::warn!("[{}] {err}", self.path))
            .ok()?
    }

    fn set_component(&mut self, entity: u64, component: String, ron: String) -> Result<(), String> {
        let entity = self
            .entity(entity)
            .ok_or_else(|| format!("no entity {entity}"))?;
        self.registry
            .set_ron(&mut self.world, entity, &component, &ron)
            .map_err(|e| e.to_string())
    }

    fn remove_component(&mut self, entity: u64, component: String) {
        if let Some(entity) = self.entity(entity) {
            self.registry.remove(&mut self.world, entity, &component);
        }
    }
}

impl physics::Host for HostState {
    fn velocity(&mut self, entity: u64) -> Option<types::Vec3> {
        let entity = self.entity(entity)?;
        self.world
            .get::<Velocity>(entity)
            .map(|v| from_vec3(v.linear))
    }

    fn set_velocity(&mut self, entity: u64, velocity: types::Vec3) {
        let Some(entity) = self.entity(entity) else {
            return;
        };
        let angular = self
            .world
            .get::<Velocity>(entity)
            .map_or(Vec3::ZERO, |v| v.angular);
        let _ = self.world.insert(
            entity,
            Velocity {
                linear: to_vec3(velocity),
                angular,
            },
        );
    }

    fn apply_impulse(&mut self, entity: u64, impulse: types::Vec3) {
        let Some(entity) = self.entity(entity) else {
            return;
        };
        if let Some(physics) = self.world.resource_mut::<Physics>()
            && let Err(err) = physics.apply_impulse(entity, to_vec3(impulse))
        {
            log::warn!("[{}] {err}", self.path);
        }
    }

    fn raycast(
        &mut self,
        origin: types::Vec3,
        direction: types::Vec3,
        max_distance: f32,
    ) -> Option<physics::Hit> {
        let physics = self.world.resource::<Physics>()?;
        let hit = physics.cast_ray(to_vec3(origin), to_vec3(direction), max_distance)?;
        Some(physics::Hit {
            entity: self.world.get::<StableId>(hit.entity)?.0,
            distance: hit.distance,
            point: from_vec3(hit.point),
            normal: from_vec3(hit.normal),
        })
    }
}

impl input::Host for HostState {
    fn key_down(&mut self, key: String) -> bool {
        self.input.contains(&key)
    }

    fn time(&mut self) -> f64 {
        self.time
    }
}
