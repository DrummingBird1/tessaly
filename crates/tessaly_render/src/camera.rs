//! A first-person camera controller.
//!
//! [`FpsCamera`] turns per-frame input (movement and look deltas, from any
//! input source) into a [`Camera`]. It moves in the horizontal plane like a
//! walking player, with separate up and down movement, and never rolls.

use std::f32::consts::FRAC_PI_2;

use tessaly_math::{Vec2, Vec3};

use crate::Camera;

/// The input of one frame, independent of the input device.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CameraInput {
    /// Movement wanted, each axis in -1..=1: `x` to the right, `y` up and
    /// `z` forward. Longer vectors are shortened to length 1, so diagonal
    /// movement is not faster.
    pub movement: Vec3,
    /// How far to turn, in the units of
    /// [`FpsCamera::look_sensitivity`] (such as mouse pixels): `x` to the
    /// right, `y` down.
    pub look: Vec2,
    /// Moves faster by [`FpsCamera::sprint_multiplier`].
    pub sprint: bool,
}

/// A first-person camera: a position, a heading (yaw) and a pitch.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FpsCamera {
    /// Eye position in world space.
    pub position: Vec3,
    /// Heading in radians around +Y. Zero looks along -Z; positive values
    /// turn left.
    pub yaw: f32,
    /// Pitch in radians. Positive values look up. Kept just short of
    /// straight up and down.
    pub pitch: f32,
    /// Field of view across the shorter side of the target, in radians.
    pub fov: f32,
    /// Movement speed in world units per second.
    pub speed: f32,
    /// Speed factor while sprinting.
    pub sprint_multiplier: f32,
    /// Radians turned per unit of [`CameraInput::look`].
    pub look_sensitivity: f32,
}

/// The largest pitch, just short of straight up, where the view would flip.
const MAX_PITCH: f32 = FRAC_PI_2 - 0.01;

impl FpsCamera {
    /// A camera at `position` looking towards `target`.
    pub fn looking_at(position: Vec3, target: Vec3) -> Self {
        let mut camera = Self {
            position,
            yaw: 0.0,
            pitch: 0.0,
            fov: 60f32.to_radians(),
            speed: 3.0,
            sprint_multiplier: 3.0,
            look_sensitivity: 0.003,
        };
        let d = target - position;
        if d.length_squared() > 0.0 {
            camera.yaw = (-d.x).atan2(-d.z);
            camera.pitch = d.y.atan2(d.x.hypot(d.z)).clamp(-MAX_PITCH, MAX_PITCH);
        }
        camera
    }

    /// The unit vector the camera looks along.
    pub fn forward(&self) -> Vec3 {
        let (sin_yaw, cos_yaw) = self.yaw.sin_cos();
        let (sin_pitch, cos_pitch) = self.pitch.sin_cos();
        Vec3::new(-sin_yaw * cos_pitch, sin_pitch, -cos_yaw * cos_pitch)
    }

    /// The unit vector to the right of the heading, in the horizontal plane.
    pub fn right(&self) -> Vec3 {
        let (sin_yaw, cos_yaw) = self.yaw.sin_cos();
        Vec3::new(cos_yaw, 0.0, -sin_yaw)
    }

    /// Applies one frame of input lasting `dt` seconds.
    pub fn update(&mut self, input: &CameraInput, dt: f32) {
        self.yaw -= input.look.x * self.look_sensitivity;
        self.yaw = self.yaw.rem_euclid(std::f32::consts::TAU);
        self.pitch =
            (self.pitch - input.look.y * self.look_sensitivity).clamp(-MAX_PITCH, MAX_PITCH);

        let movement = if input.movement.length_squared() > 1.0 {
            input.movement.normalize()
        } else {
            input.movement
        };
        let (sin_yaw, cos_yaw) = self.yaw.sin_cos();
        let ahead = Vec3::new(-sin_yaw, 0.0, -cos_yaw);
        let step = self.right() * movement.x + Vec3::Y * movement.y + ahead * movement.z;
        let speed = if input.sprint {
            self.speed * self.sprint_multiplier
        } else {
            self.speed
        };
        self.position += step * speed * dt;
    }

    /// The camera for rendering.
    pub fn camera(&self) -> Camera {
        Camera::look_at(self.position, self.position + self.forward(), self.fov)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: Vec3, b: Vec3) -> bool {
        (a - b).length() < 1e-4
    }

    #[test]
    fn looking_at_points_the_camera_at_the_target() {
        for target in [
            Vec3::new(0.0, 0.0, -5.0),
            Vec3::new(3.0, 1.0, 2.0),
            Vec3::new(-2.0, -1.0, 0.5),
        ] {
            let camera = FpsCamera::looking_at(Vec3::ZERO, target);
            assert!(close(camera.forward(), target.normalize()), "{target}");
        }
    }

    #[test]
    fn moves_relative_to_the_heading() {
        let mut camera = FpsCamera::looking_at(Vec3::ZERO, Vec3::NEG_Z);
        let forward = CameraInput {
            movement: Vec3::Z,
            ..CameraInput::default()
        };
        camera.update(&forward, 1.0);
        assert!(close(camera.position, Vec3::new(0.0, 0.0, -3.0)));

        // Looking up does not lift the walk off the ground.
        let mut camera = FpsCamera::looking_at(Vec3::ZERO, Vec3::new(1.0, 1.0, 0.0));
        camera.update(&forward, 1.0);
        assert!(close(camera.position, Vec3::new(3.0, 0.0, 0.0)));

        let right = CameraInput {
            movement: Vec3::X,
            ..CameraInput::default()
        };
        camera.update(&right, 1.0);
        assert!(close(camera.position, Vec3::new(3.0, 0.0, 3.0)));
    }

    #[test]
    fn diagonal_movement_is_not_faster() {
        let mut camera = FpsCamera::looking_at(Vec3::ZERO, Vec3::NEG_Z);
        let input = CameraInput {
            movement: Vec3::new(1.0, 0.0, 1.0),
            sprint: true,
            ..CameraInput::default()
        };
        camera.update(&input, 0.5);
        let expected = camera.speed * camera.sprint_multiplier * 0.5;
        assert!((camera.position.length() - expected).abs() < 1e-4);
    }

    #[test]
    fn looking_turns_and_stops_at_straight_up() {
        let mut camera = FpsCamera::looking_at(Vec3::ZERO, Vec3::NEG_Z);
        // A quarter turn to the right.
        let turn = CameraInput {
            look: Vec2::new(FRAC_PI_2 / camera.look_sensitivity, 0.0),
            ..CameraInput::default()
        };
        camera.update(&turn, 0.016);
        assert!(close(camera.forward(), Vec3::X));

        let up = CameraInput {
            look: Vec2::new(0.0, -10.0 / camera.look_sensitivity),
            ..CameraInput::default()
        };
        camera.update(&up, 0.016);
        assert_eq!(camera.pitch, MAX_PITCH);
        assert!(camera.camera().view.is_finite());
    }
}
