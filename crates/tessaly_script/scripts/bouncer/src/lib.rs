//! Kicks its body up whenever it lands on something.

wit_bindgen::generate!({ path: "../../wit", world: "script" });

use tessaly::script::types::Vec3;
use tessaly::script::{physics, scene};

struct Bouncer;

impl Guest for Bouncer {
    fn start(_entity: u64) {}

    fn update(_entity: u64, _dt: f32) {}

    fn on_collision(entity: u64, other: u64) {
        let other = scene::name(other).unwrap_or_else(|| other.to_string());
        scene::log(&format!("bounced off {other}"));
        physics::apply_impulse(
            entity,
            Vec3 {
                x: 0.0,
                y: 4.0,
                z: 0.0,
            },
        );
    }
}

export!(Bouncer);
