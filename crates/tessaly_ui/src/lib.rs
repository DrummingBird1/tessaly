//! In-game UI with bidirectional text.
//!
//! - [`text`]: paragraphs laid out with the Unicode bidirectional
//!   algorithm (`unicode-bidi`), shaped with `harfrust` (the HarfBuzz
//!   project's Rust port) so that Arabic joins and Hebrew marks stack, and wrapped
//!   by the Unicode line breaking algorithm. Characters a font lacks fall back to the next font in
//!   [`Fonts`].
//! - [`GlyphAtlas`]: glyphs rasterized with `ab_glyph` on first use into a
//!   single-channel texture.
//! - [`Ui`]: immediate-mode areas, rows, labels, buttons, text fields and
//!   progress bars
//!   that build one triangle mesh per frame. A right-to-left UI mirrors
//!   anchors, rows and alignment.
//!
//! The mesh is drawn by `tessaly_render::UiRenderer`. See
//! `docs/rfcs/0012-ui.md`.
//!
//! ```
//! use tessaly_ui::{Anchor, Ui, UiInput};
//!
//! let mut ui = Ui::default();
//! // Once per frame: the window size and this frame's input.
//! ui.begin([1280.0, 720.0], UiInput::default());
//! let mut start = false;
//! ui.area("menu", Anchor::Center, 240.0, None, |ui| {
//!     ui.label("Beacons");
//!     start = ui.button("start", "Play");
//! });
//! let output = ui.end();
//! assert!(!output.indices.is_empty());
//! assert!(!start);
//! ```

mod atlas;
mod error;
mod font;
pub mod text;
mod ui;

pub use atlas::{ATLAS_SIZE, AtlasGlyph, GlyphAtlas};
#[allow(deprecated)]
pub use error::FontError;
pub use error::{Error, Result};
pub use font::{DEFAULT_FONT, Font, Fonts};
pub use text::{Align, PlacedGlyph, TextLayout, TextStyle, layout};
pub use ui::{Anchor, Color, Style, TextEditResponse, Ui, UiInput, UiKey, UiOutput, UiVertex};
