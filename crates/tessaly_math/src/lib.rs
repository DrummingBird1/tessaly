//! Math types for Tessaly, built on [`glam`].
//!
//! Conventions shared with the renderer (see RFC 0001): right-handed
//! coordinates with +Y up, clip-space depth in `[0, 1]`, and
//! counter-clockwise front faces.
//!
//! ```
//! use tessaly_math::{Aabb, Quat, Transform, Vec3};
//!
//! // A child one unit in front of a parent that is turned a quarter left.
//! let parent = Transform::from_rotation(Quat::from_rotation_y(std::f32::consts::FRAC_PI_2));
//! let child = Transform::from_translation(Vec3::new(0.0, 0.0, -1.0));
//! let world = parent.mul_transform(&child);
//! assert!(world.translation.abs_diff_eq(Vec3::new(-1.0, 0.0, 0.0), 1e-6));
//!
//! let bounds = Aabb::from_points([Vec3::ZERO, Vec3::ONE]);
//! assert_eq!(bounds.center(), Vec3::splat(0.5));
//! ```

pub use glam::{self, Affine3A, EulerRot, Mat3, Mat4, Quat, Vec2, Vec3, Vec3A, Vec4};

/// Position, rotation and scale of an object.
///
/// Applied in the order scale, then rotation, then translation.
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Transform {
    /// Position.
    pub translation: Vec3,
    /// Orientation.
    pub rotation: Quat,
    /// Scale along each local axis.
    pub scale: Vec3,
}

impl Transform {
    /// No translation, rotation or scaling.
    pub const IDENTITY: Self = Self {
        translation: Vec3::ZERO,
        rotation: Quat::IDENTITY,
        scale: Vec3::ONE,
    };

    /// A transform that only moves.
    pub fn from_translation(translation: Vec3) -> Self {
        Self {
            translation,
            ..Self::IDENTITY
        }
    }

    /// A transform that only rotates.
    pub fn from_rotation(rotation: Quat) -> Self {
        Self {
            rotation,
            ..Self::IDENTITY
        }
    }

    /// Returns this transform with a uniform scale.
    #[must_use]
    pub fn with_scale(self, scale: f32) -> Self {
        Self {
            scale: Vec3::splat(scale),
            ..self
        }
    }

    /// The matrix that maps local coordinates to the parent's.
    pub fn to_matrix(&self) -> Mat4 {
        Mat4::from_scale_rotation_translation(self.scale, self.rotation, self.translation)
    }

    /// Transforms a point.
    pub fn transform_point(&self, point: Vec3) -> Vec3 {
        self.translation + self.rotation * (self.scale * point)
    }

    /// Combines two transforms: the result applies `child` first, then
    /// `self`. Exact when the scale is uniform.
    #[must_use]
    pub fn mul_transform(&self, child: &Self) -> Self {
        Self {
            translation: self.transform_point(child.translation),
            rotation: self.rotation * child.rotation,
            scale: self.scale * child.scale,
        }
    }
}

impl Default for Transform {
    fn default() -> Self {
        Self::IDENTITY
    }
}

/// An axis-aligned bounding box.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Aabb {
    /// Smallest corner.
    pub min: Vec3,
    /// Largest corner.
    pub max: Vec3,
}

impl Aabb {
    /// A box that contains nothing; adding any point makes it valid.
    pub const EMPTY: Self = Self {
        min: Vec3::splat(f32::INFINITY),
        max: Vec3::splat(f32::NEG_INFINITY),
    };

    /// The smallest box containing every point, or [`EMPTY`](Self::EMPTY).
    pub fn from_points(points: impl IntoIterator<Item = Vec3>) -> Self {
        points.into_iter().fold(Self::EMPTY, Self::with_point)
    }

    /// Returns `true` if the box contains no point.
    pub fn is_empty(&self) -> bool {
        self.min.cmpgt(self.max).any()
    }

    /// The box grown to contain `point`.
    #[must_use]
    pub fn with_point(self, point: Vec3) -> Self {
        Self {
            min: self.min.min(point),
            max: self.max.max(point),
        }
    }

    /// The smallest box containing both boxes.
    #[must_use]
    pub fn union(self, other: Self) -> Self {
        Self {
            min: self.min.min(other.min),
            max: self.max.max(other.max),
        }
    }

    /// Center point.
    pub fn center(&self) -> Vec3 {
        (self.min + self.max) * 0.5
    }

    /// Half the size along each axis.
    pub fn half_extents(&self) -> Vec3 {
        (self.max - self.min) * 0.5
    }

    /// The box that contains this box after `matrix` is applied.
    #[must_use]
    pub fn transformed(&self, matrix: &Mat4) -> Self {
        if self.is_empty() {
            return *self;
        }
        // Arvo's method: transform the center, and add the absolute value of
        // the linear part applied to the half extents.
        let center = matrix.transform_point3(self.center());
        let half = self.half_extents();
        let extent = matrix.x_axis.truncate().abs() * half.x
            + matrix.y_axis.truncate().abs() * half.y
            + matrix.z_axis.truncate().abs() * half.z;
        Self {
            min: center - extent,
            max: center + extent,
        }
    }
}

/// The six planes of a view frustum, for culling.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frustum {
    /// Planes as `(normal, distance)` in `xyz` and `w`; points inside satisfy
    /// `dot(normal, p) + distance >= 0`.
    pub planes: [Vec4; 6],
}

impl Frustum {
    /// Extracts the planes of a view-projection matrix with clip-space depth
    /// in `[0, 1]` (Gribb and Hartmann).
    pub fn from_view_projection(m: &Mat4) -> Self {
        let [r0, r1, r2, r3] = [m.row(0), m.row(1), m.row(2), m.row(3)];
        let planes = [r3 + r0, r3 - r0, r3 + r1, r3 - r1, r2, r3 - r2].map(|p| {
            let length = p.truncate().length();
            if length > 0.0 { p / length } else { p }
        });
        Self { planes }
    }

    /// Returns `false` only if the box is entirely outside the frustum. It
    /// may return `true` for some boxes just outside a corner.
    pub fn intersects_aabb(&self, aabb: &Aabb) -> bool {
        if aabb.is_empty() {
            return false;
        }
        self.planes.iter().all(|plane| {
            let normal = plane.truncate();
            // The corner farthest along the plane's normal.
            let corner = Vec3::select(normal.cmpge(Vec3::ZERO), aabb.max, aabb.min);
            normal.dot(corner) + plane.w >= 0.0
        })
    }
}

/// A right-handed perspective projection with depth in `[0, 1]` whose field
/// of view `fov` (radians) spans the shorter side of the viewport, so a scene
/// framed for landscape also fits a portrait screen.
pub fn perspective_short_side(fov: f32, aspect: f32, near: f32, far: f32) -> Mat4 {
    let fov_y = if aspect < 1.0 {
        2.0 * ((fov * 0.5).tan() / aspect).atan()
    } else {
        fov
    };
    Mat4::perspective_rh(fov_y, aspect, near, far)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: Vec3, b: Vec3) -> bool {
        a.abs_diff_eq(b, 1e-5)
    }

    #[test]
    fn matrix_matches_point_transform() {
        let t = Transform {
            translation: Vec3::new(1.0, 2.0, 3.0),
            rotation: Quat::from_rotation_y(0.7),
            scale: Vec3::splat(2.0),
        };
        let p = Vec3::new(0.5, -1.0, 2.0);
        assert!(close(
            t.to_matrix().transform_point3(p),
            t.transform_point(p)
        ));
    }

    #[test]
    fn mul_transform_composes() {
        let parent = Transform {
            translation: Vec3::new(0.0, 1.0, 0.0),
            rotation: Quat::from_rotation_z(0.3),
            scale: Vec3::splat(3.0),
        };
        let child = Transform::from_translation(Vec3::X).with_scale(0.5);
        let p = Vec3::new(1.0, 2.0, -1.0);
        let combined = parent.mul_transform(&child);
        assert!(close(
            combined.transform_point(p),
            parent.transform_point(child.transform_point(p))
        ));
        assert!(
            (combined.to_matrix() - parent.to_matrix() * child.to_matrix())
                .abs()
                .to_cols_array()
                .iter()
                .all(|v| *v < 1e-5)
        );
    }

    #[test]
    fn aabb_from_points_and_transform() {
        assert!(Aabb::EMPTY.is_empty());
        let b = Aabb::from_points([Vec3::new(-1.0, 0.0, 2.0), Vec3::new(1.0, 3.0, -2.0)]);
        assert!(!b.is_empty());
        assert_eq!(b.min, Vec3::new(-1.0, 0.0, -2.0));
        assert_eq!(b.max, Vec3::new(1.0, 3.0, 2.0));
        let m =
            Mat4::from_rotation_y(std::f32::consts::FRAC_PI_2) * Mat4::from_translation(Vec3::X);
        let t = b.transformed(&m);
        // Every transformed corner lies inside the transformed box.
        for x in [b.min.x, b.max.x] {
            for y in [b.min.y, b.max.y] {
                for z in [b.min.z, b.max.z] {
                    let p = m.transform_point3(Vec3::new(x, y, z));
                    assert!(p.cmpge(t.min - 1e-5).all() && p.cmple(t.max + 1e-5).all());
                }
            }
        }
        assert!(Aabb::EMPTY.transformed(&m).is_empty());
        assert_eq!(Aabb::EMPTY.union(b), b);
    }

    #[test]
    fn frustum_culls_boxes_outside() {
        let view = Mat4::look_at_rh(Vec3::new(0.0, 0.0, 5.0), Vec3::ZERO, Vec3::Y);
        let projection = Mat4::perspective_rh(60f32.to_radians(), 1.0, 0.1, 50.0);
        let frustum = Frustum::from_view_projection(&(projection * view));
        let unit = |c: Vec3| Aabb {
            min: c - 0.5,
            max: c + 0.5,
        };
        assert!(frustum.intersects_aabb(&unit(Vec3::ZERO)));
        assert!(
            !frustum.intersects_aabb(&unit(Vec3::new(0.0, 0.0, 10.0))),
            "behind"
        );
        assert!(
            !frustum.intersects_aabb(&unit(Vec3::new(0.0, 0.0, -60.0))),
            "too far"
        );
        assert!(
            !frustum.intersects_aabb(&unit(Vec3::new(20.0, 0.0, 0.0))),
            "to the side"
        );
        assert!(frustum.intersects_aabb(&Aabb {
            min: Vec3::splat(-100.0),
            max: Vec3::splat(100.0)
        }));
        assert!(!frustum.intersects_aabb(&Aabb::EMPTY));
    }

    #[test]
    fn short_side_fov_in_portrait() {
        let fov = 45f32.to_radians();
        let landscape = perspective_short_side(fov, 2.0, 0.1, 10.0);
        let portrait = perspective_short_side(fov, 0.5, 0.1, 10.0);
        // In landscape the vertical FOV is `fov`; in portrait the horizontal
        // FOV is, so x scale in portrait equals y scale in landscape.
        assert!((landscape.y_axis.y - portrait.x_axis.x).abs() < 1e-5);
    }
}
