//! Fonts and the order they are tried in.

use std::sync::Arc;

use ab_glyph::{Font as _, FontArc};

/// Hack, a monospaced font covering Latin, Greek and Cyrillic, built into
/// the engine so that text always renders. MIT and Bitstream Vera licensed
/// (`fonts/Hack-LICENSE.txt` in this crate).
pub const DEFAULT_FONT: &[u8] = include_bytes!("../fonts/Hack-Regular.ttf");

/// Why a font could not be loaded.
#[derive(Debug)]
pub struct FontError(String);

impl std::fmt::Display for FontError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for FontError {}

/// A TrueType or OpenType font, cheap to clone.
#[derive(Clone)]
pub struct Font {
    data: Arc<[u8]>,
    raster: FontArc,
}

impl std::fmt::Debug for Font {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Font")
            .field("bytes", &self.data.len())
            .finish()
    }
}

impl Font {
    /// Loads the first face of a `.ttf` or `.otf` file.
    pub fn from_bytes(data: impl Into<Arc<[u8]>>) -> Result<Self, FontError> {
        let data: Arc<[u8]> = data.into();
        if harfrust::FontRef::new(&data).is_err() {
            return Err(FontError("not a TrueType or OpenType font".to_owned()));
        }
        let raster = FontArc::try_from_vec(data.to_vec())
            .map_err(|e| FontError(format!("cannot read the font: {e}")))?;
        Ok(Self { data, raster })
    }

    /// The built-in font, [`DEFAULT_FONT`].
    pub fn default_font() -> Self {
        Self::from_bytes(DEFAULT_FONT).expect("the built-in font is valid")
    }

    /// Whether the font has a glyph for `c`.
    pub fn has_char(&self, c: char) -> bool {
        self.raster.glyph_id(c).0 != 0
    }

    /// The font for shaping. Parsing the table directory is cheap.
    pub(crate) fn face(&self) -> harfrust::FontRef<'_> {
        harfrust::FontRef::new(&self.data).expect("checked when loaded")
    }

    pub(crate) fn raster(&self) -> &FontArc {
        &self.raster
    }

    /// Pixels per font unit at text size `size` (the distance from the
    /// highest ascender to the lowest descender, in pixels).
    pub(crate) fn scale(&self, size: f32) -> f32 {
        size / self.raster.height_unscaled()
    }

    /// Ascent, descent (negative) and line gap at `size`, in pixels.
    pub(crate) fn metrics(&self, size: f32) -> (f32, f32, f32) {
        let s = self.scale(size);
        (
            self.raster.ascent_unscaled() * s,
            self.raster.descent_unscaled() * s,
            self.raster.line_gap_unscaled() * s,
        )
    }
}

/// Fonts in the order they are tried: each character uses the first font
/// that has it, or the first font if none does.
#[derive(Clone, Debug)]
pub struct Fonts {
    fonts: Vec<Font>,
}

impl Default for Fonts {
    /// Only the built-in font.
    fn default() -> Self {
        Self {
            fonts: vec![Font::default_font()],
        }
    }
}

impl Fonts {
    /// Fonts tried in the given order. Panics if `fonts` is empty.
    pub fn new(fonts: Vec<Font>) -> Self {
        assert!(!fonts.is_empty(), "at least one font");
        Self { fonts }
    }

    /// Adds a font tried after the others, such as one for another script.
    pub fn push(&mut self, font: Font) {
        self.fonts.push(font);
    }

    /// The fonts, in order.
    pub fn fonts(&self) -> &[Font] {
        &self.fonts
    }

    /// The font for character `c`.
    pub(crate) fn font_for(&self, c: char) -> usize {
        if c.is_whitespace() || c.is_control() {
            return 0;
        }
        self.fonts.iter().position(|f| f.has_char(c)).unwrap_or(0)
    }
}
