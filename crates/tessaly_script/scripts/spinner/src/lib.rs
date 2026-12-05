//! Spins its entity around the vertical axis, faster while Space is held.

wit_bindgen::generate!({ path: "../../wit", world: "script" });

use tessaly::script::types::Quat;
use tessaly::script::{input, scene};

struct Spinner;

impl Guest for Spinner {
    fn start(entity: u64) {
        let name = scene::name(entity).unwrap_or_default();
        scene::log(&format!("spinner started on {name}"));
    }

    fn update(entity: u64, dt: f32) {
        let Some(mut transform) = scene::get_transform(entity) else {
            return;
        };
        let speed = if input::key_down("space") { 4.0 } else { 1.0 };
        let half = speed * dt * 0.5;
        let step = Quat {
            x: 0.0,
            y: half.sin(),
            z: 0.0,
            w: half.cos(),
        };
        transform.rotation = multiply(step, transform.rotation);
        scene::set_transform(entity, transform);
    }

    fn on_collision(_entity: u64, _other: u64) {}
}

fn multiply(a: Quat, b: Quat) -> Quat {
    Quat {
        x: a.w * b.x + a.x * b.w + a.y * b.z - a.z * b.y,
        y: a.w * b.y - a.x * b.z + a.y * b.w + a.z * b.x,
        z: a.w * b.z + a.x * b.y - a.y * b.x + a.z * b.w,
        w: a.w * b.w - a.x * b.x - a.y * b.y - a.z * b.z,
    }
}

export!(Spinner);
