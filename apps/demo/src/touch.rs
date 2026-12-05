//! Touch controls (RFC 0016): a stick on the left half of the screen, the
//! camera turned by dragging on the right half, and jump, action and pause
//! buttons. They are drawn once the screen has been touched, so they stay
//! out of the way on desktops.

use std::collections::HashMap;

use tessaly::math::Vec2;
use tessaly::ui::{Color, GlyphAtlas, UiOutput, UiVertex};

/// How far, in unscaled pixels, the stick moves from where the thumb went
/// down before it is pushed all the way.
const STICK_RADIUS: f32 = 60.0;
/// Radius of the jump and action buttons, in unscaled pixels.
const BUTTON_RADIUS: f32 = 46.0;
/// Radius of the pause button, in unscaled pixels.
const PAUSE_RADIUS: f32 = 30.0;
/// Camera turn per unscaled pixel dragged, in radians.
const LOOK_SENSITIVITY: f32 = 0.008;

/// A button on the touch screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    Jump,
    Action,
    Pause,
}

/// Where a touch is in its life.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Started,
    Moved,
    Ended,
}

/// Where the controls are, for a screen of `size` pixels whose pixels are
/// `scale` times the usual.
#[derive(Clone, Copy, Debug)]
pub struct Layout {
    pub size: [f32; 2],
    pub scale: f32,
}

impl Layout {
    fn centre(&self, button: Button) -> Vec2 {
        let [w, h] = self.size;
        let s = self.scale;
        match button {
            Button::Jump => Vec2::new(w - 80.0 * s, h - 80.0 * s),
            Button::Action => Vec2::new(w - 200.0 * s, h - 110.0 * s),
            Button::Pause => Vec2::new(w * 0.5, 50.0 * s),
        }
    }

    fn radius(&self, button: Button) -> f32 {
        match button {
            Button::Pause => PAUSE_RADIUS * self.scale,
            Button::Jump | Button::Action => BUTTON_RADIUS * self.scale,
        }
    }

    /// The button under `point`, if any.
    fn button_at(&self, point: Vec2) -> Option<Button> {
        [Button::Jump, Button::Action, Button::Pause]
            .into_iter()
            .find(|&b| point.distance(self.centre(b)) <= self.radius(b))
    }

    /// Where the stick rests when no thumb is on it.
    fn stick_rest(&self) -> Vec2 {
        Vec2::new(130.0 * self.scale, self.size[1] - 130.0 * self.scale)
    }
}

/// What one finger is doing.
#[derive(Clone, Copy, Debug)]
enum Role {
    Stick { origin: Vec2, position: Vec2 },
    Look { last: Vec2 },
    Button(Button),
}

/// What the fingers on the screen ask for this frame.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TouchInput {
    /// Walking: x to the right, y forward, each from -1 to 1.
    pub movement: Vec2,
    /// Turning the camera, in radians, as in `game::Input::look`.
    pub look: Vec2,
    pub jump: bool,
    pub action: bool,
}

/// The fingers on the screen, by touch ID.
#[derive(Debug, Default)]
pub struct TouchControls {
    fingers: HashMap<u64, Role>,
    look_motion: Vec2,
    /// Whether the screen has ever been touched; the controls are drawn
    /// from then on.
    used: bool,
}

impl TouchControls {
    /// Follows touch `id`. Returns a button the touch tapped, for buttons
    /// that act once (pause).
    pub fn touch(&mut self, id: u64, phase: Phase, point: Vec2, layout: Layout) -> Option<Button> {
        self.used = true;
        match phase {
            Phase::Started => {
                let role = if let Some(button) = layout.button_at(point) {
                    Role::Button(button)
                } else if point.x < layout.size[0] * 0.5 {
                    Role::Stick {
                        origin: point,
                        position: point,
                    }
                } else {
                    Role::Look { last: point }
                };
                self.fingers.insert(id, role);
                None
            }
            Phase::Moved => {
                match self.fingers.get_mut(&id) {
                    Some(Role::Stick { position, .. }) => *position = point,
                    Some(Role::Look { last }) => {
                        self.look_motion += point - *last;
                        *last = point;
                    }
                    _ => {}
                }
                None
            }
            Phase::Ended => match self.fingers.remove(&id) {
                Some(Role::Button(Button::Pause))
                    if layout.button_at(point) == Some(Button::Pause) =>
                {
                    Some(Button::Pause)
                }
                _ => None,
            },
        }
    }

    /// Lets go of every finger, as when the game pauses.
    pub fn release(&mut self) {
        self.fingers.clear();
        self.look_motion = Vec2::ZERO;
    }

    /// This frame's input, with the camera turning `sensitivity` times as
    /// fast as by default.
    pub fn take_input(&mut self, layout: Layout, sensitivity: f32) -> TouchInput {
        let motion = std::mem::take(&mut self.look_motion) / layout.scale;
        let mut input = TouchInput {
            look: Vec2::new(-motion.x, motion.y) * LOOK_SENSITIVITY * sensitivity,
            ..TouchInput::default()
        };
        for role in self.fingers.values() {
            match *role {
                Role::Stick { origin, position } => {
                    let offset = (position - origin) / (STICK_RADIUS * layout.scale);
                    // Screen y grows downwards; forward is up.
                    input.movement = Vec2::new(offset.x, -offset.y).clamp_length_max(1.0);
                }
                Role::Button(Button::Jump) => input.jump = true,
                Role::Button(Button::Action) => input.action = true,
                Role::Button(Button::Pause) | Role::Look { .. } => {}
            }
        }
        input
    }

    /// Adds the controls to `output`, once the screen has been touched.
    pub fn draw(&self, layout: Layout, output: &mut UiOutput) {
        if !self.used {
            return;
        }
        let faint = Color([255, 255, 255, 50]);
        let strong = Color([255, 255, 255, 130]);
        let s = layout.scale;

        let (origin, knob) = self
            .fingers
            .values()
            .find_map(|role| match *role {
                Role::Stick { origin, position } => Some((
                    origin,
                    origin + (position - origin).clamp_length_max(STICK_RADIUS * s),
                )),
                _ => None,
            })
            .unwrap_or((layout.stick_rest(), layout.stick_rest()));
        disc(output, origin, STICK_RADIUS * s, faint);
        disc(output, knob, 28.0 * s, strong);

        for button in [Button::Jump, Button::Action, Button::Pause] {
            let held = self
                .fingers
                .values()
                .any(|role| matches!(role, Role::Button(b) if *b == button));
            let centre = layout.centre(button);
            let radius = layout.radius(button);
            disc(output, centre, radius, if held { strong } else { faint });
            // A sign on each button: an arrow up, a dot, two bars.
            let r = radius * 0.4;
            match button {
                Button::Jump => triangle(
                    output,
                    [
                        centre + Vec2::new(0.0, -r),
                        centre + Vec2::new(r, r * 0.7),
                        centre + Vec2::new(-r, r * 0.7),
                    ],
                    strong,
                ),
                Button::Action => disc(output, centre, r * 0.8, strong),
                Button::Pause => {
                    for x in [-0.45, 0.45] {
                        rect(
                            output,
                            centre + Vec2::new(x * r - 0.2 * r, -r),
                            centre + Vec2::new(x * r + 0.2 * r, r),
                            strong,
                        );
                    }
                }
            }
        }
    }
}

fn vertex(position: Vec2, color: Color) -> UiVertex {
    UiVertex {
        position: position.to_array(),
        uv: GlyphAtlas::white_uv(),
        color,
    }
}

fn triangle(output: &mut UiOutput, corners: [Vec2; 3], color: Color) {
    let base = output.vertices.len() as u32;
    output
        .vertices
        .extend(corners.map(|corner| vertex(corner, color)));
    output.indices.extend([base, base + 1, base + 2]);
}

fn rect(output: &mut UiOutput, min: Vec2, max: Vec2, color: Color) {
    let base = output.vertices.len() as u32;
    output.vertices.extend(
        [min, Vec2::new(max.x, min.y), max, Vec2::new(min.x, max.y)]
            .map(|corner| vertex(corner, color)),
    );
    output
        .indices
        .extend([base, base + 1, base + 2, base, base + 2, base + 3]);
}

fn disc(output: &mut UiOutput, centre: Vec2, radius: f32, color: Color) {
    const SEGMENTS: u32 = 32;
    let base = output.vertices.len() as u32;
    output.vertices.push(vertex(centre, color));
    for i in 0..SEGMENTS {
        let angle = i as f32 / SEGMENTS as f32 * std::f32::consts::TAU;
        output.vertices.push(vertex(
            centre + Vec2::new(angle.cos(), angle.sin()) * radius,
            color,
        ));
    }
    for i in 0..SEGMENTS {
        output
            .indices
            .extend([base, base + 1 + i, base + 1 + (i + 1) % SEGMENTS]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LAYOUT: Layout = Layout {
        size: [1000.0, 600.0],
        scale: 1.0,
    };

    #[test]
    fn the_stick_walks_and_lets_go() {
        let mut touch = TouchControls::default();
        touch.touch(1, Phase::Started, Vec2::new(200.0, 400.0), LAYOUT);
        touch.touch(1, Phase::Moved, Vec2::new(230.0, 340.0), LAYOUT);
        let input = touch.take_input(LAYOUT, 1.0);
        assert!((input.movement - Vec2::new(0.5, 1.0).clamp_length_max(1.0)).length() < 1e-5);

        // Pushed past its edge, the stick stays at full length.
        touch.touch(1, Phase::Moved, Vec2::new(200.0, 100.0), LAYOUT);
        assert!((touch.take_input(LAYOUT, 1.0).movement - Vec2::Y).length() < 1e-5);

        touch.touch(1, Phase::Ended, Vec2::new(200.0, 100.0), LAYOUT);
        assert_eq!(touch.take_input(LAYOUT, 1.0), TouchInput::default());
    }

    #[test]
    fn dragging_on_the_right_turns_the_camera_once() {
        let mut touch = TouchControls::default();
        touch.touch(7, Phase::Started, Vec2::new(700.0, 200.0), LAYOUT);
        touch.touch(7, Phase::Moved, Vec2::new(750.0, 190.0), LAYOUT);
        let look = touch.take_input(LAYOUT, 2.0).look;
        assert!((look - Vec2::new(-50.0, -10.0) * LOOK_SENSITIVITY * 2.0).length() < 1e-6);
        // The motion is used up.
        assert_eq!(touch.take_input(LAYOUT, 2.0).look, Vec2::ZERO);
        assert_eq!(touch.take_input(LAYOUT, 1.0).movement, Vec2::ZERO);
    }

    #[test]
    fn buttons_are_held_and_pause_taps() {
        let mut touch = TouchControls::default();
        let jump = LAYOUT.centre(Button::Jump);
        let action = LAYOUT.centre(Button::Action);
        touch.touch(1, Phase::Started, jump, LAYOUT);
        touch.touch(2, Phase::Started, action, LAYOUT);
        let input = touch.take_input(LAYOUT, 1.0);
        assert!(input.jump && input.action);
        touch.touch(1, Phase::Ended, jump, LAYOUT);
        let input = touch.take_input(LAYOUT, 1.0);
        assert!(!input.jump && input.action);

        let pause = LAYOUT.centre(Button::Pause);
        touch.touch(3, Phase::Started, pause, LAYOUT);
        assert_eq!(
            touch.touch(3, Phase::Ended, pause, LAYOUT),
            Some(Button::Pause)
        );
        // Sliding off the button before lifting does not pause.
        touch.touch(4, Phase::Started, pause, LAYOUT);
        assert_eq!(
            touch.touch(4, Phase::Ended, Vec2::new(10.0, 300.0), LAYOUT),
            None
        );
    }

    #[test]
    fn nothing_is_drawn_until_the_screen_is_touched() {
        let mut touch = TouchControls::default();
        let mut output = UiOutput::default();
        touch.draw(LAYOUT, &mut output);
        assert!(output.indices.is_empty());

        touch.touch(1, Phase::Started, Vec2::new(100.0, 100.0), LAYOUT);
        touch.draw(LAYOUT, &mut output);
        assert!(!output.indices.is_empty());
        assert!(
            output
                .indices
                .iter()
                .all(|&i| (i as usize) < output.vertices.len())
        );
    }
}
