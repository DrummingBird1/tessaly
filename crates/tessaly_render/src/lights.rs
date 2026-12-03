//! Point and spot lights, culled into clusters (Clustered Forward+).
//!
//! The view frustum is divided into a grid of [`CLUSTERS_X`] by
//! [`CLUSTERS_Y`] screen tiles and [`CLUSTERS_Z`] depth slices, which grow
//! exponentially with distance. Each frame a compute pass finds the lights
//! whose range touches each cluster, and the scene shader only evaluates the
//! lights of the cluster a pixel falls into. Lights beyond the first
//! [`MAX_LIGHTS`] of a frame, and beyond the first [`MAX_LIGHTS_PER_CLUSTER`]
//! of a cluster, are ignored.

use tessaly_math::{Mat4, Vec3};

/// Screen tiles across.
pub const CLUSTERS_X: u32 = 16;
/// Screen tiles down.
pub const CLUSTERS_Y: u32 = 9;
/// Depth slices.
pub const CLUSTERS_Z: u32 = 24;
/// Number of clusters.
pub const CLUSTER_COUNT: u32 = CLUSTERS_X * CLUSTERS_Y * CLUSTERS_Z;
/// Lights per frame.
pub const MAX_LIGHTS: usize = 1024;
/// Lights per cluster.
pub const MAX_LIGHTS_PER_CLUSTER: u32 = 63;

/// Size of `Light` in `scene_common.slang`.
pub(crate) const GPU_LIGHT_SIZE: usize = 64;
/// Size of the cluster buffer: for each cluster, a count followed by
/// [`MAX_LIGHTS_PER_CLUSTER`] light indices.
pub(crate) const CLUSTER_BUFFER_SIZE: u64 =
    CLUSTER_COUNT as u64 * (1 + MAX_LIGHTS_PER_CLUSTER as u64) * 4;

/// The cone of a spot light.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spot {
    /// Direction the light shines in (normalized when used).
    pub direction: Vec3,
    /// Angle from the axis, in radians, inside which the light is at full
    /// strength.
    pub inner_angle: f32,
    /// Angle from the axis, in radians, outside which there is no light.
    pub outer_angle: f32,
}

/// A point light, or a spot light if [`spot`](Self::spot) is set.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Light {
    /// Position in world space.
    pub position: Vec3,
    /// Linear color.
    pub color: Vec3,
    /// Luminous intensity (as in glTF `KHR_lights_punctual`): the light
    /// falls off with the square of the distance from this value.
    pub intensity: f32,
    /// Distance beyond which the light has no effect.
    pub range: f32,
    /// The cone, for spot lights.
    pub spot: Option<Spot>,
}

impl Light {
    /// A point light.
    pub fn point(position: Vec3, color: Vec3, intensity: f32, range: f32) -> Self {
        Self {
            position,
            color,
            intensity,
            range,
            spot: None,
        }
    }

    /// A spot light shining from `position` in `direction`.
    pub fn spot(
        position: Vec3,
        direction: Vec3,
        color: Vec3,
        intensity: f32,
        range: f32,
        inner_angle: f32,
        outer_angle: f32,
    ) -> Self {
        Self {
            position,
            color,
            intensity,
            range,
            spot: Some(Spot {
                direction,
                inner_angle,
                outer_angle,
            }),
        }
    }

    /// Appends the GPU form of the light (`Light` in `scene_common.slang`).
    /// `view` is the camera's world-to-view matrix.
    pub(crate) fn write_gpu(&self, view: &Mat4, out: &mut Vec<u8>) {
        // Spot attenuation is saturate(cos * scale + offset); a point light
        // uses scale 0 and offset 1.
        let (direction, scale, offset) = match self.spot {
            Some(spot) => {
                let outer = spot.outer_angle.cos();
                let inner = spot.inner_angle.min(spot.outer_angle).cos();
                let scale = 1.0 / (inner - outer).max(1e-4);
                (
                    spot.direction.normalize_or(Vec3::NEG_Y),
                    scale,
                    -outer * scale,
                )
            }
            None => (Vec3::NEG_Y, 0.0, 1.0),
        };
        // Culling runs in a view space whose z grows away from the camera.
        let view_position = view.transform_point3(self.position) * Vec3::new(1.0, 1.0, -1.0);
        let radiance = self.color * self.intensity;
        for v in [
            self.position.extend(self.range.max(0.0)),
            radiance.extend(0.0),
            direction.extend(scale),
            view_position.extend(offset),
        ] {
            for f in v.to_array() {
                out.extend_from_slice(&f.to_le_bytes());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(bytes: &[u8], index: usize) -> f32 {
        f32::from_le_bytes(bytes[index * 4..index * 4 + 4].try_into().unwrap())
    }

    #[test]
    fn point_lights_have_no_cone() {
        let mut bytes = Vec::new();
        Light::point(Vec3::new(1.0, 2.0, 3.0), Vec3::ONE, 5.0, 4.0)
            .write_gpu(&Mat4::IDENTITY, &mut bytes);
        assert_eq!(bytes.len(), GPU_LIGHT_SIZE);
        assert_eq!(read(&bytes, 3), 4.0);
        assert_eq!(read(&bytes, 4), 5.0);
        // Scale 0, offset 1: full strength in every direction.
        assert_eq!(read(&bytes, 11), 0.0);
        assert_eq!(read(&bytes, 15), 1.0);
        // The identity view looks down -z, so z = 3 is 3 units behind.
        assert_eq!(read(&bytes, 14), -3.0);
    }

    #[test]
    fn spot_cone_is_full_inside_and_zero_outside() {
        let mut bytes = Vec::new();
        Light::spot(Vec3::ZERO, Vec3::NEG_Y, Vec3::ONE, 1.0, 10.0, 0.2, 0.4)
            .write_gpu(&Mat4::IDENTITY, &mut bytes);
        let (scale, offset) = (read(&bytes, 11), read(&bytes, 15));
        let attenuation = |angle: f32| (angle.cos() * scale + offset).clamp(0.0, 1.0);
        assert_eq!(attenuation(0.0), 1.0);
        assert_eq!(attenuation(0.2), 1.0);
        assert!(attenuation(0.3) > 0.0 && attenuation(0.3) < 1.0);
        assert_eq!(attenuation(0.45), 0.0);
    }

    #[test]
    fn cluster_buffer_holds_every_cluster() {
        assert_eq!(
            CLUSTER_BUFFER_SIZE,
            u64::from(CLUSTER_COUNT) * 64 * 4,
            "a count plus 63 indices is 64 words per cluster"
        );
    }
}
