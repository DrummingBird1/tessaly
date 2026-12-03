//! Cubes raining onto a floor, simulated by Jolt Physics through
//! `tessaly_physics`. Every cube is an ECS entity with a `RigidBody` and a
//! `Collider`; the oldest cubes are removed to make room for new ones.
//!
//! ```text
//! cargo run -p tessaly_render --example physics
//! cargo run -p tessaly_render --example physics -- --frames 300
//! ```

mod common;

use std::process::ExitCode;
use std::sync::Arc;

use common::Example;
use common::scenes::MeshScene;
use tessaly_ecs::{Entity, World};
use tessaly_jobs::JobSystem;
use tessaly_math::{Mat4, Quat, Transform, Vec3};
use tessaly_physics::{Collider, Physics, PhysicsSettings, RigidBody, step_physics};
use tessaly_render::{CameraInput, RenderGraph, TextureId};
use tessaly_rhi::{Error, Format, Result};
use tessaly_rhi_vulkan::VulkanDevice;

/// The most cubes at once.
const MAX_CUBES: usize = 400;
/// Seconds between two new cubes.
const SPAWN_INTERVAL: f32 = 0.05;

struct PhysicsExample {
    mesh: MeshScene,
    world: World,
    cubes: std::collections::VecDeque<Entity>,
    spawned: u32,
    next_spawn: f32,
}

impl PhysicsExample {
    fn spawn_cube(&mut self) {
        if self.cubes.len() == MAX_CUBES
            && let Some(oldest) = self.cubes.pop_front()
        {
            self.world.despawn(oldest);
        }
        // A fixed pseudo-random sequence, so every run looks the same.
        let i = self.spawned as f32;
        self.spawned += 1;
        let position = Vec3::new((i * 2.39).sin() * 4.0, 8.0, (i * 1.71).cos() * 4.0);
        let axis = Vec3::new((i * 0.37).sin(), 1.0, (i * 0.91).cos()).normalize();
        let size = 0.3 + 0.2 * (i * 0.53).sin().abs();
        let cube = self.world.spawn((
            Transform {
                translation: position,
                rotation: Quat::from_axis_angle(axis, i),
                scale: Vec3::splat(size),
            },
            RigidBody::dynamic().with_restitution(0.2),
            Collider::cuboid(0.5, 0.5, 0.5),
        ));
        self.cubes.push_back(cube);
    }
}

impl Example for PhysicsExample {
    const TITLE: &'static str = "physics";

    fn new(device: &mut VulkanDevice, format: Format) -> Result<Self> {
        let mesh = MeshScene::new(device, format)?;
        let jobs = Arc::new(JobSystem::with_default_workers());
        let physics = Physics::with_jobs(PhysicsSettings::default(), jobs)
            .map_err(|e| Error::Backend(format!("cannot create the physics world: {e}")))?;
        let mut world = World::new();
        world.insert_resource(physics);
        // The floor: a unit cube scaled to 16 x 1 x 16, its top at y = 0.
        world.spawn((
            Transform {
                translation: Vec3::new(0.0, -0.5, 0.0),
                rotation: Quat::IDENTITY,
                scale: Vec3::new(16.0, 1.0, 16.0),
            },
            RigidBody::fixed(),
            Collider::cuboid(0.5, 0.5, 0.5),
        ));
        Ok(Self {
            mesh,
            world,
            cubes: std::collections::VecDeque::new(),
            spawned: 0,
            next_spawn: 0.0,
        })
    }

    fn update(&mut self, time: f32, dt: f32, _input: &CameraInput) {
        while time >= self.next_spawn {
            self.spawn_cube();
            self.next_spawn += SPAWN_INTERVAL;
        }
        step_physics(&mut self.world, dt);
    }

    fn render(
        &mut self,
        device: &mut VulkanDevice,
        graph: &mut RenderGraph<'_>,
        target: TextureId,
        width: u32,
        height: u32,
        _time: f32,
    ) {
        let models: Vec<Mat4> = self
            .world
            .query::<&Transform>()
            .into_iter()
            .map(Transform::to_matrix)
            .collect();
        let view = Mat4::look_at_rh(Vec3::new(0.0, 9.0, 16.0), Vec3::new(0.0, 1.0, 0.0), Vec3::Y);
        self.mesh
            .add_cubes(device, graph, target, (width, height), view, &models);
    }

    fn destroy(self, device: &mut VulkanDevice) {
        self.mesh.destroy(device);
    }
}

fn main() -> ExitCode {
    common::run::<PhysicsExample>()
}
