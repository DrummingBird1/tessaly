//! Exercises the scripting API for `tessaly_script`'s tests. What it does
//! depends on its entity's name.

wit_bindgen::generate!({ path: "../../wit", world: "script" });

use tessaly::engine::types::Vec3;
use tessaly::engine::{input, physics, scene};

struct TestScript;

static mut UPDATES: u32 = 0;

impl Guest for TestScript {
    fn start(entity: u64) {
        match scene::name(entity).as_deref() {
            Some("spawner") => {
                let child = scene::spawn("spawned");
                let mut transform = scene::get_transform(child).expect("spawned with a transform");
                transform.translation.y = 2.0;
                scene::set_transform(child, transform);
            }
            Some("components") => {
                let ron = scene::get_component(entity, "tessaly::Name").expect("named");
                scene::log(&format!("name as RON: {ron}"));
                scene::set_component(entity, "tessaly::Name", "(\"renamed\")").unwrap();
                let error = scene::set_component(entity, "tessaly::Name", "not ron");
                scene::log(&format!("bad RON: {}", error.is_err()));
            }
            _ => {}
        }
    }

    fn update(entity: u64, dt: f32) {
        // SAFETY: WebAssembly instances here are single-threaded.
        let updates = unsafe {
            UPDATES += 1;
            UPDATES
        };
        match scene::name(entity).as_deref() {
            Some("mover") => {
                let mut transform = scene::get_transform(entity).unwrap();
                let speed = if input::key_down("w") { 2.0 } else { 1.0 };
                transform.translation.x += speed * dt;
                scene::set_transform(entity, transform);
            }
            Some("counter") => {
                let mut transform = scene::get_transform(entity).unwrap();
                transform.translation.y = updates as f32;
                scene::set_transform(entity, transform);
            }
            Some("panicker") if updates == 3 => panic!("third update"),
            Some("looper") => loop {
                core::hint::spin_loop();
            },
            Some("finder") => {
                if let Some(target) = scene::find("target") {
                    scene::despawn(target);
                }
            }
            Some("caster") => {
                let hit = physics::raycast(
                    Vec3 { x: 0.0, y: 10.0, z: 0.0 },
                    Vec3 { x: 0.0, y: -1.0, z: 0.0 },
                    100.0,
                );
                let mut transform = scene::get_transform(entity).unwrap();
                transform.translation.y = hit.map_or(-1.0, |hit| hit.distance);
                scene::set_transform(entity, transform);
            }
            _ => {}
        }
    }

    fn on_collision(entity: u64, other: u64) {
        let other = scene::name(other).unwrap_or_default();
        scene::log(&format!("collided with {other}"));
        physics::apply_impulse(entity, Vec3 { x: 0.0, y: 1.0, z: 0.0 });
        let mut transform = scene::get_transform(entity).unwrap();
        transform.scale.x = 2.0;
        scene::set_transform(entity, transform);
    }
}

export!(TestScript);
