//! Cameras and lights on entities, for worlds saved as scenes.
//!
//! A world built in the editor carries its viewpoint and its lights as
//! components: [`SceneCamera`] and [`SceneLight`], placed by the entity's
//! `GlobalTransform` (or its `Transform` if it has no `GlobalTransform`).
//! [`scene_camera`] and [`scene_lighting`] turn them into the [`Camera`] and
//! the [`Lighting`] that [`SceneRenderer`](crate::SceneRenderer) draws with.
//!
//! Cameras and lights look along the entity's forward axis, −Z, with +Y up.
//!
//! ```
//! use tessaly_ecs::{World, propagate_transforms};
//! use tessaly_math::{Transform, Vec3};
//! use tessaly_render::view::{SceneCamera, SceneLight, scene_camera, scene_lighting};
//!
//! let mut world = World::new();
//! world.spawn((Transform::from_translation(Vec3::new(0.0, 2.0, 8.0)), SceneCamera::default()));
//! world.spawn((Transform::from_translation(Vec3::Y), SceneLight::point(Vec3::ONE, 10.0, 5.0)));
//! propagate_transforms(&mut world);
//!
//! let camera = scene_camera(&world).expect("the world has a camera");
//! assert_eq!(camera.position, Vec3::new(0.0, 2.0, 8.0));
//! assert_eq!(scene_lighting(&world).lights.len(), 1);
//! ```

use serde::{Deserialize, Serialize};
use tessaly_ecs::{Entity, GlobalTransform, StableId, World};
use tessaly_math::{Mat4, Transform, Vec3};

use crate::lights::Light;
use crate::scene::{Camera, Lighting};

/// A camera on an entity. It looks along the entity's −Z axis with +Y up.
///
/// [`scene_camera`] uses the camera of the entity with the lowest stable ID
/// when a world has more than one.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
#[non_exhaustive]
pub struct SceneCamera {
    /// Field of view across the shorter side of the window, in degrees.
    pub fov_degrees: f32,
    /// Distance of the near plane.
    pub near: f32,
    /// Distance of the far plane.
    pub far: f32,
}

impl Default for SceneCamera {
    fn default() -> Self {
        Self {
            fov_degrees: 60.0,
            near: 0.05,
            far: 500.0,
        }
    }
}

impl SceneCamera {
    /// A camera with the given field of view, in degrees.
    pub fn new(fov_degrees: f32) -> Self {
        Self {
            fov_degrees,
            ..Self::default()
        }
    }
}

/// What kind of light a [`SceneLight`] is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub enum LightKind {
    /// Light from far away that shines along the entity's −Z axis and
    /// casts the shadows. A world has one sun: the first is used, and
    /// without one the default daylight of [`Lighting`] stays.
    Sun,
    /// Light in every direction from the entity's position.
    #[default]
    Point,
    /// A cone of light from the entity's position along its −Z axis.
    Spot {
        /// Angle from the axis inside which the light is at full
        /// strength, in degrees.
        inner_degrees: f32,
        /// Angle from the axis outside which there is no light, in
        /// degrees.
        outer_degrees: f32,
    },
}

/// A light on an entity.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
#[non_exhaustive]
pub struct SceneLight {
    /// A sun, a point light or a spot light.
    pub kind: LightKind,
    /// Linear color.
    pub color: Vec3,
    /// For point and spot lights, the luminous intensity, as in glTF's
    /// `KHR_lights_punctual`. For the sun, the factor of its color in the
    /// radiance; the default daylight is about 3.
    pub intensity: f32,
    /// Distance beyond which a point or spot light has no effect. The sun
    /// ignores it.
    pub range: f32,
}

impl Default for SceneLight {
    fn default() -> Self {
        Self {
            kind: LightKind::Point,
            color: Vec3::ONE,
            intensity: 10.0,
            range: 10.0,
        }
    }
}

impl SceneLight {
    /// A sun of the given color and intensity.
    pub fn sun(color: Vec3, intensity: f32) -> Self {
        Self {
            kind: LightKind::Sun,
            color,
            intensity,
            ..Self::default()
        }
    }

    /// A point light.
    pub fn point(color: Vec3, intensity: f32, range: f32) -> Self {
        Self {
            kind: LightKind::Point,
            color,
            intensity,
            range,
        }
    }

    /// A spot light with a cone between `inner_degrees` and
    /// `outer_degrees` from its axis.
    pub fn spot(
        color: Vec3,
        intensity: f32,
        range: f32,
        inner_degrees: f32,
        outer_degrees: f32,
    ) -> Self {
        Self {
            kind: LightKind::Spot {
                inner_degrees,
                outer_degrees,
            },
            color,
            intensity,
            range,
        }
    }
}

/// The world-space matrix of an entity: its `GlobalTransform`, or its
/// `Transform` before transforms are propagated.
fn world_matrix(world: &World, entity: Entity) -> Mat4 {
    world.get::<GlobalTransform>(entity).map_or_else(
        || {
            world
                .get::<Transform>(entity)
                .map_or(Mat4::IDENTITY, Transform::to_matrix)
        },
        |global| global.0,
    )
}

/// The entities with component `T`, ordered by stable ID (entities without
/// one last), so that "the first" is the same on every run.
fn ordered<T: tessaly_ecs::Component + Copy>(world: &World) -> Vec<(Entity, T)> {
    let mut found: Vec<(Option<u64>, Entity, T)> = world
        .query::<(Entity, &T)>()
        .into_iter()
        .map(|(entity, value)| (world.get::<StableId>(entity).map(|id| id.0), entity, *value))
        .collect();
    found.sort_by_key(|(id, entity, _)| (id.is_none(), *id, entity.index()));
    found
        .into_iter()
        .map(|(_, entity, value)| (entity, value))
        .collect()
}

/// The camera of the world's first [`SceneCamera`], or `None` if it has
/// none.
pub fn scene_camera(world: &World) -> Option<Camera> {
    let (entity, lens) = ordered::<SceneCamera>(world).into_iter().next()?;
    let matrix = world_matrix(world, entity);
    let (_, rotation, position) = matrix.to_scale_rotation_translation();
    let forward = rotation * Vec3::NEG_Z;
    let up = rotation * Vec3::Y;
    Some(Camera {
        view: Mat4::look_to_rh(position, forward, up),
        position,
        fov: lens.fov_degrees.clamp(1.0, 179.0).to_radians(),
        near: lens.near.max(1e-4),
        far: lens.far.max(lens.near.max(1e-4) * 2.0),
    })
}

/// [`Lighting::default`] with the world's [`SceneLight`]s: the first sun
/// replaces the default one, and point and spot lights are added.
pub fn scene_lighting(world: &World) -> Lighting {
    let mut lighting = Lighting::default();
    let mut has_sun = false;
    for (entity, light) in ordered::<SceneLight>(world) {
        let matrix = world_matrix(world, entity);
        let (_, rotation, position) = matrix.to_scale_rotation_translation();
        let forward = rotation * Vec3::NEG_Z;
        match light.kind {
            LightKind::Sun if !has_sun => {
                has_sun = true;
                lighting.sun_direction = -forward;
                lighting.sun_radiance = light.color * light.intensity;
            }
            LightKind::Sun => {}
            LightKind::Point => lighting.lights.push(Light::point(
                position,
                light.color,
                light.intensity,
                light.range,
            )),
            LightKind::Spot {
                inner_degrees,
                outer_degrees,
            } => lighting.lights.push(Light::spot(
                position,
                forward,
                light.color,
                light.intensity,
                light.range,
                inner_degrees.to_radians(),
                outer_degrees.to_radians(),
            )),
        }
    }
    lighting
}

#[cfg(test)]
mod tests {
    use super::*;
    use tessaly_ecs::{SceneRegistry, propagate_transforms};
    use tessaly_math::Quat;

    #[test]
    fn the_camera_looks_along_minus_z() {
        let mut world = World::new();
        assert!(scene_camera(&world).is_none());
        let rotation = Quat::from_rotation_y(std::f32::consts::FRAC_PI_2);
        world.spawn((
            Transform {
                translation: Vec3::new(1.0, 2.0, 3.0),
                rotation,
                scale: Vec3::ONE,
            },
            SceneCamera::new(90.0),
        ));
        propagate_transforms(&mut world);
        let camera = scene_camera(&world).unwrap();
        assert!((camera.position - Vec3::new(1.0, 2.0, 3.0)).length() < 1e-5);
        assert!((camera.fov - std::f32::consts::FRAC_PI_2).abs() < 1e-5);
        // Turned 90° to the left, the camera looks along −X: a point there
        // is straight ahead, at view-space −Z.
        let ahead = camera.view.transform_point3(Vec3::new(-4.0, 2.0, 3.0));
        assert!(
            (ahead - Vec3::new(0.0, 0.0, -5.0)).length() < 1e-4,
            "{ahead}"
        );
    }

    #[test]
    fn lights_become_lighting() {
        let mut world = World::new();
        let down = Quat::from_rotation_x(-std::f32::consts::FRAC_PI_2);
        world.spawn((
            Transform::from_rotation(down),
            SceneLight::sun(Vec3::ONE, 2.0),
        ));
        world.spawn((
            Transform::from_translation(Vec3::new(0.0, 3.0, 0.0))
                .mul_transform(&Transform::from_rotation(down)),
            SceneLight::spot(Vec3::X, 20.0, 8.0, 10.0, 20.0),
        ));
        world.spawn((Transform::default(), SceneLight::default()));
        let lighting = scene_lighting(&world);
        // A sun shining down sits straight above.
        assert!((lighting.sun_direction - Vec3::Y).length() < 1e-5);
        assert_eq!(lighting.sun_radiance, Vec3::splat(2.0));
        assert_eq!(lighting.lights.len(), 2);
        let spot = lighting.lights.iter().find(|l| l.spot.is_some()).unwrap();
        assert!((spot.position - Vec3::new(0.0, 3.0, 0.0)).length() < 1e-5);
        assert!((spot.spot.unwrap().direction - Vec3::NEG_Y).length() < 1e-5);
    }

    #[test]
    fn without_lights_the_default_daylight_stays() {
        assert_eq!(scene_lighting(&World::new()), Lighting::default());
    }

    #[test]
    fn cameras_and_lights_save_and_load() {
        let mut registry = SceneRegistry::new();
        crate::model::register_scene_components(&mut registry);
        let text = r#"(entities: [
            (id: 1, components: {"tessaly::Camera": (fov_degrees: 45.0)}),
            (id: 2, components: {"tessaly::Light": (kind: Spot(inner_degrees: 5.0, outer_degrees: 9.0))}),
            (id: 3, components: {"tessaly::Light": (kind: Sun, intensity: 3.0)}),
        ])"#;
        let mut world = World::new();
        world.load_scene(&registry, text).unwrap();
        assert_eq!(scene_camera(&world).unwrap().fov, 45f32.to_radians());
        let saved = world.save_scene(&registry).unwrap();
        let mut again = World::new();
        again.load_scene(&registry, &saved).unwrap();
        assert_eq!(scene_lighting(&again), scene_lighting(&world));
        assert_eq!(scene_lighting(&world).lights.len(), 1);
    }
}
