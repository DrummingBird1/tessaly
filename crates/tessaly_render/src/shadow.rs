//! Cascaded shadow maps for the sun.
//!
//! The camera's view range up to [`ShadowSettings::max_distance`] is split
//! into [`CASCADES`] slices, nearer slices being shorter. Each slice gets an
//! orthographic projection along the sun direction that covers its bounding
//! sphere. Using a sphere keeps the projection's size constant as the camera
//! turns, and snapping its position to whole texels keeps shadow edges from
//! shimmering as the camera moves. The cascades are rendered into the four
//! quadrants of one depth atlas.

use tessaly_math::glam::Vec4Swizzles;
use tessaly_math::{Aabb, Mat4, Vec3, Vec4, perspective_short_side};

use crate::scene::Camera;

/// Number of shadow cascades.
pub const CASCADES: usize = 4;

/// How the sun's shadows are rendered.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct ShadowSettings {
    /// Whether the sun casts shadows.
    pub enabled: bool,
    /// Size of each cascade in texels. The atlas is twice this in each
    /// direction.
    pub resolution: u32,
    /// Shadows end at this distance from the camera (or at the camera's far
    /// plane, if that is closer).
    pub max_distance: f32,
    /// Blend between uniform (0) and logarithmic (1) cascade splits.
    pub split_lambda: f32,
    /// Offset of the receiving point along its normal, in shadow texels.
    pub normal_bias: f32,
    /// Depth offset in the shadow map's depth range (0 to 1).
    pub depth_bias: f32,
}

impl Default for ShadowSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            resolution: 1024,
            max_distance: 60.0,
            split_lambda: 0.75,
            normal_bias: 1.5,
            depth_bias: 0.0005,
        }
    }
}

/// The cascades of one frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Cascades {
    /// World to shadow clip space, per cascade.
    pub matrices: [Mat4; CASCADES],
    /// Far end of each cascade as a distance along the camera's view axis.
    pub splits: [f32; CASCADES],
    /// World-space size of one shadow texel, per cascade.
    pub texel_sizes: [f32; CASCADES],
}

/// Where cascades split the range from `near` to `far`: the practical split
/// scheme, a blend of uniform and logarithmic splits.
pub(crate) fn split_distances(near: f32, far: f32, lambda: f32) -> [f32; CASCADES] {
    std::array::from_fn(|i| {
        let t = (i + 1) as f32 / CASCADES as f32;
        let uniform = near + (far - near) * t;
        let log = near * (far / near).powf(t);
        uniform + (log - uniform) * lambda
    })
}

/// Computes the cascades for `camera` with a target of `aspect`, a sun
/// shining from `sun` (towards the sun, normalized) and shadow casters
/// inside `casters`.
pub(crate) fn compute_cascades(
    camera: &Camera,
    aspect: f32,
    sun: Vec3,
    casters: &Aabb,
    settings: &ShadowSettings,
) -> Cascades {
    let far = settings.max_distance.min(camera.far).max(camera.near * 2.0);
    let splits = split_distances(camera.near, far, settings.split_lambda);
    let up = if sun.y.abs() > 0.99 { Vec3::Z } else { Vec3::Y };
    let light_view = Mat4::look_to_rh(Vec3::ZERO, -sun, up);
    let resolution = settings.resolution.max(1) as f32;

    let mut matrices = [Mat4::IDENTITY; CASCADES];
    let mut texel_sizes = [0.0; CASCADES];
    let mut slice_near = camera.near;
    for (i, &slice_far) in splits.iter().enumerate() {
        let corners = slice_corners(camera, aspect, slice_near, slice_far);
        let center = corners.iter().copied().sum::<Vec3>() / corners.len() as f32;
        let radius = corners
            .iter()
            .map(|c| c.distance(center))
            .fold(0.0_f32, f32::max);
        // Rounding the radius keeps the projection's size from changing with
        // floating-point noise as the camera turns.
        let radius = (radius * 16.0).ceil() / 16.0;
        let texel = 2.0 * radius / resolution;

        // Snap the center to whole texels in light space.
        let light_center = light_view.transform_point3(center);
        let snapped = Vec3::new(
            (light_center.x / texel).floor() * texel,
            (light_center.y / texel).floor() * texel,
            light_center.z,
        );

        // The depth range covers the slice and every caster between it and
        // the sun. Light space looks down -z, so larger z is closer.
        let mut z_max = light_center.z + radius;
        let mut z_min = light_center.z - radius;
        if !casters.is_empty() {
            let bounds = casters.transformed(&light_view);
            z_max = z_max.max(bounds.max.z);
            z_min = z_min.min(bounds.min.z);
        }
        let padding = (z_max - z_min) * 0.01 + texel;
        let projection = Mat4::orthographic_rh(
            snapped.x - radius,
            snapped.x + radius,
            snapped.y - radius,
            snapped.y + radius,
            -(z_max + padding),
            -(z_min - padding),
        );
        matrices[i] = projection * light_view;
        texel_sizes[i] = texel;
        slice_near = slice_far;
    }

    Cascades {
        matrices,
        splits,
        texel_sizes,
    }
}

/// The eight world-space corners of the camera frustum between `near` and
/// `far`.
fn slice_corners(camera: &Camera, aspect: f32, near: f32, far: f32) -> [Vec3; 8] {
    let projection = perspective_short_side(camera.fov, aspect, near, far);
    let inverse = (projection * camera.view).inverse();
    let mut corners = [Vec3::ZERO; 8];
    for (i, corner) in corners.iter_mut().enumerate() {
        let ndc = Vec4::new(
            if i & 1 == 0 { -1.0 } else { 1.0 },
            if i & 2 == 0 { -1.0 } else { 1.0 },
            if i & 4 == 0 { 0.0 } else { 1.0 },
            1.0,
        );
        let world = inverse * ndc;
        *corner = world.xyz() / world.w;
    }
    corners
}

#[cfg(test)]
mod tests {
    use super::*;

    fn camera() -> Camera {
        Camera::look_at(Vec3::new(3.0, 4.0, 10.0), Vec3::ZERO, 1.0)
    }

    #[test]
    fn splits_increase_and_end_at_far() {
        let splits = split_distances(0.1, 100.0, 0.75);
        assert!(splits.windows(2).all(|w| w[0] < w[1]));
        assert!((splits[CASCADES - 1] - 100.0).abs() < 1e-3);
        // Logarithmic splits make the first cascade much shorter.
        assert!(splits[0] < 100.0 / CASCADES as f32);
    }

    #[test]
    fn each_cascade_contains_its_slice() {
        let settings = ShadowSettings::default();
        let camera = camera();
        let sun = Vec3::new(0.4, 1.0, 0.3).normalize();
        let casters = Aabb::from_points([Vec3::splat(-20.0), Vec3::splat(20.0)]);
        let cascades = compute_cascades(&camera, 16.0 / 9.0, sun, &casters, &settings);
        let mut near = camera.near;
        for i in 0..CASCADES {
            for corner in slice_corners(&camera, 16.0 / 9.0, near, cascades.splits[i]) {
                let clip = cascades.matrices[i].project_point3(corner);
                assert!(
                    clip.x.abs() <= 1.0 + 1e-4 && clip.y.abs() <= 1.0 + 1e-4,
                    "cascade {i} misses {corner}: {clip}"
                );
                assert!((0.0..=1.0).contains(&clip.z), "cascade {i} depth {clip}");
            }
            near = cascades.splits[i];
        }
    }

    #[test]
    fn casters_towards_the_sun_are_inside_the_depth_range() {
        let settings = ShadowSettings::default();
        let camera = camera();
        let sun = Vec3::Y;
        // A caster high above the view, outside every slice.
        let caster = Vec3::new(0.0, 15.0, 0.0);
        let casters = Aabb::from_points([Vec3::splat(-1.0), caster]);
        let cascades = compute_cascades(&camera, 1.0, sun, &casters, &settings);
        let clip = cascades.matrices[CASCADES - 1].project_point3(caster);
        assert!((0.0..=1.0).contains(&clip.z), "caster depth {}", clip.z);
    }

    #[test]
    fn small_camera_moves_keep_texel_alignment() {
        // Moving the camera by less than a texel shifts the projection by a
        // whole number of texels (often zero), never a fraction.
        let settings = ShadowSettings::default();
        let sun = Vec3::new(0.4, 1.0, 0.3).normalize();
        let casters = Aabb::EMPTY;
        let a = camera();
        let mut b = a;
        let offset = Vec3::new(0.013, 0.0, 0.007);
        b.position += offset;
        b.view = Mat4::look_at_rh(b.position, offset, Vec3::Y);
        let ca = compute_cascades(&a, 1.0, sun, &casters, &settings);
        let cb = compute_cascades(&b, 1.0, sun, &casters, &settings);
        for i in 0..CASCADES {
            if ca.texel_sizes[i] != cb.texel_sizes[i] {
                continue;
            }
            // The same world point lands on the same sub-texel position.
            let pa = ca.matrices[i].project_point3(Vec3::ZERO);
            let pb = cb.matrices[i].project_point3(Vec3::ZERO);
            let texels = (pa.truncate() - pb.truncate()) * settings.resolution as f32 / 2.0;
            assert!(
                (texels - texels.round()).abs().max_element() < 1e-2,
                "cascade {i} moved by {texels} texels"
            );
        }
    }
}
