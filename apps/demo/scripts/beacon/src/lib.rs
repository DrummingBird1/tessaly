//! A beacon: lit when the robot stands next to it and the player presses
//! the action key. Lighting it changes its model, plays its chime, marks
//! its `beacons::Beacon` component lit for the game, and raises the bridge
//! with the same number ("Beacon 2" raises "Bridge 2").
//!
//! A designer can change this file, rebuild it with `cargo run -p
//! tessaly_demo --bin build_scripts`, and play the change without
//! rebuilding the game.

wit_bindgen::generate!({ path: "../../../../crates/tessaly_script/wit", world: "script" });

use std::cell::RefCell;
use std::collections::BTreeMap;

use tessaly::engine::types::{Transform, Vec3};
use tessaly::engine::{input, scene};

/// How close the robot's centre must be to the beacon's base, sideways and
/// up or down, in metres.
const REACH: f32 = 2.0;
/// How far the bridges start below where they end, in metres.
const BRIDGE_DROP: f32 = 4.0;
/// How long a bridge takes to rise, in seconds.
const RISE_SECONDS: f32 = 2.5;

#[derive(Default)]
struct State {
    lit: bool,
    /// The bridge, where it starts and the seconds it has been rising.
    bridge: Option<(u64, Transform, f32)>,
}

thread_local! {
    /// Each beacon's state, by entity: one instance runs per beacon, but
    /// keeping it by entity does not depend on that.
    static STATES: RefCell<BTreeMap<u64, State>> = RefCell::new(BTreeMap::new());
}

fn number(entity: u64) -> Option<String> {
    scene::name(entity)?
        .strip_prefix("Beacon ")
        .map(str::to_owned)
}

fn light(entity: u64, state: &mut State) {
    state.lit = true;
    let set = |component: &str, ron: &str| {
        if let Err(err) = scene::set_component(entity, component, ron) {
            scene::log(&format!("cannot set {component}: {err}"));
        }
    };
    set("beacons::Beacon", "(lit: true)");
    set("tessaly::Model", r#"(path: "models/beacon_lit.tscene")"#);
    set(
        "tessaly::AudioSource",
        r#"(sound: "sounds/chime.wav", volume: 1.0, pitch: 1.0, looping: false, spatial: true, min_distance: 3.0, max_distance: 60.0)"#,
    );
    let Some(number) = number(entity) else {
        return;
    };
    scene::log(&format!("beacon {number} lit"));
    if let Some(bridge) = scene::find(&format!("Bridge {number}"))
        && let Some(transform) = scene::get_transform(bridge)
    {
        state.bridge = Some((bridge, transform, 0.0));
    }
}

fn near(a: Vec3, b: Vec3) -> bool {
    let (dx, dz) = (a.x - b.x, a.z - b.z);
    (dx * dx + dz * dz).sqrt() < REACH && (a.y - b.y).abs() < REACH
}

struct Beacon;

impl Guest for Beacon {
    fn start(entity: u64) {
        let lit = scene::get_component(entity, "beacons::Beacon")
            .is_some_and(|ron| ron.contains("lit: true"));
        STATES.with_borrow_mut(|states| {
            states.insert(entity, State { lit, bridge: None });
        });
    }

    fn update(entity: u64, dt: f32) {
        STATES.with_borrow_mut(|states| {
            let state = states.entry(entity).or_default();
            if !state.lit
                && input::key_down("e")
                && let Some(robot) = scene::find("Robot")
                && let (Some(robot), Some(beacon)) =
                    (scene::get_transform(robot), scene::get_transform(entity))
                && near(robot.translation, beacon.translation)
            {
                light(entity, state);
            }
            if let Some((bridge, start, seconds)) = &mut state.bridge {
                *seconds = (*seconds + dt).min(RISE_SECONDS);
                let t = *seconds / RISE_SECONDS;
                let eased = t * t * (3.0 - 2.0 * t);
                let mut transform = *start;
                transform.translation.y += BRIDGE_DROP * eased;
                scene::set_transform(*bridge, transform);
                if t >= 1.0 {
                    state.bridge = None;
                }
            }
        });
    }

    fn on_collision(_entity: u64, _other: u64) {}
}

export!(Beacon);
