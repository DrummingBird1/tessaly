//! The 3D viewport's camera and picking.

use egui::{Key, PointerButton, Response, Ui};
use tessaly_math::{Aabb, Vec3, Vec4};
use tessaly_render::Camera;

use crate::gizmo::{Ray, View};

/// Field of view across the viewport's shorter side.
const FOV: f32 = 60.0 * std::f32::consts::PI / 180.0;

/// A camera that orbits a point: drag with the right button to orbit, with
/// the middle button (or Shift and the right button) to pan, scroll to
/// zoom, and hold the right button and use WASDQE to fly.
#[derive(Clone, Debug, PartialEq)]
pub struct OrbitCamera {
    /// The point the camera looks at.
    pub target: Vec3,
    /// Rotation around the vertical axis, in radians.
    pub yaw: f32,
    /// Rotation above the horizon, in radians.
    pub pitch: f32,
    /// Distance from the target.
    pub distance: f32,
}

impl Default for OrbitCamera {
    fn default() -> Self {
        Self {
            target: Vec3::ZERO,
            yaw: 0.6,
            pitch: 0.45,
            distance: 8.0,
        }
    }
}

impl OrbitCamera {
    /// The camera's position.
    pub fn position(&self) -> Vec3 {
        let direction = Vec3::new(
            self.pitch.cos() * self.yaw.sin(),
            self.pitch.sin(),
            self.pitch.cos() * self.yaw.cos(),
        );
        self.target + direction * self.distance
    }

    /// The camera for rendering.
    pub fn camera(&self) -> Camera {
        let mut camera = Camera::look_at(self.position(), self.target, FOV);
        camera.near = (self.distance * 0.005).clamp(0.01, 0.5);
        camera.far = (self.distance * 50.0).max(200.0);
        camera
    }

    /// Looks at `bounds` from the current direction.
    pub fn frame(&mut self, bounds: &Aabb) {
        if bounds.is_empty() {
            return;
        }
        self.target = bounds.center();
        let radius = bounds.half_extents().length().max(0.1);
        self.distance = radius / (FOV * 0.5).tan() * 1.2;
    }

    /// Moves the camera from the input over the viewport. `dt` is the frame
    /// time in seconds. Returns whether it moved.
    pub fn handle_input(&mut self, ui: &Ui, response: &Response, dt: f32) -> bool {
        let before = self.clone();
        let delta = response.drag_delta();
        let shift = ui.input(|i| i.modifiers.shift);
        if response.dragged_by(PointerButton::Middle)
            || response.dragged_by(PointerButton::Secondary) && shift
        {
            self.pan(delta.x, delta.y);
        } else if response.dragged_by(PointerButton::Secondary) {
            self.yaw -= delta.x * 0.008;
            self.pitch = (self.pitch + delta.y * 0.008).clamp(-1.55, 1.55);
        }
        if response.hovered() {
            let scroll = ui.input(|i| i.smooth_scroll_delta.y);
            if scroll != 0.0 {
                self.distance = (self.distance * (-scroll * 0.002).exp()).clamp(0.05, 5000.0);
            }
        }
        if response.dragged_by(PointerButton::Secondary) {
            let (forward, right) = self.axes();
            let speed = self.distance.max(1.0) * dt;
            let mut motion = Vec3::ZERO;
            ui.input(|i| {
                let keys = [
                    (Key::W, forward),
                    (Key::S, -forward),
                    (Key::D, right),
                    (Key::A, -right),
                    (Key::E, Vec3::Y),
                    (Key::Q, -Vec3::Y),
                ];
                for (key, direction) in keys {
                    if i.key_down(key) {
                        motion += direction;
                    }
                }
            });
            self.target += motion * speed;
        }
        *self != before
    }

    /// The camera's forward, right and up directions.
    pub fn view(&self) -> View {
        let (forward, right) = self.axes();
        View {
            forward,
            right,
            up: right.cross(forward),
        }
    }

    /// [`ray`](Self::ray) as a [`Ray`].
    pub fn pointer_ray(&self, point: [f32; 2], size: [f32; 2]) -> Ray {
        let (origin, direction) = self.ray(point, size);
        Ray { origin, direction }
    }

    fn axes(&self) -> (Vec3, Vec3) {
        let forward = (self.target - self.position()).normalize_or(Vec3::NEG_Z);
        let right = forward.cross(Vec3::Y).normalize_or(Vec3::X);
        (forward, right)
    }

    fn pan(&mut self, dx: f32, dy: f32) {
        let (forward, right) = self.axes();
        let up = right.cross(forward);
        let scale = self.distance * 0.0015;
        self.target += (-right * dx + up * dy) * scale;
    }

    /// The ray through a point of the viewport, given in pixels from its
    /// top-left corner, as an origin and a normalized direction.
    pub fn ray(&self, point: [f32; 2], size: [f32; 2]) -> (Vec3, Vec3) {
        let camera = self.camera();
        let aspect = size[0] / size[1].max(1.0);
        let view_projection = camera.projection(aspect) * camera.view;
        let ndc_x = point[0] / size[0] * 2.0 - 1.0;
        let ndc_y = 1.0 - point[1] / size[1] * 2.0;
        let far = view_projection.inverse() * Vec4::new(ndc_x, ndc_y, 0.5, 1.0);
        let far = far.truncate() / far.w;
        let origin = camera.position;
        (origin, (far - origin).normalize_or(Vec3::NEG_Z))
    }

    /// Projects a world-space point to viewport pixels, or `None` if it is
    /// behind the camera.
    pub fn project(&self, point: Vec3, size: [f32; 2]) -> Option<[f32; 2]> {
        let camera = self.camera();
        let aspect = size[0] / size[1].max(1.0);
        let clip: Vec4 = camera.projection(aspect) * camera.view * point.extend(1.0);
        if clip.w <= 1e-4 {
            return None;
        }
        let ndc = clip.truncate() / clip.w;
        Some([(ndc.x + 1.0) * 0.5 * size[0], (1.0 - ndc.y) * 0.5 * size[1]])
    }
}

/// The twelve edges of a box, as pairs of corners.
pub fn box_edges(bounds: &Aabb) -> Vec<(Vec3, Vec3)> {
    let corner = |i: usize| {
        Vec3::new(
            if i & 1 == 0 {
                bounds.min.x
            } else {
                bounds.max.x
            },
            if i & 2 == 0 {
                bounds.min.y
            } else {
                bounds.max.y
            },
            if i & 4 == 0 {
                bounds.min.z
            } else {
                bounds.max.z
            },
        )
    };
    let mut edges = Vec::with_capacity(12);
    for i in 0..8 {
        for bit in [1, 2, 4] {
            if i & bit == 0 {
                edges.push((corner(i), corner(i | bit)));
            }
        }
    }
    edges
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_center_ray_points_at_the_target() {
        let camera = OrbitCamera::default();
        let (origin, direction) = camera.ray([400.0, 300.0], [800.0, 600.0]);
        let expected = (camera.target - origin).normalize();
        assert!(
            direction.dot(expected) > 0.9999,
            "{direction} vs {expected}"
        );
    }

    #[test]
    fn projection_and_rays_agree() {
        let camera = OrbitCamera {
            target: Vec3::new(1.0, 2.0, 3.0),
            ..OrbitCamera::default()
        };
        let size = [640.0, 480.0];
        let point = Vec3::new(1.5, 2.2, 2.5);
        let pixel = camera.project(point, size).unwrap();
        let (origin, direction) = camera.ray(pixel, size);
        let to_point = (point - origin).normalize();
        assert!(direction.dot(to_point) > 0.9999);
    }

    #[test]
    fn framing_keeps_the_bounds_in_view() {
        let mut camera = OrbitCamera::default();
        let bounds = Aabb {
            min: Vec3::splat(10.0),
            max: Vec3::splat(14.0),
        };
        camera.frame(&bounds);
        assert_eq!(camera.target, Vec3::splat(12.0));
        for (a, _) in box_edges(&bounds) {
            let [x, y] = camera.project(a, [800.0, 800.0]).unwrap();
            assert!((0.0..=800.0).contains(&x) && (0.0..=800.0).contains(&y));
        }
    }

    #[test]
    fn boxes_have_twelve_edges() {
        let bounds = Aabb {
            min: Vec3::ZERO,
            max: Vec3::ONE,
        };
        let edges = box_edges(&bounds);
        assert_eq!(edges.len(), 12);
        assert!(edges.iter().all(|(a, b)| (*a - *b).length() == 1.0));
    }
}
