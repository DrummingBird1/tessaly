//! The components that put an entity into the physics world.

use serde::{Deserialize, Serialize};
use tessaly_ecs::Entity;
use tessaly_math::Vec3;

/// How a body moves.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum BodyKind {
    /// Never moves on its own: floors, walls, level geometry. Moving its
    /// `Transform` teleports it.
    Static,
    /// Moved by the simulation, which writes its `Transform`.
    Dynamic,
    /// Moved by the game through its `Transform`; pushes dynamic bodies out
    /// of the way but is not pushed back.
    Kinematic,
}

/// Makes an entity with a [`Collider`] and a `Transform` a body in the
/// [`Physics`](crate::Physics) world.
///
/// Changing any field rebuilds the body on the next step.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct RigidBody {
    /// How the body moves.
    pub kind: BodyKind,
    /// Coulomb friction, usually between 0 and 1.
    pub friction: f32,
    /// Bounciness between 0 (none) and 1.
    pub restitution: f32,
    /// How quickly linear velocity decays, per second.
    pub linear_damping: f32,
    /// How quickly angular velocity decays, per second.
    pub angular_damping: f32,
    /// Multiplies gravity for this body.
    pub gravity_scale: f32,
    /// The mass in kilograms of a dynamic body. `None` computes it from the
    /// collider's volume at a density of 1000 kg/m³.
    pub mass: Option<f32>,
    /// A sensor detects overlaps (see [`CollisionEvent`](crate::CollisionEvent))
    /// but does not collide.
    pub sensor: bool,
}

impl Default for RigidBody {
    /// A dynamic body, as tools add it.
    fn default() -> Self {
        Self::dynamic()
    }
}

impl RigidBody {
    /// A dynamic body with default material values.
    pub fn dynamic() -> Self {
        Self::new(BodyKind::Dynamic)
    }

    /// A static body with default material values.
    pub fn fixed() -> Self {
        Self::new(BodyKind::Static)
    }

    /// A kinematic body with default material values.
    pub fn kinematic() -> Self {
        Self::new(BodyKind::Kinematic)
    }

    /// A body of the given kind with default material values.
    pub fn new(kind: BodyKind) -> Self {
        Self {
            kind,
            friction: 0.2,
            restitution: 0.0,
            linear_damping: 0.05,
            angular_damping: 0.05,
            gravity_scale: 1.0,
            mass: None,
            sensor: false,
        }
    }

    /// Sets [`friction`](Self::friction).
    #[must_use]
    pub fn with_friction(mut self, friction: f32) -> Self {
        self.friction = friction;
        self
    }

    /// Sets [`restitution`](Self::restitution).
    #[must_use]
    pub fn with_restitution(mut self, restitution: f32) -> Self {
        self.restitution = restitution;
        self
    }

    /// Sets [`mass`](Self::mass).
    #[must_use]
    pub fn with_mass(mut self, mass: f32) -> Self {
        self.mass = Some(mass);
        self
    }

    /// Sets [`gravity_scale`](Self::gravity_scale).
    #[must_use]
    pub fn with_gravity_scale(mut self, scale: f32) -> Self {
        self.gravity_scale = scale;
        self
    }

    /// Sets [`sensor`](Self::sensor).
    #[must_use]
    pub fn with_sensor(mut self, sensor: bool) -> Self {
        self.sensor = sensor;
        self
    }
}

/// The shape of a body, in the entity's local space. The entity's scale
/// applies to it.
///
/// Changing it rebuilds the body on the next step.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub enum Collider {
    /// A box with the given half extents.
    Box {
        /// Half the size along each axis.
        half_extents: Vec3,
    },
    /// A sphere.
    Sphere {
        /// The radius.
        radius: f32,
    },
    /// A capsule along the Y axis.
    Capsule {
        /// Half the height of the cylinder between the two caps.
        half_height: f32,
        /// The radius of the cylinder and the caps.
        radius: f32,
    },
    /// A cylinder along the Y axis.
    Cylinder {
        /// Half the height.
        half_height: f32,
        /// The radius.
        radius: f32,
    },
    /// The convex hull of a set of points.
    ConvexHull {
        /// The points; at least four, not all in one plane.
        points: Vec<Vec3>,
    },
    /// A triangle mesh, for static and kinematic level geometry. Dynamic
    /// bodies cannot use it.
    TriangleMesh {
        /// The vertices.
        vertices: Vec<Vec3>,
        /// Three indices into `vertices` per triangle, counter-clockwise
        /// seen from the front.
        triangles: Vec<[u32; 3]>,
    },
}

impl Collider {
    /// A box with the given half extents.
    pub fn cuboid(half_x: f32, half_y: f32, half_z: f32) -> Self {
        Self::Box {
            half_extents: Vec3::new(half_x, half_y, half_z),
        }
    }

    /// A sphere.
    pub fn sphere(radius: f32) -> Self {
        Self::Sphere { radius }
    }

    /// A capsule along the Y axis.
    pub fn capsule(half_height: f32, radius: f32) -> Self {
        Self::Capsule {
            half_height,
            radius,
        }
    }
}

impl Default for Collider {
    /// A cube one unit wide, as tools add it.
    fn default() -> Self {
        Self::cuboid(0.5, 0.5, 0.5)
    }
}

/// The velocity of a body, in world space. Optional: add it to read a
/// dynamic body's velocity after each step, or to set one by writing it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Velocity {
    /// Metres per second.
    pub linear: Vec3,
    /// Radians per second around each axis.
    pub angular: Vec3,
}

/// Sent as an event (see `World::add_event`) when two bodies start or stop
/// touching. The two entities are in a fixed order (by their bits), so the
/// same pair always reads the same way.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CollisionEvent {
    /// The bodies of the two entities started touching or overlapping.
    Started(Entity, Entity),
    /// They stopped, or one of them was removed.
    Stopped(Entity, Entity),
}

/// The closest hit of [`Physics::cast_ray`](crate::Physics::cast_ray).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RayHit {
    /// The entity of the body that was hit.
    pub entity: Entity,
    /// The distance from the ray's origin to the hit.
    pub distance: f32,
    /// The hit point in world space.
    pub point: Vec3,
    /// The surface normal at the hit, pointing away from the body.
    pub normal: Vec3,
}
