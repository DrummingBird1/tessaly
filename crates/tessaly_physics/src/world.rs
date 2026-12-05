//! The [`Physics`] resource and [`step_physics`], which keeps it in step
//! with the ECS.

use crate::{Error, Result};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fmt;
use std::sync::Arc;

use oxijolt as jolt;
use tessaly_ecs::{Entity, Parent, Tick, With, World};
use tessaly_math::{Quat, Transform, Vec3};

use crate::components::{BodyKind, Collider, CollisionEvent, RayHit, RigidBody, Velocity};
use crate::jobs::EngineJobs;

/// Settings for a [`Physics`] world.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct PhysicsSettings {
    /// Acceleration of gravity, in metres per second squared.
    pub gravity: Vec3,
    /// The length of one simulation step, in seconds. [`step_physics`] runs
    /// as many fixed steps as the elapsed time covers, so results do not
    /// depend on the frame rate.
    pub fixed_timestep: f32,
    /// The most steps one call of [`step_physics`] runs. Time beyond that is
    /// dropped, so a long frame slows the simulation down instead of making
    /// the next frame longer still.
    pub max_steps_per_update: u32,
    /// The most bodies the world can hold.
    pub max_bodies: u32,
}

impl Default for PhysicsSettings {
    fn default() -> Self {
        Self {
            gravity: Vec3::new(0.0, -9.81, 0.0),
            fixed_timestep: 1.0 / 60.0,
            max_steps_per_update: 4,
            max_bodies: 65_536,
        }
    }
}

/// What the world remembers about the body of one entity.
struct Body {
    id: jolt::BodyId,
    kind: BodyKind,
    /// Change ticks of the components the body was built from.
    rigid_body_tick: Tick,
    collider_tick: Tick,
    /// The world-space scale the shape was built with.
    scale: Vec3,
    /// The entity's `Transform` as last read or written by physics. A
    /// different value means the game moved the entity.
    local: Transform,
    /// The world pose as last read or written by physics.
    position: Vec3,
    rotation: Quat,
    /// The velocity as last read or written by physics, for entities with a
    /// [`Velocity`].
    velocity: Option<Velocity>,
    /// A kinematic body was moved during the last step and still has a
    /// velocity.
    moving: bool,
}

/// The physics world: a resource that simulates every entity with a
/// [`RigidBody`], a [`Collider`] and a `Transform`. Insert it with
/// `world.insert_resource(Physics::new(..)?)` and run [`step_physics`] once
/// per frame.
pub struct Physics {
    world: jolt::PhysicsWorld,
    settings: PhysicsSettings,
    bodies: HashMap<Entity, Body>,
    entities: HashMap<jolt::BodyId, Entity>,
    /// Bodies that could not be built, with the ticks they were tried at,
    /// so the warning is not repeated every step.
    failed: HashMap<Entity, (Tick, Tick)>,
    /// Touching sub-shape pairs per body pair, to report when a pair starts
    /// and stops touching.
    contacts: BTreeMap<(jolt::BodyId, jolt::BodyId), u32>,
    /// Pairs that were touching when both bodies went to sleep. Jolt reports
    /// their contacts as removed, but they still touch.
    dormant: BTreeSet<(jolt::BodyId, jolt::BodyId)>,
    pending_events: Vec<CollisionEvent>,
    accumulator: f32,
    /// The poses of the active bodies after the last step, and their IDs.
    poses: Vec<jolt::BodyPose>,
    active: HashSet<jolt::BodyId>,
}

impl fmt::Debug for Physics {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Physics")
            .field("settings", &self.settings)
            .field("bodies", &self.bodies.len())
            .finish_non_exhaustive()
    }
}

impl Physics {
    /// A world whose steps run on Jolt's own worker threads.
    pub fn new(settings: PhysicsSettings) -> Result<Self> {
        Self::from_world_settings(settings, jolt_settings(&settings))
    }

    /// A world whose steps run on the engine's job system. A step with the
    /// same bodies and inputs gives the same results with any number of
    /// workers.
    pub fn with_jobs(
        settings: PhysicsSettings,
        jobs: Arc<tessaly_jobs::JobSystem>,
    ) -> Result<Self> {
        let world_settings = jolt_settings(&settings).job_system(Arc::new(EngineJobs::new(jobs)));
        Self::from_world_settings(settings, world_settings)
    }

    /// A world that runs every step on the calling thread.
    pub fn single_threaded(settings: PhysicsSettings) -> Result<Self> {
        Self::from_world_settings(settings, jolt_settings(&settings).single_threaded())
    }

    fn from_world_settings(
        settings: PhysicsSettings,
        world_settings: jolt::WorldSettings,
    ) -> Result<Self> {
        if !settings.fixed_timestep.is_finite() || settings.fixed_timestep <= 0.0 {
            return Err(Error::InvalidSettings(
                "the fixed timestep must be positive".to_owned(),
            ));
        }
        let mut world = jolt::PhysicsWorld::new(world_settings).map_err(Error::backend)?;
        world.set_event_settings(jolt::EventSettings::default().contacts(true));
        Ok(Self {
            world,
            settings,
            bodies: HashMap::new(),
            entities: HashMap::new(),
            failed: HashMap::new(),
            contacts: BTreeMap::new(),
            dormant: BTreeSet::new(),
            pending_events: Vec::new(),
            accumulator: 0.0,
            poses: Vec::new(),
            active: HashSet::new(),
        })
    }

    /// The settings the world was created with.
    pub fn settings(&self) -> &PhysicsSettings {
        &self.settings
    }

    /// The number of bodies in the world.
    pub fn body_count(&self) -> usize {
        self.bodies.len()
    }

    /// Whether the entity has a body.
    pub fn has_body(&self, entity: Entity) -> bool {
        self.bodies.contains_key(&entity)
    }

    /// The current gravity.
    pub fn gravity(&self) -> Vec3 {
        from_jolt(self.world.gravity())
    }

    /// Changes gravity.
    pub fn set_gravity(&mut self, gravity: Vec3) -> Result<()> {
        self.world
            .set_gravity(to_jolt(gravity))
            .map_err(Error::backend)?;
        self.settings.gravity = gravity;
        Ok(())
    }

    /// The closest body hit by a ray from `origin` along `direction`, at
    /// most `max_distance` away. Sees the bodies as of the last step.
    pub fn cast_ray(&self, origin: Vec3, direction: Vec3, max_distance: f32) -> Option<RayHit> {
        self.cast_ray_filtered(origin, direction, max_distance, None)
    }

    /// Like [`cast_ray`](Self::cast_ray), but passes through the body of
    /// `excluded`: for example a character looking for the ground under its
    /// own collider, or a camera looking for walls between it and the
    /// character it follows.
    pub fn cast_ray_excluding(
        &self,
        origin: Vec3,
        direction: Vec3,
        max_distance: f32,
        excluded: Entity,
    ) -> Option<RayHit> {
        let excluded = self.bodies.get(&excluded).map(|body| body.id);
        self.cast_ray_filtered(origin, direction, max_distance, excluded)
    }

    fn cast_ray_filtered(
        &self,
        origin: Vec3,
        direction: Vec3,
        max_distance: f32,
        excluded: Option<jolt::BodyId>,
    ) -> Option<RayHit> {
        let direction = direction.normalize_or_zero();
        if direction == Vec3::ZERO || max_distance.is_nan() || max_distance <= 0.0 {
            return None;
        }
        let ray = jolt::RayCast::new(to_jolt_r(origin), to_jolt(direction * max_distance));
        let mut filter = jolt::QueryFilter::new();
        if let Some(id) = excluded {
            filter = filter.exclude_body(id);
        }
        let hit = self.world.cast_ray(&ray, &filter).ok()??;
        let entity = *self.entities.get(&hit.body)?;
        Some(RayHit {
            entity,
            distance: hit.distance,
            point: origin + direction * hit.distance,
            normal: from_jolt(hit.normal),
        })
    }

    /// Applies an impulse (kilogram metres per second) at the centre of mass
    /// of the entity's dynamic body, waking it.
    pub fn apply_impulse(&mut self, entity: Entity, impulse: Vec3) -> Result<()> {
        let id = self
            .bodies
            .get(&entity)
            .map(|b| b.id)
            .ok_or(Error::NoBody(entity))?;
        let mut body = self.world.body_mut(id).map_err(Error::backend)?;
        body.add_impulse(to_jolt(impulse)).map_err(Error::backend)
    }

    /// Consumes elapsed time and returns how many fixed steps to run.
    fn take_steps(&mut self, delta_seconds: f32) -> u32 {
        if delta_seconds.is_finite() && delta_seconds > 0.0 {
            self.accumulator += delta_seconds;
        }
        let fixed = self.settings.fixed_timestep;
        let mut steps = 0;
        while self.accumulator >= fixed && steps < self.settings.max_steps_per_update {
            self.accumulator -= fixed;
            steps += 1;
        }
        if steps == self.settings.max_steps_per_update {
            self.accumulator = self.accumulator.min(fixed);
        }
        steps
    }

    /// Removes bodies whose entity is gone, lost a component, or changed its
    /// `RigidBody`, `Collider` or scale. Changed ones are rebuilt by
    /// [`add_new_bodies`](Self::add_new_bodies).
    fn remove_stale_bodies(&mut self, world: &World) {
        let mut stale: Vec<Entity> = self
            .bodies
            .iter()
            .filter(|&(&entity, body)| {
                let (Some(rigid_body_tick), Some(collider_tick)) = (
                    world.last_changed::<RigidBody>(entity),
                    world.last_changed::<Collider>(entity),
                ) else {
                    return true;
                };
                rigid_body_tick != body.rigid_body_tick
                    || collider_tick != body.collider_tick
                    || world_pose(world, entity).is_none_or(|pose| pose.scale != body.scale)
            })
            .map(|(&entity, _)| entity)
            .collect();
        stale.sort_by_key(|e| e.to_bits());
        for entity in stale {
            self.remove_body(entity);
        }
        self.failed.retain(|&entity, _| world.contains(entity));
    }

    fn remove_body(&mut self, entity: Entity) {
        let Some(body) = self.bodies.remove(&entity) else {
            return;
        };
        self.entities.remove(&body.id);
        if let Err(e) = self.world.remove_body(body.id) {
            log::error!("physics: could not remove the body of {entity:?}: {e}");
        }
        // The pairs it was part of stop touching now.
        let ended: BTreeSet<_> = self
            .contacts
            .keys()
            .chain(&self.dormant)
            .filter(|(a, b)| *a == body.id || *b == body.id)
            .copied()
            .collect();
        for pair in ended {
            self.contacts.remove(&pair);
            self.dormant.remove(&pair);
            let other = if pair.0 == body.id { pair.1 } else { pair.0 };
            if let Some(&other) = self.entities.get(&other) {
                let (a, b) = ordered(entity, other);
                self.pending_events.push(CollisionEvent::Stopped(a, b));
            }
        }
    }

    /// Builds bodies for entities that have a `RigidBody`, a `Collider` and a
    /// `Transform` but no body yet, in a fixed order so that the same world
    /// gives the same simulation.
    fn add_new_bodies(&mut self, world: &World) {
        let mut new: Vec<Entity> = world
            .query_filtered::<Entity, (With<RigidBody>, With<Collider>, With<Transform>)>()
            .into_iter()
            .filter(|e| !self.bodies.contains_key(e))
            .collect();
        new.sort_by_key(|e| e.to_bits());
        for entity in new {
            let ticks = (
                world.last_changed::<RigidBody>(entity).unwrap_or_default(),
                world.last_changed::<Collider>(entity).unwrap_or_default(),
            );
            if self.failed.get(&entity) == Some(&ticks) {
                continue;
            }
            match self.create_body(world, entity, ticks) {
                Ok(()) => {
                    self.failed.remove(&entity);
                }
                Err(e) => {
                    log::warn!("physics: cannot create a body for {entity:?}: {e}");
                    self.failed.insert(entity, ticks);
                }
            }
        }
    }

    fn create_body(
        &mut self,
        world: &World,
        entity: Entity,
        (rigid_body_tick, collider_tick): (Tick, Tick),
    ) -> Result<()> {
        let rigid_body = *world.get::<RigidBody>(entity).expect("queried");
        let collider = world.get::<Collider>(entity).expect("queried");
        let local = *world.get::<Transform>(entity).expect("queried");
        let pose = world_pose(world, entity).expect("queried");

        let shape = build_shape(collider, pose.scale)?;
        let mut settings = match rigid_body.kind {
            BodyKind::Static => jolt::BodySettings::new_static(),
            BodyKind::Dynamic => jolt::BodySettings::new_dynamic(),
            BodyKind::Kinematic => jolt::BodySettings::new_kinematic(),
        }
        .position(to_jolt_r(pose.translation))
        .rotation(to_jolt_quat(pose.rotation))
        .friction(rigid_body.friction)
        .restitution(rigid_body.restitution)
        .sensor(rigid_body.sensor)
        .user_data(entity.to_bits());
        let velocity = world.get::<Velocity>(entity).copied();
        if rigid_body.kind == BodyKind::Dynamic {
            settings = settings
                .linear_damping(rigid_body.linear_damping)
                .angular_damping(rigid_body.angular_damping)
                .gravity_factor(rigid_body.gravity_scale);
            if let Some(mass) = rigid_body.mass {
                settings = settings.mass(mass);
            }
            if let Some(v) = velocity {
                settings = settings
                    .linear_velocity(to_jolt(v.linear))
                    .angular_velocity(to_jolt(v.angular));
            }
        }
        let id = self
            .world
            .create_body(&shape, &settings)
            .map_err(Error::backend)?;
        self.entities.insert(id, entity);
        self.bodies.insert(
            entity,
            Body {
                id,
                kind: rigid_body.kind,
                rigid_body_tick,
                collider_tick,
                scale: pose.scale,
                local,
                position: pose.translation,
                rotation: pose.rotation,
                velocity,
                moving: false,
            },
        );
        Ok(())
    }

    /// Hands the game's changes to the bodies: moved transforms and written
    /// velocities. Kinematic bodies get a velocity that reaches their target
    /// over the `steps` about to run.
    fn push_changes(&mut self, world: &World, steps: u32) {
        let duration = steps as f32 * self.settings.fixed_timestep;
        for (&entity, body) in &mut self.bodies {
            let Some(&local) = world.get::<Transform>(entity) else {
                continue;
            };
            // Only a dynamic body's own transform decides whether it was
            // moved: the simulation owns its world pose. Static and
            // kinematic bodies also follow their parents.
            let target = if body.kind == BodyKind::Dynamic && local == body.local {
                None
            } else {
                world_pose(world, entity)
                    .map(|pose| (pose.translation, pose.rotation))
                    .filter(|&target| target != (body.position, body.rotation) || body.moving)
            };
            let velocity = match body.kind {
                BodyKind::Dynamic => world.get::<Velocity>(entity).copied(),
                _ => None,
            };
            let new_velocity = velocity.filter(|_| velocity != body.velocity);
            body.velocity = velocity;
            body.local = local;
            let kinematic_idle = body.kind == BodyKind::Kinematic && steps == 0;
            if (target.is_none() || kinematic_idle) && new_velocity.is_none() {
                continue;
            }
            // Locking a body has a cost, so only bodies that change are
            // touched.
            let Ok(mut handle) = self.world.body_mut(body.id) else {
                continue;
            };
            if let Some((position, rotation)) = target.filter(|_| !kinematic_idle) {
                let (p, r) = (to_jolt_r(position), to_jolt_quat(rotation));
                let result = match body.kind {
                    BodyKind::Dynamic => {
                        handle.set_position_and_rotation(p, r, jolt::Activation::Activate)
                    }
                    BodyKind::Static => {
                        handle.set_position_and_rotation(p, r, jolt::Activation::DontActivate)
                    }
                    BodyKind::Kinematic => {
                        // Moving to where it already is stops a body that
                        // moved last time.
                        body.moving = (position, rotation) != (body.position, body.rotation);
                        handle.move_kinematic(p, r, duration)
                    }
                };
                if let Err(e) = result {
                    log::warn!("physics: cannot move the body of {entity:?}: {e}");
                }
                body.position = position;
                body.rotation = rotation;
            }
            if let Some(v) = new_velocity {
                let result = handle
                    .set_linear_velocity(to_jolt(v.linear))
                    .and_then(|()| handle.set_angular_velocity(to_jolt(v.angular)));
                if let Err(e) = result {
                    log::warn!("physics: cannot set the velocity of {entity:?}: {e}");
                }
            }
        }
    }

    /// Writes the poses and velocities of moving dynamic bodies back to
    /// their entities.
    fn pull_changes(&mut self, world: &mut World) {
        let poses = std::mem::take(&mut self.poses);
        for pose in &poses {
            let Some(&entity) = self.entities.get(&pose.id) else {
                continue;
            };
            let body = self
                .bodies
                .get_mut(&entity)
                .expect("bodies and entities agree");
            if body.kind != BodyKind::Dynamic {
                continue;
            }
            let position = from_jolt_r(pose.position);
            let rotation = from_jolt_quat(pose.rotation);
            if (position, rotation) == (body.position, body.rotation) {
                continue;
            }
            let parent = world
                .get::<Parent>(entity)
                .and_then(|p| world_pose(world, p.get()));
            let Some(mut transform) = world.get_mut::<Transform>(entity) else {
                continue;
            };
            match parent {
                Some(parent) => {
                    let inverse = parent.rotation.inverse();
                    transform.translation =
                        inverse * (position - parent.translation) / parent.scale;
                    transform.rotation = inverse * rotation;
                }
                None => {
                    transform.translation = position;
                    transform.rotation = rotation;
                }
            }
            body.local = *transform;
            body.position = position;
            body.rotation = rotation;
        }
        self.poses = poses;

        for (&entity, body) in &mut self.bodies {
            if body.kind != BodyKind::Dynamic || body.velocity.is_none() {
                continue;
            }
            let Ok(handle) = self.world.body(body.id) else {
                continue;
            };
            let velocity = Velocity {
                linear: from_jolt(handle.linear_velocity()),
                angular: from_jolt(handle.angular_velocity()),
            };
            if Some(velocity) != body.velocity
                && let Some(mut v) = world.get_mut::<Velocity>(entity)
            {
                *v = velocity;
                body.velocity = Some(velocity);
            }
        }
    }

    /// Reads which bodies are awake after the steps, and where.
    fn read_active_bodies(&mut self) {
        self.world.active_body_poses_into(&mut self.poses);
        self.active.clear();
        self.active.extend(self.poses.iter().map(|pose| pose.id));
    }

    /// Turns Jolt's contact events into [`CollisionEvent`]s.
    fn collect_contacts(&mut self) {
        let events = self.world.take_events();
        for contact in &events.contacts {
            let pair = contact.pair();
            let key = if pair.body1 <= pair.body2 {
                (pair.body1, pair.body2)
            } else {
                (pair.body2, pair.body1)
            };
            let (Some(&a), Some(&b)) = (self.entities.get(&key.0), self.entities.get(&key.1))
            else {
                continue;
            };
            let (a, b) = ordered(a, b);
            match contact {
                jolt::ContactEvent::Added { .. } => {
                    // A pair that wakes up still touching was never reported
                    // as stopped.
                    let was_dormant = self.dormant.remove(&key);
                    let count = self.contacts.entry(key).or_insert(0);
                    *count += 1;
                    if *count == 1 && !was_dormant {
                        self.pending_events.push(CollisionEvent::Started(a, b));
                    }
                }
                jolt::ContactEvent::Removed(_) => {
                    if let Some(count) = self.contacts.get_mut(&key) {
                        *count -= 1;
                        if *count == 0 {
                            self.contacts.remove(&key);
                            if self.is_active(key.0) || self.is_active(key.1) {
                                self.pending_events.push(CollisionEvent::Stopped(a, b));
                            } else {
                                self.dormant.insert(key);
                            }
                        }
                    }
                }
                _ => {}
            }
        }
        // Dormant pairs that woke up without touching again have separated.
        let separated: Vec<_> = self
            .dormant
            .iter()
            .filter(|&&(x, y)| self.is_active(x) || self.is_active(y))
            .copied()
            .collect();
        for key in separated {
            self.dormant.remove(&key);
            if let (Some(&a), Some(&b)) = (self.entities.get(&key.0), self.entities.get(&key.1)) {
                let (a, b) = ordered(a, b);
                self.pending_events.push(CollisionEvent::Stopped(a, b));
            }
        }
    }

    fn is_active(&self, id: jolt::BodyId) -> bool {
        self.active.contains(&id)
    }
}

/// Advances the [`Physics`] resource by `delta_seconds` of game time and
/// keeps it in step with the world:
///
/// 1. Builds bodies for new entities with a [`RigidBody`], a [`Collider`]
///    and a `Transform`, rebuilds those whose components changed, and
///    removes those whose entity or components are gone.
/// 2. Moves bodies whose `Transform` the game changed: dynamic and static
///    bodies teleport, kinematic bodies move there over the step.
/// 3. Runs as many fixed steps as the elapsed time covers.
/// 4. Writes the new pose of every moving dynamic body to its `Transform`
///    (relative to its parent, if it has one) and its [`Velocity`], if it
///    has one.
/// 5. Sends [`CollisionEvent`]s, when the world has `Events<CollisionEvent>`
///    (see `World::add_event`).
///
/// Does nothing if the world has no `Physics` resource. Run it before
/// `propagate_transforms`, for example with
/// `schedule.add_system(move |world| step_physics(world, 1.0 / 60.0))`.
pub fn step_physics(world: &mut World, delta_seconds: f32) {
    tessaly_core::profile_scope!("physics");
    let Some(mut physics) = world.remove_resource::<Physics>() else {
        return;
    };
    physics.remove_stale_bodies(world);
    physics.add_new_bodies(world);
    let steps = physics.take_steps(delta_seconds);
    physics.push_changes(world, steps);
    for _ in 0..steps {
        match physics.world.step(physics.settings.fixed_timestep) {
            Ok(report) if !report.is_complete() => {
                log::warn!("physics: a step ran out of space and dropped contacts: {report:?}");
            }
            Ok(_) => {}
            Err(e) => log::error!("physics: a step failed: {e}"),
        }
    }
    physics.read_active_bodies();
    physics.collect_contacts();
    physics.pull_changes(world);
    // Changes the game makes from here on get a newer tick than the ones the
    // bodies were built from, also outside a schedule.
    world.increment_change_tick();
    let events = std::mem::take(&mut physics.pending_events);
    world.insert_resource(physics);
    if world
        .resource::<tessaly_ecs::Events<CollisionEvent>>()
        .is_some()
    {
        for event in events {
            world.send_event(event);
        }
    }
}

fn jolt_settings(settings: &PhysicsSettings) -> jolt::WorldSettings {
    jolt::WorldSettings::default()
        .gravity(to_jolt(settings.gravity))
        .max_bodies(settings.max_bodies)
}

/// A world-space pose, combined from the entity's `Transform` and those of
/// its ancestors.
fn world_pose(world: &World, entity: Entity) -> Option<Transform> {
    let mut pose = *world.get::<Transform>(entity)?;
    let mut current = entity;
    while let Some(parent) = world.get::<Parent>(current).map(Parent::get) {
        let Some(parent_transform) = world.get::<Transform>(parent) else {
            break;
        };
        pose = parent_transform.mul_transform(&pose);
        current = parent;
    }
    Some(pose)
}

fn build_shape(collider: &Collider, scale: Vec3) -> Result<jolt::Shape> {
    let shape = match collider {
        Collider::Box { half_extents } => jolt::Shape::new_box(to_jolt(*half_extents)),
        Collider::Sphere { radius } => jolt::Shape::new_sphere(*radius),
        Collider::Capsule {
            half_height,
            radius,
        } => jolt::Shape::new_capsule(*half_height, *radius),
        Collider::Cylinder {
            half_height,
            radius,
        } => jolt::Shape::new_cylinder(*half_height, *radius),
        Collider::ConvexHull { points } => {
            let points: Vec<_> = points.iter().copied().map(to_jolt).collect();
            jolt::Shape::new_convex_hull(&points)
        }
        Collider::TriangleMesh {
            vertices,
            triangles,
        } => {
            let vertices: Vec<_> = vertices.iter().copied().map(to_jolt).collect();
            jolt::Shape::new_mesh(&vertices, triangles).map(|(shape, _dropped)| shape)
        }
    }
    .map_err(Error::backend)?;
    if scale == Vec3::ONE {
        Ok(shape)
    } else {
        jolt::Shape::new_scaled(&shape, to_jolt(scale)).map_err(Error::backend)
    }
}

fn ordered(a: Entity, b: Entity) -> (Entity, Entity) {
    if a.to_bits() <= b.to_bits() {
        (a, b)
    } else {
        (b, a)
    }
}

fn to_jolt(v: Vec3) -> jolt::Vec3 {
    jolt::Vec3::new(v.x, v.y, v.z)
}

fn to_jolt_r(v: Vec3) -> jolt::RVec3 {
    jolt::RVec3::new(v.x, v.y, v.z)
}

fn to_jolt_quat(q: Quat) -> jolt::Quat {
    let q = q.normalize();
    jolt::Quat::from_xyzw(q.x, q.y, q.z, q.w)
}

fn from_jolt(v: jolt::Vec3) -> Vec3 {
    Vec3::new(v.x, v.y, v.z)
}

// World positions are single precision: the `double-precision` feature of
// the binding stays off until the renderer has a floating origin.
fn from_jolt_r(v: jolt::RVec3) -> Vec3 {
    Vec3::new(v.x, v.y, v.z)
}

fn from_jolt_quat(q: jolt::Quat) -> Quat {
    Quat::from_xyzw(q.x, q.y, q.z, q.w)
}
