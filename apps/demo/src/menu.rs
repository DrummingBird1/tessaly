//! The menus and the HUD, built with `tessaly::ui` each frame.

use tessaly::ui::{Anchor, Color, Fonts, Ui, UiInput, UiOutput};

use crate::game::Game;
use crate::lang::{Language, Text};

/// What the player sees besides the world.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Screen {
    /// The title screen, over the island.
    Title,
    /// Playing, with the HUD.
    Playing,
    /// The pause menu.
    Paused,
    /// The settings, opened from `from`.
    Settings {
        /// The screen Back returns to.
        from: Back,
    },
    /// Every beacon is lit.
    Finished,
}

/// Where the settings return to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Back {
    /// The title screen.
    Title,
    /// The pause menu.
    Paused,
}

/// What the menus ask the game to do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Request {
    /// Start a new game and play it.
    NewGame,
    /// Leave the game.
    Quit,
}

/// The player's settings.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Settings {
    /// The sound's volume, from 0 to 1.
    pub volume: f32,
    /// How fast the camera turns, as a multiple of the default.
    pub sensitivity: f32,
    /// The interface's language.
    pub language: Language,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            volume: 0.8,
            sensitivity: 1.0,
            language: Language::default(),
        }
    }
}

/// The interface: the current screen, the settings and the UI that draws
/// them.
pub struct Menu {
    /// The UI, whose glyph atlas the renderer uploads.
    pub ui: Ui,
    /// The current screen.
    pub screen: Screen,
    /// The player's settings.
    pub settings: Settings,
    /// Whether the game runs on a desktop, where it can quit.
    pub can_quit: bool,
}

const PANEL: Color = Color::rgba(14, 16, 26, 210);

impl Menu {
    /// The title screen. The built-in font has no Hebrew or Arabic, so the
    /// system's fonts cover them.
    pub fn new() -> Self {
        Self {
            ui: Ui::new(Fonts::with_system_fallbacks()),
            screen: Screen::Title,
            settings: Settings::default(),
            can_quit: true,
        }
    }

    /// Whether the world runs and takes the player's input.
    pub fn playing(&self) -> bool {
        self.screen == Screen::Playing
    }

    /// Escape or the back button: pauses, resumes or goes back.
    pub fn back(&mut self) {
        self.screen = match self.screen {
            Screen::Playing => Screen::Paused,
            Screen::Paused => Screen::Playing,
            Screen::Settings { from: Back::Title } => Screen::Title,
            Screen::Settings { from: Back::Paused } => Screen::Paused,
            other => other,
        };
    }

    /// Builds this frame's interface for a screen of `size` pixels whose
    /// pixels are `scale` times the usual, and returns what to draw and
    /// what the player asked for.
    pub fn build(
        &mut self,
        size: [f32; 2],
        scale: f32,
        input: UiInput,
        game: &Game,
    ) -> (UiOutput, Option<Request>) {
        if self.screen == Screen::Playing && game.finished().is_some() {
            self.screen = Screen::Finished;
        }
        let language = self.settings.language;
        let t = |text| language.text(text);
        self.ui.rtl = language.rtl();
        self.ui.style.text_size = 22.0 * scale;
        self.ui.style.padding = 10.0 * scale;
        self.ui.style.spacing = 8.0 * scale;
        self.ui.style.margin = 16.0 * scale;
        let width = 380.0 * scale;
        let mut request = None;
        let mut screen = self.screen;
        let settings = &mut self.settings;
        let can_quit = self.can_quit;

        self.ui.begin(size, input);
        let ui = &mut self.ui;
        match self.screen {
            Screen::Title => ui.area("title", Anchor::Center, width, Some(PANEL), |ui| {
                ui.label(t(Text::Title));
                ui.label(t(Text::Goal));
                if ui.button("play", t(Text::Play)) {
                    screen = Screen::Playing;
                }
                if ui.button("settings", t(Text::Settings)) {
                    screen = Screen::Settings { from: Back::Title };
                }
                if can_quit && ui.button("quit", t(Text::Quit)) {
                    request = Some(Request::Quit);
                }
            }),
            Screen::Playing => {
                ui.area("hud", Anchor::TopStart, width, Some(PANEL), |ui| {
                    ui.label(&language.beacons_lit(game.lit_count()));
                    ui.label(&language.time(game.elapsed()));
                });
                if game.near_unlit_beacon() {
                    ui.area("hint", Anchor::BottomCenter, width, Some(PANEL), |ui| {
                        ui.label(t(Text::Hint));
                    });
                }
            }
            Screen::Paused => ui.area("pause", Anchor::Center, width, Some(PANEL), |ui| {
                ui.label(t(Text::Paused));
                if ui.button("resume", t(Text::Resume)) {
                    screen = Screen::Playing;
                }
                if ui.button("settings", t(Text::Settings)) {
                    screen = Screen::Settings { from: Back::Paused };
                }
                if ui.button("menu", t(Text::MainMenu)) {
                    screen = Screen::Title;
                    request = Some(Request::NewGame);
                }
                if can_quit && ui.button("quit", t(Text::Quit)) {
                    request = Some(Request::Quit);
                }
            }),
            Screen::Settings { from } => {
                ui.area("settings", Anchor::Center, width, Some(PANEL), |ui| {
                    ui.label(t(Text::Settings));
                    ui.label(t(Text::Volume));
                    stepper(ui, "volume", &mut settings.volume, 0.0, 1.0, 0.1);
                    ui.label(t(Text::Sensitivity));
                    stepper(
                        ui,
                        "sensitivity",
                        &mut settings.sensitivity,
                        0.25,
                        2.0,
                        0.25,
                    );
                    ui.label(t(Text::Language));
                    ui.row(|ui| {
                        for language in Language::ALL {
                            if ui.button(language.name(), language.name()) {
                                settings.language = language;
                            }
                        }
                    });
                    if ui.button("back", t(Text::Back)) {
                        screen = match from {
                            Back::Title => Screen::Title,
                            Back::Paused => Screen::Paused,
                        };
                    }
                });
            }
            Screen::Finished => ui.area("finished", Anchor::Center, width, Some(PANEL), |ui| {
                ui.label(t(Text::Finished));
                ui.label(&language.time(game.finished().unwrap_or_default()));
                if ui.button("again", t(Text::PlayAgain)) {
                    screen = Screen::Playing;
                    request = Some(Request::NewGame);
                }
                if ui.button("menu", t(Text::MainMenu)) {
                    screen = Screen::Title;
                    request = Some(Request::NewGame);
                }
            }),
        }
        self.screen = screen;
        (self.ui.end().clone(), request)
    }
}

/// A value changed with − and + buttons, shown as a bar between them.
fn stepper(ui: &mut Ui, id: &str, value: &mut f32, min: f32, max: f32, step: f32) {
    ui.row(|ui| {
        if ui.button(&format!("{id}-"), "−") {
            *value = (*value - step).max(min);
        }
        if ui.button(&format!("{id}+"), "+") {
            *value = (*value + step).min(max);
        }
    });
    let bar = ui.style.text_size * 0.5;
    ui.progress_bar((*value - min) / (max - min), bar);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn back_pauses_resumes_and_leaves_the_settings() {
        let mut menu = Menu {
            ui: Ui::default(),
            screen: Screen::Playing,
            settings: Settings::default(),
            can_quit: true,
        };
        menu.back();
        assert_eq!(menu.screen, Screen::Paused);
        menu.back();
        assert!(menu.playing());
        menu.screen = Screen::Settings { from: Back::Title };
        menu.back();
        assert_eq!(menu.screen, Screen::Title);
        menu.back();
        assert_eq!(menu.screen, Screen::Title, "the title screen stays");
    }

    #[test]
    fn every_screen_builds_in_every_language() {
        let game = crate::game::tests::game();
        let mut menu = Menu {
            ui: Ui::default(),
            screen: Screen::Title,
            settings: Settings::default(),
            can_quit: true,
        };
        for language in Language::ALL {
            menu.settings.language = language;
            for screen in [
                Screen::Title,
                Screen::Playing,
                Screen::Paused,
                Screen::Settings { from: Back::Paused },
                Screen::Finished,
            ] {
                menu.screen = screen;
                let (output, request) = menu.build([1280.0, 720.0], 1.0, UiInput::default(), &game);
                assert!(!output.indices.is_empty(), "{screen:?} in {language:?}");
                assert_eq!(request, None);
                assert_eq!(menu.ui.rtl, language.rtl());
            }
        }
    }
}
