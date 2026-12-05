//! Recorded input played back with a fixed time step: the game as an
//! end-to-end test (RFC 0016).
//!
//! A walkthrough is a RON file of steps, each one input held for a number
//! of frames at 60 frames per second, and the number of beacons that must
//! be lit at the end:
//!
//! ```text
//! (
//!     expect_lit: 1,
//!     steps: [
//!         (frames: 80, movement: (0.0, 1.0)),
//!         (frames: 1, action: true),
//!     ],
//! )
//! ```

use serde::{Deserialize, Serialize};
use tessaly::math::Vec2;

use crate::game::{Game, Input};

/// The time step of a replay, in seconds.
pub const DT: f32 = 1.0 / 60.0;

/// One input held for some frames.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Step {
    /// How many frames the input is held.
    pub frames: u32,
    /// Walking: x to the right, y forward.
    #[serde(skip_serializing_if = "is_zero")]
    pub movement: (f32, f32),
    /// Turning the camera each frame, in radians.
    #[serde(skip_serializing_if = "is_zero")]
    pub look: (f32, f32),
    /// Jump.
    #[serde(skip_serializing_if = "is_false")]
    pub jump: bool,
    /// The action button.
    #[serde(skip_serializing_if = "is_false")]
    pub action: bool,
}

fn is_zero(value: &(f32, f32)) -> bool {
    *value == (0.0, 0.0)
}

fn is_false(value: &bool) -> bool {
    !value
}

impl Step {
    fn input(&self) -> Input {
        Input {
            movement: Vec2::new(self.movement.0, self.movement.1),
            look: Vec2::new(self.look.0, self.look.1),
            jump: self.jump,
            action: self.action,
        }
    }

    fn from_input(input: &Input) -> Self {
        Self {
            frames: 1,
            movement: (input.movement.x, input.movement.y),
            look: (input.look.x, input.look.y),
            jump: input.jump,
            action: input.action,
        }
    }
}

/// Recorded input and what it must achieve.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Walkthrough {
    /// How many beacons must be lit when the input ends.
    pub expect_lit: usize,
    /// The input, in order.
    pub steps: Vec<Step>,
}

impl Walkthrough {
    /// Reads a walkthrough from RON text.
    pub fn parse(text: &str) -> Result<Self, String> {
        ron::from_str(text).map_err(|e| e.to_string())
    }

    /// Writes the walkthrough as RON text, one step per line.
    pub fn to_ron(&self) -> String {
        let mut text = format!("(\n    expect_lit: {},\n    steps: [\n", self.expect_lit);
        for step in &self.steps {
            let line = ron::to_string(step).expect("steps serialize");
            text.push_str(&format!("        {line},\n"));
        }
        text.push_str("    ],\n)\n");
        text
    }

    /// The number of frames.
    pub fn frames(&self) -> u32 {
        self.steps.iter().map(|step| step.frames).sum()
    }

    /// Adds one frame of `input`, joining it to the last step if that held
    /// the same input.
    pub fn push(&mut self, input: &Input) {
        let step = Step::from_input(input);
        match self.steps.last_mut() {
            Some(last) if Step { frames: 1, ..*last } == step => last.frames += 1,
            _ => self.steps.push(step),
        }
    }

    /// Plays the walkthrough on `game`, calling `each_frame` after every
    /// frame, and returns how many beacons are lit at the end.
    pub fn play(&self, game: &mut Game, mut each_frame: impl FnMut(&Game)) -> usize {
        for step in &self.steps {
            let input = step.input();
            for _ in 0..step.frames {
                game.update(&input, DT);
                each_frame(game);
            }
        }
        game.lit_count()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    fn walkthrough_path() -> std::path::PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/walkthrough.ron")
    }

    #[test]
    fn steps_join_and_round_trip() {
        let mut walkthrough = Walkthrough {
            expect_lit: 2,
            steps: Vec::new(),
        };
        let forward = Input {
            movement: Vec2::new(0.0, 1.0),
            ..Input::default()
        };
        walkthrough.push(&forward);
        walkthrough.push(&forward);
        walkthrough.push(&Input::default());
        assert_eq!(walkthrough.steps.len(), 2);
        assert_eq!(walkthrough.frames(), 3);
        let text = walkthrough.to_ron();
        assert_eq!(Walkthrough::parse(&text).unwrap(), walkthrough);
    }

    /// The game's end-to-end test: the recorded walkthrough lights the
    /// beacons it expects, through physics, scripts and all.
    #[test]
    fn the_walkthrough_lights_its_beacons() {
        let text = std::fs::read_to_string(walkthrough_path()).unwrap();
        let walkthrough = Walkthrough::parse(&text).unwrap();
        let mut game = crate::game::tests::game();
        let lit = walkthrough.play(&mut game, |_| {});
        assert!(
            lit >= walkthrough.expect_lit,
            "lit {lit} of the {} expected; the robot ended at {}",
            walkthrough.expect_lit,
            game.robot_position()
        );
    }

    /// Where the autopilot goes next.
    #[derive(Clone, Copy, Debug)]
    enum Goal {
        /// Walk until the robot's centre is this close to (x, z).
        Walk(f32, f32, f32),
        /// Jump and keep walking towards (x, z) for this many frames.
        Leap(f32, f32, u32),
        /// Press the action button.
        Act,
        /// Stand still.
        Wait(u32),
    }

    /// Steers the robot through the goals and records its input. The
    /// camera never turns, so forward is -Z and right is +X.
    fn autopilot(goals: &[Goal]) -> (Walkthrough, Game) {
        let mut game = crate::game::tests::game();
        let mut walkthrough = Walkthrough::default();
        let frame = |game: &mut Game, walkthrough: &mut Walkthrough, input: Input| {
            walkthrough.push(&input);
            game.update(&input, DT);
        };
        let towards = |game: &Game, x: f32, z: f32| {
            let p = game.robot_position();
            let d = Vec2::new(x - p.x, z - p.z);
            let d = if d.length() > 1.0 { d.normalize() } else { d };
            // Quantized, so the recording stays short and readable.
            let q = |v: f32| (v * 4.0).round() / 4.0;
            Input {
                movement: Vec2::new(q(d.x), q(-d.y)),
                ..Input::default()
            }
        };
        for &goal in goals {
            match goal {
                Goal::Walk(x, z, within) => {
                    let mut frames = 0;
                    loop {
                        let p = game.robot_position();
                        if Vec2::new(x - p.x, z - p.z).length() < within {
                            break;
                        }
                        frames += 1;
                        assert!(frames < 3000, "cannot reach ({x}, {z}) from {p}");
                        let input = towards(&game, x, z);
                        frame(&mut game, &mut walkthrough, input);
                    }
                }
                Goal::Leap(x, z, frames) => {
                    for i in 0..frames {
                        let mut input = towards(&game, x, z);
                        input.jump = i < 3;
                        frame(&mut game, &mut walkthrough, input);
                    }
                }
                Goal::Act => {
                    let input = Input {
                        action: true,
                        ..Input::default()
                    };
                    frame(&mut game, &mut walkthrough, input);
                }
                Goal::Wait(frames) => {
                    for _ in 0..frames {
                        frame(&mut game, &mut walkthrough, Input::default());
                    }
                }
            }
        }
        walkthrough.expect_lit = game.lit_count();
        (walkthrough, game)
    }

    /// Writes `tests/walkthrough.ron` again: run it after changing the
    /// island, with `cargo test -p tessaly_demo -- --ignored record`.
    #[test]
    #[ignore = "writes the walkthrough; run it by hand"]
    fn record_walkthrough() {
        use Goal::{Act, Leap, Wait, Walk};
        let goals = [
            // Beacon 1, at (4, 0, -4), on the start platform.
            Walk(3.0, -3.0, 0.3),
            Act,
            Wait(160),
            // Over bridge 1 to the meadow, west of crate 2.
            Walk(0.0, -6.0, 0.3),
            Walk(0.0, -19.5, 0.3),
            Walk(-1.5, -21.0, 0.3),
            Walk(-1.5, -27.0, 0.2),
            // Push the crate east, against the ledge.
            Walk(0.6, -27.0, 0.2),
            Wait(30),
            // Back off, onto the crate, onto the ledge.
            Walk(-1.0, -27.0, 0.2),
            Leap(1.6, -27.0, 50),
            Leap(3.0, -27.3, 50),
            Act,
            Wait(160),
            // Beacon 3, over bridge 2 in the ruins.
            Leap(-0.5, -24.0, 40),
            Walk(-5.0, -24.0, 0.3),
            Walk(-19.0, -24.0, 0.3),
            Walk(-25.8, -26.0, 0.3),
            Act,
            Wait(160),
            // Over bridge 3 to the cliff, east of crate 3.
            Walk(-24.0, -19.5, 0.3),
            Walk(-24.0, -6.5, 0.3),
            Walk(-21.3, -3.0, 0.3),
            Walk(-21.3, -1.0, 0.2),
            // Push the crate west, against the ledge.
            Walk(-24.55, -1.0, 0.2),
            Wait(30),
            Walk(-22.5, -1.0, 0.2),
            Leap(-25.0, -1.0, 50),
            Leap(-26.8, -1.5, 50),
            Act,
            Wait(160),
            // Beacon 5, over bridge 4 on the summit.
            Leap(-24.5, 0.5, 40),
            Walk(-24.0, 5.0, 0.3),
            Walk(-24.0, 17.0, 0.3),
            Walk(-24.0, 23.6, 0.3),
            Act,
            Wait(60),
        ];
        let (walkthrough, game) = autopilot(&goals);
        println!(
            "{} frames, {} steps, {} lit, robot at {}",
            walkthrough.frames(),
            walkthrough.steps.len(),
            walkthrough.expect_lit,
            game.robot_position()
        );
        std::fs::create_dir_all(walkthrough_path().parent().unwrap()).unwrap();
        std::fs::write(walkthrough_path(), walkthrough.to_ron()).unwrap();
    }
}
