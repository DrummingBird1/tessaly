//! New projects from templates.

use std::path::Path;

use tessaly::ecs::{Name, World};
use tessaly::math::{Mat4, Quat, Transform, Vec3};
use tessaly::physics::{Collider, RigidBody};
use tessaly::platform::{MANIFEST_FILE, Manifest};
use tessaly::render::Model;
use tessaly::render::view::{SceneCamera, SceneLight};

/// The scene a new project starts with.
pub(crate) const START_SCENE: &str = "scenes/main.scene.ron";

/// What a new project contains.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Template {
    /// An empty scene.
    Empty,
    /// A camera, a sun, the ground and a crate that falls onto it.
    ThreeDStarter,
}

impl Template {
    pub(crate) fn parse(name: &str) -> Option<Self> {
        match name {
            "empty" => Some(Self::Empty),
            "3d-starter" => Some(Self::ThreeDStarter),
            _ => None,
        }
    }
}

/// A transform at `position` whose −Z axis points at `target`.
fn looking_at(position: Vec3, target: Vec3) -> Transform {
    let (_, rotation, _) = Mat4::look_at_rh(position, target, Vec3::Y)
        .inverse()
        .to_scale_rotation_translation();
    Transform {
        translation: position,
        rotation,
        scale: Vec3::ONE,
    }
}

/// The world of a template's start scene.
pub(crate) fn world(template: Template) -> World {
    let mut world = World::new();
    if template == Template::Empty {
        return world;
    }
    world.spawn((
        Name::new("Camera"),
        looking_at(Vec3::new(0.0, 3.0, 9.0), Vec3::new(0.0, 0.5, 0.0)),
        SceneCamera::default(),
    ));
    world.spawn((
        Name::new("Sun"),
        // Shining down from behind the camera's left shoulder.
        looking_at(Vec3::ZERO, Vec3::new(0.4, -1.0, -0.6)),
        SceneLight::sun(Vec3::new(1.0, 0.96, 0.9), 3.2),
    ));
    world.spawn((
        Name::new("Ground"),
        Transform {
            scale: Vec3::new(20.0, 1.0, 20.0),
            ..Transform::default()
        },
        Model::new("builtin:plane"),
        RigidBody::fixed(),
        Collider::cuboid(0.5, 0.01, 0.5),
    ));
    world.spawn((
        Name::new("Crate"),
        Transform {
            translation: Vec3::new(0.0, 3.0, 0.0),
            rotation: Quat::from_euler(tessaly::math::EulerRot::XYZ, 0.4, 0.3, 0.2),
            scale: Vec3::ONE,
        },
        Model::new("builtin:cube"),
        RigidBody::dynamic(),
        Collider::cuboid(0.5, 0.5, 0.5),
    ));
    world
}

/// Creates a project from `template` in `dir`, which must not exist or be
/// empty.
pub(crate) fn create(dir: &Path, template: Template) -> Result<(), String> {
    let not_empty = std::fs::read_dir(dir).is_ok_and(|mut entries| entries.next().is_some());
    if not_empty {
        return Err(format!(
            "{} is not empty; new projects go into a new or empty folder",
            dir.display()
        ));
    }
    let absolute = std::path::absolute(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let name = absolute
        .file_name()
        .map_or_else(|| "game".to_owned(), |n| n.to_string_lossy().into_owned());
    let scene = world(template)
        .save_scene(&tessaly::scene_registry())
        .map_err(|e| format!("cannot save the scene: {e}"))?;
    let write = |relative: &str, text: &str| -> Result<(), String> {
        let path = dir.join(relative);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
        }
        std::fs::write(&path, text).map_err(|e| format!("{}: {e}", path.display()))
    };
    write(START_SCENE, &scene)?;
    write(MANIFEST_FILE, &Manifest::new(name, START_SCENE).to_toml())?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tessaly::play::{PlayOptions, ScenePlayer};

    #[test]
    fn the_crate_falls_and_rests_on_the_ground() {
        let text = world(Template::ThreeDStarter)
            .save_scene(&tessaly::scene_registry())
            .unwrap();
        let mut player = ScenePlayer::new(".", &text, &PlayOptions::silent()).unwrap();
        let camera = player.camera();
        assert_eq!(camera.position, Vec3::new(0.0, 3.0, 9.0));
        let sun = player.lighting().sun_direction;
        assert!(sun.y > 0.5, "the sun is above: {sun}");
        for _ in 0..240 {
            player.update(1.0 / 60.0);
        }
        let height = player
            .world()
            .query::<(&Name, &Transform)>()
            .into_iter()
            .find(|(name, _)| name.as_str() == "Crate")
            .map(|(_, t)| t.translation.y)
            .unwrap();
        assert!((0.4..0.8).contains(&height), "{height}");
    }

    #[test]
    fn the_empty_template_is_empty() {
        assert_eq!(world(Template::Empty).len(), 0);
    }
}
