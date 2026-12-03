//! Math types for Tessaly, built on [`glam`].
//!
//! Conventions shared with the renderer (see RFC 0001): right-handed
//! coordinates with +Y up, clip-space depth in `[0, 1]`, and
//! counter-clockwise front faces.

pub use glam::{self, Affine3A, EulerRot, Mat3, Mat4, Quat, Vec2, Vec3, Vec3A, Vec4};

/// Position, rotation and scale of an object.
///
/// Applied in the order scale, then rotation, then translation.
#[derive(Clone, Copy, Debug, PartialEq)]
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
    fn short_side_fov_in_portrait() {
        let fov = 45f32.to_radians();
        let landscape = perspective_short_side(fov, 2.0, 0.1, 10.0);
        let portrait = perspective_short_side(fov, 0.5, 0.1, 10.0);
        // In landscape the vertical FOV is `fov`; in portrait the horizontal
        // FOV is, so x scale in portrait equals y scale in landscape.
        assert!((landscape.y_axis.y - portrait.x_axis.x).abs() < 1e-5);
    }
}
