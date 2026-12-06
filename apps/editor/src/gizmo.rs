//! Transform handles in the viewport: where they are drawn, which one the
//! pointer is over, and how a drag changes the selected entities.
//!
//! Everything here works on plain values, so the GUI only feeds pointer
//! rays in and writes the resulting transforms back.

use egui::{Color32, Pos2, Stroke, Vec2};
use tessaly_ecs::{Entity, Parent, World};
use tessaly_math::{Mat4, Quat, Transform, Vec3};

/// The length of an axis handle on screen, in points.
pub const HANDLE_POINTS: f32 = 90.0;

/// How close to a handle, in points, the pointer must be to grab it.
const GRAB_DISTANCE: f32 = 8.0;

/// Scale factors never go below this, so a drag cannot flip or flatten.
const MIN_SCALE: f32 = 0.01;

/// What the handles do.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    /// Move (W).
    #[default]
    Translate,
    /// Rotate (E).
    Rotate,
    /// Scale (R).
    Scale,
}

impl Mode {
    /// The label of the mode's button.
    pub fn label(self) -> &'static str {
        match self {
            Self::Translate => "Move (W)",
            Self::Rotate => "Rotate (E)",
            Self::Scale => "Scale (R)",
        }
    }

    /// The name of an undo step made with the mode.
    pub fn verb(self) -> &'static str {
        match self {
            Self::Translate => "Move",
            Self::Rotate => "Rotate",
            Self::Scale => "Scale",
        }
    }
}

/// Which axes the handles follow.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Space {
    /// The world's axes.
    #[default]
    World,
    /// The primary selection's own axes. Scaling always uses them.
    Local,
}

/// One part of the handles.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Handle {
    /// Along (or, for rotation, around) axis 0, 1 or 2 of the frame.
    Axis(usize),
    /// In the plane across axis 0, 1 or 2.
    Plane(usize),
    /// The middle: moving in the view's plane, rotating around the view
    /// direction, or scaling evenly.
    Center,
}

/// Snapping steps.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Snap {
    /// Distance, in world units.
    pub translate: f32,
    /// Angle, in radians.
    pub rotate: f32,
    /// Scale factor.
    pub scale: f32,
}

/// The snapping steps used by the editor.
pub const SNAP: Snap = Snap {
    translate: 0.25,
    rotate: 15.0 * std::f32::consts::PI / 180.0,
    scale: 0.1,
};

/// A ray from the camera through a point of the viewport.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ray {
    /// Where it starts.
    pub origin: Vec3,
    /// Its normalized direction.
    pub direction: Vec3,
}

/// The camera's axes in world space.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    /// Into the screen.
    pub forward: Vec3,
    /// To the right of the screen.
    pub right: Vec3,
    /// Up the screen.
    pub up: Vec3,
}

/// Where the handles are, how they are turned, and how long their axes
/// are in world units.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frame {
    /// The point the selection moves, turns and scales around.
    pub pivot: Vec3,
    /// The rotation of the handles' axes.
    pub orientation: Quat,
    /// The length of an axis handle.
    pub size: f32,
}

impl Frame {
    /// The frame's three axes in world space.
    pub fn axes(&self) -> [Vec3; 3] {
        [
            self.orientation * Vec3::X,
            self.orientation * Vec3::Y,
            self.orientation * Vec3::Z,
        ]
    }
}

/// A change to the selection, relative to where a drag started.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Delta {
    /// Move by an offset in world space.
    Translate(Vec3),
    /// Turn around the pivot by a rotation in world space.
    Rotate(Quat),
    /// Scale each entity along its own axes by `factors`, and the
    /// distances from the pivot along the axes of `orientation`.
    Scale {
        /// The factor for each axis.
        factors: Vec3,
        /// The axes the distances from the pivot are scaled along.
        orientation: Quat,
    },
}

/// A selected entity's transform when a change started.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Start {
    /// The entity's stable ID.
    pub id: u64,
    /// Its transform, relative to its parent.
    pub local: Transform,
    /// Its parent's world matrix, or the identity at the top level.
    pub parent: Mat4,
}

/// The world matrix of an entity, from the `Transform` of it and its
/// ancestors. It does not wait for transform propagation, so handles
/// follow an edit in the same frame.
pub fn world_matrix(world: &World, entity: Entity) -> Mat4 {
    let mut matrix = Mat4::IDENTITY;
    let mut current = Some(entity);
    // The world refuses cycles; the bound only guards against bugs.
    for _ in 0..1024 {
        let Some(e) = current else { break };
        if let Some(transform) = world.get::<Transform>(e) {
            matrix = transform.to_matrix() * matrix;
        }
        current = world.get::<Parent>(e).map(Parent::get);
    }
    matrix
}

/// The middle of some points, or `None` if there are none.
pub fn pivot(points: impl IntoIterator<Item = Vec3>) -> Option<Vec3> {
    let (sum, count) = points
        .into_iter()
        .fold((Vec3::ZERO, 0), |(sum, n), p| (sum + p, n + 1));
    (count > 0).then(|| sum / count as f32)
}

/// The transform an entity gets when `delta` is applied around `pivot` to
/// its transform at `start`.
pub fn apply(start: &Start, delta: &Delta, pivot: Vec3) -> Transform {
    let mut local = start.local;
    let position = start.parent.transform_point3(local.translation);
    let moved = match *delta {
        Delta::Translate(offset) => position + offset,
        Delta::Rotate(rotation) => {
            let (_, parent_rotation, _) = start.parent.to_scale_rotation_translation();
            local.rotation =
                (parent_rotation.inverse() * rotation * parent_rotation * local.rotation)
                    .normalize();
            pivot + rotation * (position - pivot)
        }
        Delta::Scale {
            factors,
            orientation,
        } => {
            local.scale *= factors;
            pivot + orientation * (factors * (orientation.inverse() * (position - pivot)))
        }
    };
    local.translation = start.parent.inverse().transform_point3(moved);
    local
}

fn round_to(value: f32, step: f32) -> f32 {
    if step > 0.0 {
        (value / step).round() * step
    } else {
        value
    }
}

/// The parameter of the point on the line `origin + t * axis` closest to
/// `ray`, or `None` if they are parallel.
fn along(origin: Vec3, axis: Vec3, ray: &Ray) -> Option<f32> {
    let w = origin - ray.origin;
    let b = axis.dot(ray.direction);
    let d = axis.dot(w);
    let e = ray.direction.dot(w);
    let denominator = 1.0 - b * b;
    (denominator > 1e-6).then(|| (b * e - d) / denominator)
}

/// Where `ray` meets the plane through `point` across `normal`.
fn plane_hit(point: Vec3, normal: Vec3, ray: &Ray) -> Option<Vec3> {
    let facing = normal.dot(ray.direction);
    if facing.abs() < 1e-6 {
        return None;
    }
    let t = normal.dot(point - ray.origin) / facing;
    (t >= 0.0).then(|| ray.origin + ray.direction * t)
}

/// Rounds an offset to `step` along each of `axes`.
fn snap_in(offset: Vec3, axes: &[Vec3; 3], step: f32) -> Vec3 {
    axes.iter()
        .map(|&axis| axis * round_to(offset.dot(axis), step))
        .sum()
}

/// The change made by dragging `handle` from where the pointer ray was
/// `from` to where it is `to`. Returns `None` when the rays miss what the
/// handle moves along, as when its plane is seen edge-on; the caller then
/// keeps the last change.
pub fn drag(
    mode: Mode,
    handle: Handle,
    frame: &Frame,
    view: &View,
    from: &Ray,
    to: &Ray,
    snap: Option<&Snap>,
) -> Option<Delta> {
    let axes = frame.axes();
    let pivot = frame.pivot;
    let hits = |normal: Vec3| {
        Some((
            plane_hit(pivot, normal, from)?,
            plane_hit(pivot, normal, to)?,
        ))
    };
    let distance = |axis: Vec3| Some(along(pivot, axis, to)? - along(pivot, axis, from)?);
    match mode {
        Mode::Translate => {
            let offset = match handle {
                Handle::Axis(i) => {
                    let t = distance(axes[i])?;
                    axes[i] * snap.map_or(t, |s| round_to(t, s.translate))
                }
                Handle::Plane(i) => {
                    let (a, b) = hits(axes[i])?;
                    b - a
                }
                Handle::Center => {
                    let (a, b) = hits(view.forward)?;
                    b - a
                }
            };
            let offset = match (handle, snap) {
                (Handle::Plane(_) | Handle::Center, Some(s)) => snap_in(offset, &axes, s.translate),
                _ => offset,
            };
            Some(Delta::Translate(offset))
        }
        Mode::Rotate => {
            let axis = match handle {
                Handle::Axis(i) | Handle::Plane(i) => axes[i],
                Handle::Center => view.forward,
            };
            let (a, b) = hits(axis)?;
            let (a, b) = (a - pivot, b - pivot);
            if a.length_squared() < 1e-12 || b.length_squared() < 1e-12 {
                return None;
            }
            let angle = axis.dot(a.cross(b)).atan2(a.dot(b));
            let angle = snap.map_or(angle, |s| round_to(angle, s.rotate));
            Some(Delta::Rotate(Quat::from_axis_angle(axis, angle)))
        }
        Mode::Scale => {
            let grow = |moved: f32| {
                let factor = 1.0 + moved / frame.size.max(1e-6);
                snap.map_or(factor, |s| round_to(factor, s.scale))
                    .max(MIN_SCALE)
            };
            let factors = match handle {
                Handle::Axis(i) => {
                    let mut factors = Vec3::ONE;
                    factors[i] = grow(distance(axes[i])?);
                    factors
                }
                Handle::Plane(i) => {
                    let (a, b) = hits(axes[i])?;
                    let mut factors =
                        Vec3::splat(grow((b - pivot).length() - (a - pivot).length()));
                    factors[i] = 1.0;
                    factors
                }
                Handle::Center => {
                    // Up and to the right grows, down and to the left shrinks.
                    let diagonal = (view.right + view.up).normalize();
                    let (a, b) = hits(view.forward)?;
                    Vec3::splat(grow((b - a).dot(diagonal)))
                }
            };
            Some(Delta::Scale {
                factors,
                orientation: frame.orientation,
            })
        }
    }
}

/// A piece of a handle on screen.
#[derive(Clone, Debug, PartialEq)]
pub enum Shape {
    /// A line.
    Segment([Pos2; 2]),
    /// Connected lines.
    Polyline(Vec<Pos2>),
    /// A translucent convex area with an outline.
    Quad(Vec<Pos2>),
    /// An opaque convex area.
    Solid(Vec<Pos2>),
    /// A filled circle.
    Dot(Pos2, f32),
}

/// A handle as it appears on screen.
#[derive(Clone, Debug, PartialEq)]
pub struct HandleShape {
    /// Which handle.
    pub handle: Handle,
    /// Its color when it is not hovered.
    pub color: Color32,
    /// What is drawn.
    pub shapes: Vec<Shape>,
}

/// The colors of the X, Y and Z axes.
pub const AXIS_COLORS: [Color32; 3] = [
    Color32::from_rgb(235, 75, 75),
    Color32::from_rgb(120, 205, 70),
    Color32::from_rgb(70, 135, 245),
];
const CENTER_COLOR: Color32 = Color32::from_rgb(225, 225, 225);
const HOVER_COLOR: Color32 = Color32::from_rgb(255, 215, 60);

/// A square of `half` points around `center`.
fn square(center: Pos2, half: f32) -> Vec<Pos2> {
    vec![
        center + Vec2::new(-half, -half),
        center + Vec2::new(half, -half),
        center + Vec2::new(half, half),
        center + Vec2::new(-half, half),
    ]
}

/// The handles of `mode` on screen. `project` maps a world-space point to
/// the screen, or to `None` behind the camera.
pub fn layout(
    mode: Mode,
    frame: &Frame,
    view: &View,
    project: impl Fn(Vec3) -> Option<Pos2>,
) -> Vec<HandleShape> {
    let Some(center) = project(frame.pivot) else {
        return Vec::new();
    };
    let axes = frame.axes();
    let size = frame.size;
    let at = |offset: Vec3| project(frame.pivot + offset);
    let mut handles = Vec::new();

    if mode == Mode::Rotate {
        for i in 0..3 {
            let (u, v) = (axes[(i + 1) % 3], axes[(i + 2) % 3]);
            let points: Vec<(Vec3, bool)> = (0..64)
                .map(|k| {
                    let angle = k as f32 / 64.0 * std::f32::consts::TAU;
                    let offset = (u * angle.cos() + v * angle.sin()) * size;
                    // Only the half towards the camera can be grabbed.
                    (offset, offset.dot(view.forward) <= size * 0.05)
                })
                .collect();
            let shapes = visible_runs(&points)
                .into_iter()
                .filter_map(|run| {
                    let line: Option<Vec<Pos2>> = run.into_iter().map(at).collect();
                    line.filter(|l| l.len() > 1).map(Shape::Polyline)
                })
                .collect::<Vec<_>>();
            if !shapes.is_empty() {
                handles.push(HandleShape {
                    handle: Handle::Axis(i),
                    color: AXIS_COLORS[i],
                    shapes,
                });
            }
        }
        let ring: Option<Vec<Pos2>> = (0..=64)
            .map(|k| {
                let angle = k as f32 / 64.0 * std::f32::consts::TAU;
                at((view.right * angle.cos() + view.up * angle.sin()) * size * 1.2)
            })
            .collect();
        if let Some(ring) = ring {
            handles.push(HandleShape {
                handle: Handle::Center,
                color: CENTER_COLOR,
                shapes: vec![Shape::Polyline(ring)],
            });
        }
        return handles;
    }

    // Planes first, so that axes are drawn over them.
    for (i, &normal) in axes.iter().enumerate() {
        if normal.dot(view.forward).abs() < 0.2 {
            continue; // Seen edge-on.
        }
        let (u, v) = (axes[(i + 1) % 3] * size, axes[(i + 2) % 3] * size);
        let corners: Option<Vec<Pos2>> = [(0.3, 0.3), (0.55, 0.3), (0.55, 0.55), (0.3, 0.55)]
            .into_iter()
            .map(|(a, b)| at(u * a + v * b))
            .collect();
        if let Some(corners) = corners {
            handles.push(HandleShape {
                handle: Handle::Plane(i),
                color: AXIS_COLORS[i],
                shapes: vec![Shape::Quad(corners)],
            });
        }
    }
    for (i, &axis) in axes.iter().enumerate() {
        let (Some(tip), Some(start)) = (at(axis * size), at(axis * size * 0.2)) else {
            continue;
        };
        if (tip - center).length() < 12.0 {
            continue; // Pointing at the camera.
        }
        let mut shapes = Vec::new();
        match mode {
            Mode::Translate => {
                let Some(base) = at(axis * size * 0.8) else {
                    continue;
                };
                shapes.push(Shape::Segment([start, base]));
                let across = (tip - base).normalized().rot90() * 6.0;
                shapes.push(Shape::Solid(vec![tip, base + across, base - across]));
            }
            Mode::Scale | Mode::Rotate => {
                shapes.push(Shape::Segment([start, tip]));
                shapes.push(Shape::Solid(square(tip, 5.0)));
            }
        }
        handles.push(HandleShape {
            handle: Handle::Axis(i),
            color: AXIS_COLORS[i],
            shapes,
        });
    }
    let middle = match mode {
        Mode::Translate => Shape::Dot(center, 6.0),
        _ => Shape::Solid(square(center, 6.0)),
    };
    handles.push(HandleShape {
        handle: Handle::Center,
        color: CENTER_COLOR,
        shapes: vec![middle],
    });
    handles
}

/// Splits a closed loop of points into the runs that are visible.
fn visible_runs(points: &[(Vec3, bool)]) -> Vec<Vec<Vec3>> {
    let n = points.len();
    let Some(hidden) = (0..n).find(|&k| !points[k].1) else {
        // Everything is visible: one closed line.
        let mut all: Vec<Vec3> = points.iter().map(|p| p.0).collect();
        all.extend(all.first().copied());
        return vec![all];
    };
    // Start after a hidden point, so that no run wraps around the end.
    let mut runs = Vec::new();
    let mut run = Vec::new();
    for k in 1..=n {
        let (point, visible) = points[(hidden + k) % n];
        if visible {
            run.push(point);
        } else if !run.is_empty() {
            runs.push(std::mem::take(&mut run));
        }
    }
    runs
}

fn segment_distance(p: Pos2, a: Pos2, b: Pos2) -> f32 {
    let ab = b - a;
    let t = ((p - a).dot(ab) / ab.length_sq().max(1e-6)).clamp(0.0, 1.0);
    (p - (a + ab * t)).length()
}

fn polygon_distance(p: Pos2, polygon: &[Pos2]) -> f32 {
    let n = polygon.len();
    let mut sign = 0.0f32;
    let mut inside = true;
    let mut nearest = f32::MAX;
    for k in 0..n {
        let (a, b) = (polygon[k], polygon[(k + 1) % n]);
        let cross = (b - a).x * (p - a).y - (b - a).y * (p - a).x;
        if cross != 0.0 {
            if sign == 0.0 {
                sign = cross.signum();
            } else if cross.signum() != sign {
                inside = false;
            }
        }
        nearest = nearest.min(segment_distance(p, a, b));
    }
    if inside && n >= 3 { 0.0 } else { nearest }
}

fn shape_distance(p: Pos2, shape: &Shape) -> f32 {
    match shape {
        Shape::Segment([a, b]) => segment_distance(p, *a, *b),
        Shape::Polyline(points) => points
            .windows(2)
            .map(|w| segment_distance(p, w[0], w[1]))
            .fold(f32::MAX, f32::min),
        Shape::Quad(points) | Shape::Solid(points) => polygon_distance(p, points),
        Shape::Dot(center, radius) => ((p - *center).length() - radius).max(0.0),
    }
}

/// The handle under `pointer`, if one is close enough. A handle the
/// pointer is on wins, the center before planes before axes; otherwise the
/// nearest one does.
pub fn hit(handles: &[HandleShape], pointer: Pos2) -> Option<Handle> {
    let rank = |handle: Handle| -> u8 {
        match handle {
            Handle::Center => 0,
            Handle::Plane(_) => 1,
            Handle::Axis(_) => 2,
        }
    };
    handles
        .iter()
        .filter_map(|h| {
            let distance = h
                .shapes
                .iter()
                .map(|s| shape_distance(pointer, s))
                .fold(f32::MAX, f32::min);
            (distance <= GRAB_DISTANCE).then_some((distance, rank(h.handle), h.handle))
        })
        .min_by(|a, b| {
            let key = |&(distance, rank, _): &(f32, u8, Handle)| {
                let on = distance <= 0.0;
                (!on, if on { rank } else { 0 })
            };
            key(a).cmp(&key(b)).then(a.0.total_cmp(&b.0))
        })
        .map(|(_, _, handle)| handle)
}

/// Draws the handles, `active` (being dragged) or `hovered` highlighted.
pub fn paint(painter: &egui::Painter, handles: &[HandleShape], highlight: Option<Handle>) {
    let shadow = Color32::from_black_alpha(140);
    for handle in handles {
        let lit = highlight == Some(handle.handle);
        let color = if lit { HOVER_COLOR } else { handle.color };
        let width = if lit { 3.5 } else { 2.5 };
        for shape in &handle.shapes {
            match shape {
                Shape::Segment(points) => {
                    painter.line_segment(*points, Stroke::new(width + 2.0, shadow));
                    painter.line_segment(*points, Stroke::new(width, color));
                }
                Shape::Polyline(points) => {
                    painter.line(points.clone(), Stroke::new(width + 2.0, shadow));
                    painter.line(points.clone(), Stroke::new(width, color));
                }
                Shape::Quad(points) => {
                    let alpha = if lit { 150 } else { 80 };
                    let fill =
                        Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), alpha);
                    painter.add(egui::Shape::convex_polygon(
                        points.clone(),
                        fill,
                        Stroke::new(1.5, color),
                    ));
                }
                Shape::Solid(points) => {
                    painter.add(egui::Shape::convex_polygon(
                        points.clone(),
                        color,
                        Stroke::new(1.0, shadow),
                    ));
                }
                Shape::Dot(center, radius) => {
                    painter.circle(*center, *radius, color, Stroke::new(1.0, shadow));
                }
            }
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use std::f32::consts::FRAC_PI_2;

    use super::*;

    fn close(a: Vec3, b: Vec3) -> bool {
        (a - b).length() < 1e-4
    }

    /// Whether two rotations are the same. `angle_between` is imprecise for
    /// tiny angles in `f32`, so this compares the quaternions.
    pub(crate) fn same_rotation(a: Quat, b: Quat) -> bool {
        a.dot(b).abs() > 1.0 - 1e-6
    }

    /// A camera on +Z looking down -Z, with one point per world unit.
    fn front_view() -> View {
        View {
            forward: Vec3::NEG_Z,
            right: Vec3::X,
            up: Vec3::Y,
        }
    }

    fn ray_at(x: f32, y: f32) -> Ray {
        Ray {
            origin: Vec3::new(x, y, 10.0),
            direction: Vec3::NEG_Z,
        }
    }

    fn top_level(id: u64, translation: Vec3) -> Start {
        Start {
            id,
            local: Transform::from_translation(translation),
            parent: Mat4::IDENTITY,
        }
    }

    #[test]
    fn the_pivot_is_the_middle() {
        assert_eq!(pivot([]), None);
        assert_eq!(
            pivot([
                Vec3::ZERO,
                Vec3::new(2.0, 4.0, 0.0),
                Vec3::new(1.0, -1.0, 3.0)
            ]),
            Some(Vec3::new(1.0, 1.0, 1.0))
        );
    }

    #[test]
    fn rotations_turn_entities_around_the_pivot() {
        let starts = [
            top_level(1, Vec3::new(1.0, 0.0, 0.0)),
            top_level(2, Vec3::new(3.0, 0.0, 0.0)),
        ];
        let pivot = pivot(starts.iter().map(|s| s.local.translation)).unwrap();
        assert_eq!(pivot, Vec3::new(2.0, 0.0, 0.0));
        let turn = Delta::Rotate(Quat::from_rotation_y(FRAC_PI_2));
        let moved: Vec<Transform> = starts.iter().map(|s| apply(s, &turn, pivot)).collect();
        assert!(close(moved[0].translation, Vec3::new(2.0, 0.0, 1.0)));
        assert!(close(moved[1].translation, Vec3::new(2.0, 0.0, -1.0)));
        for t in &moved {
            assert!(same_rotation(t.rotation, Quat::from_rotation_y(FRAC_PI_2)));
        }
    }

    #[test]
    fn scaling_spreads_entities_from_the_pivot_along_the_frame() {
        let start = top_level(1, Vec3::new(1.0, 1.0, 0.0));
        let delta = Delta::Scale {
            factors: Vec3::new(2.0, 1.0, 1.0),
            orientation: Quat::IDENTITY,
        };
        let t = apply(&start, &delta, Vec3::ZERO);
        assert!(close(t.translation, Vec3::new(2.0, 1.0, 0.0)));
        assert_eq!(t.scale, Vec3::new(2.0, 1.0, 1.0));
    }

    #[test]
    fn children_move_in_world_space_under_a_turned_parent() {
        // The parent is turned a quarter around Y and doubled in size.
        let parent = Transform {
            translation: Vec3::new(5.0, 0.0, 0.0),
            rotation: Quat::from_rotation_y(FRAC_PI_2),
            scale: Vec3::splat(2.0),
        }
        .to_matrix();
        let start = Start {
            id: 1,
            local: Transform::from_translation(Vec3::X),
            parent,
        };
        let world_before = parent.transform_point3(Vec3::X);
        let t = apply(&start, &Delta::Translate(Vec3::Y), Vec3::ZERO);
        let world_after = parent.transform_point3(t.translation);
        assert!(close(world_after, world_before + Vec3::Y));

        // A world rotation keeps the child's world orientation in step.
        let turn = Quat::from_rotation_x(0.5);
        let t = apply(&start, &Delta::Rotate(turn), world_before);
        let world_rotation = parent.to_scale_rotation_translation().1 * t.rotation;
        assert!(same_rotation(
            world_rotation,
            turn * Quat::from_rotation_y(FRAC_PI_2)
        ));
        assert!(close(parent.transform_point3(t.translation), world_before));
    }

    #[test]
    fn dragging_an_axis_moves_along_it_and_snaps() {
        let frame = Frame {
            pivot: Vec3::ZERO,
            orientation: Quat::IDENTITY,
            size: 1.0,
        };
        let view = front_view();
        let delta = drag(
            Mode::Translate,
            Handle::Axis(0),
            &frame,
            &view,
            &ray_at(0.5, 0.0),
            &ray_at(1.6, 0.7),
            None,
        );
        // Only the X part of the pointer's motion counts.
        let Some(Delta::Translate(offset)) = delta else {
            panic!("{delta:?}");
        };
        assert!(close(offset, Vec3::new(1.1, 0.0, 0.0)), "{offset}");
        let snapped = drag(
            Mode::Translate,
            Handle::Axis(0),
            &frame,
            &view,
            &ray_at(0.5, 0.0),
            &ray_at(1.6, 0.7),
            Some(&SNAP),
        );
        assert_eq!(snapped, Some(Delta::Translate(Vec3::new(1.0, 0.0, 0.0))));
        // The Z axis points at this camera: nothing to drag along.
        let along_z = drag(
            Mode::Translate,
            Handle::Axis(2),
            &frame,
            &view,
            &ray_at(0.0, 0.0),
            &ray_at(1.0, 0.0),
            None,
        );
        assert_eq!(along_z, None);
    }

    #[test]
    fn dragging_a_plane_or_the_center_moves_in_it() {
        let frame = Frame {
            pivot: Vec3::new(0.0, 0.0, -2.0),
            orientation: Quat::IDENTITY,
            size: 1.0,
        };
        let view = front_view();
        let delta = drag(
            Mode::Translate,
            Handle::Plane(2),
            &frame,
            &view,
            &ray_at(0.3, 0.3),
            &ray_at(1.0, -0.4),
            Some(&SNAP),
        );
        assert_eq!(delta, Some(Delta::Translate(Vec3::new(0.75, -0.75, 0.0))));
        let center = drag(
            Mode::Translate,
            Handle::Center,
            &frame,
            &view,
            &ray_at(0.0, 0.0),
            &ray_at(0.0, 2.0),
            None,
        );
        assert_eq!(center, Some(Delta::Translate(Vec3::new(0.0, 2.0, 0.0))));
    }

    #[test]
    fn dragging_a_ring_turns_by_the_swept_angle() {
        let frame = Frame {
            pivot: Vec3::ZERO,
            orientation: Quat::IDENTITY,
            size: 1.0,
        };
        let view = front_view();
        // A quarter turn around Z, from +X to +Y: counterclockwise.
        let delta = drag(
            Mode::Rotate,
            Handle::Axis(2),
            &frame,
            &view,
            &ray_at(1.0, 0.0),
            &ray_at(0.1, 1.0),
            Some(&SNAP),
        );
        let Some(Delta::Rotate(rotation)) = delta else {
            panic!("{delta:?}");
        };
        // 84 degrees snaps to 90.
        assert!(same_rotation(rotation, Quat::from_rotation_z(FRAC_PI_2)));
    }

    #[test]
    fn dragging_scale_handles_grows_and_never_flips() {
        let frame = Frame {
            pivot: Vec3::ZERO,
            orientation: Quat::IDENTITY,
            size: 2.0,
        };
        let view = front_view();
        let scale = |handle, from: Ray, to: Ray| match drag(
            Mode::Scale,
            handle,
            &frame,
            &view,
            &from,
            &to,
            None,
        ) {
            Some(Delta::Scale { factors, .. }) => factors,
            other => panic!("{other:?}"),
        };
        let grown = scale(Handle::Axis(1), ray_at(0.0, 2.0), ray_at(0.0, 3.0));
        assert!(close(grown, Vec3::new(1.0, 1.5, 1.0)), "{grown}");
        let flat = scale(Handle::Axis(1), ray_at(0.0, 2.0), ray_at(0.0, -9.0));
        assert_eq!(flat.y, MIN_SCALE);
        let even = scale(Handle::Center, ray_at(0.0, 0.0), ray_at(1.0, 1.0));
        assert!((even.x - (1.0 + 2f32.sqrt() / 2.0)).abs() < 1e-4, "{even}");
        assert_eq!(even.x, even.z);
        let plane = scale(Handle::Plane(2), ray_at(1.0, 0.0), ray_at(2.0, 0.0));
        assert!(close(plane, Vec3::new(1.5, 1.5, 1.0)), "{plane}");
    }

    #[test]
    fn handles_are_laid_out_and_hit() {
        let frame = Frame {
            pivot: Vec3::ZERO,
            orientation: Quat::IDENTITY,
            size: 100.0,
        };
        // Looking down -Z from slightly to the right and above, so all
        // three axes show; one point per world unit, Y up the screen.
        let view = View {
            forward: Vec3::new(-0.3, -0.3, -1.0).normalize(),
            right: Vec3::X,
            up: Vec3::Y,
        };
        let project = |p: Vec3| Some(Pos2::new(200.0 + p.x + p.z * 0.4, 200.0 - p.y + p.z * 0.3));
        let handles = layout(Mode::Translate, &frame, &view, project);
        let kinds: Vec<Handle> = handles.iter().map(|h| h.handle).collect();
        assert!(kinds.contains(&Handle::Axis(0)) && kinds.contains(&Handle::Axis(1)));
        assert!(kinds.contains(&Handle::Plane(2)) && kinds.contains(&Handle::Center));
        assert_eq!(hit(&handles, Pos2::new(200.0, 200.0)), Some(Handle::Center));
        assert_eq!(
            hit(&handles, Pos2::new(270.0, 202.0)),
            Some(Handle::Axis(0))
        );
        assert_eq!(
            hit(&handles, Pos2::new(200.0, 130.0)),
            Some(Handle::Axis(1))
        );
        assert_eq!(
            hit(&handles, Pos2::new(242.0, 158.0)),
            Some(Handle::Plane(2))
        );
        assert_eq!(hit(&handles, Pos2::new(350.0, 350.0)), None);

        let rings = layout(Mode::Rotate, &frame, &view, project);
        assert_eq!(rings.len(), 4);
        // The Z ring faces the camera: its whole circle is shown.
        assert_eq!(hit(&rings, Pos2::new(270.7, 129.3)), Some(Handle::Axis(2)));
        assert_eq!(hit(&rings, Pos2::new(320.0, 200.0)), Some(Handle::Center));

        let scale = layout(Mode::Scale, &frame, &view, project);
        assert_eq!(hit(&scale, Pos2::new(203.0, 197.0)), Some(Handle::Center));

        // Behind the camera, nothing is drawn.
        assert!(layout(Mode::Translate, &frame, &view, |_| None).is_empty());
    }

    #[test]
    fn hidden_points_split_a_ring_into_runs() {
        let point = |k: usize, visible: bool| (Vec3::splat(k as f32), visible);
        let all: Vec<_> = (0..4).map(|k| point(k, true)).collect();
        assert_eq!(visible_runs(&all).len(), 1);
        assert_eq!(visible_runs(&all)[0].len(), 5, "closed");
        let half = [
            point(0, true),
            point(1, false),
            point(2, false),
            point(3, true),
        ];
        // Points 3 and 0 are neighbors on the loop: one run.
        assert_eq!(
            visible_runs(&half),
            vec![vec![Vec3::splat(3.0), Vec3::splat(0.0)]]
        );
    }

    #[test]
    fn world_matrices_follow_the_parents() {
        let mut world = World::new();
        let parent = world.spawn((Transform::from_translation(Vec3::X),));
        let child = world.spawn((Transform::from_translation(Vec3::Y),));
        world.set_parent(child, parent).unwrap();
        let matrix = world_matrix(&world, child);
        assert!(close(
            matrix.transform_point3(Vec3::ZERO),
            Vec3::new(1.0, 1.0, 0.0)
        ));
    }
}
