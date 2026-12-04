//! Fonts and the order they are tried in.

use std::sync::Arc;

use ab_glyph::{Font as _, FontVec};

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
///
/// The file's bytes are kept once and shared by shaping and rasterizing.
#[derive(Clone)]
pub struct Font {
    raster: Arc<FontVec>,
}

impl std::fmt::Debug for Font {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Font")
            .field("bytes", &self.raster.as_slice().len())
            .finish()
    }
}

impl Font {
    /// Loads the first face of a `.ttf` or `.otf` file. A `Vec<u8>` is
    /// kept without copying it.
    pub fn from_bytes(data: impl Into<Vec<u8>>) -> Result<Self, FontError> {
        let data: Vec<u8> = data.into();
        if harfrust::FontRef::new(&data).is_err() {
            return Err(FontError("not a TrueType or OpenType font".to_owned()));
        }
        let raster = FontVec::try_from_vec(data)
            .map_err(|e| FontError(format!("cannot read the font: {e}")))?;
        Ok(Self {
            raster: Arc::new(raster),
        })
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
        harfrust::FontRef::new(self.raster.as_slice()).expect("checked when loaded")
    }

    pub(crate) fn raster(&self) -> &FontVec {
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

/// System fonts that [`Fonts::with_system_fallbacks`] tries, in order: each
/// covers Hebrew and Arabic at least.
const SYSTEM_FALLBACKS: &[&str] = &[
    // Windows.
    "C:/Windows/Fonts/segoeui.ttf",
    "C:/Windows/Fonts/arial.ttf",
    // Linux distributions.
    "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
    "/usr/share/fonts/TTF/DejaVuSans.ttf",
    "/usr/share/fonts/dejavu-sans-fonts/DejaVuSans.ttf",
    "/usr/share/fonts/truetype/noto/NotoSansHebrew-Regular.ttf",
    "/usr/share/fonts/truetype/noto/NotoSansArabic-Regular.ttf",
    // macOS.
    "/System/Library/Fonts/Supplemental/Arial.ttf",
    "/Library/Fonts/Arial Unicode.ttf",
    // Android.
    "/system/fonts/NotoSansHebrew-Regular.ttf",
    "/system/fonts/NotoNaskhArabic-Regular.ttf",
];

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

    /// The built-in font, then the fonts of the operating system that cover
    /// Hebrew, Arabic and other scripts the built-in font lacks, for
    /// players' names and other text the game did not choose. Games that
    /// ship their own fonts should use those instead: system fonts differ
    /// from machine to machine, and their licenses may not allow bundling
    /// them. Fonts that are missing or unreadable are skipped.
    pub fn with_system_fallbacks() -> Self {
        let mut fonts = Self::default();
        for path in SYSTEM_FALLBACKS {
            let Ok(bytes) = std::fs::read(path) else {
                continue;
            };
            match Font::from_bytes(bytes) {
                Ok(font) => fonts.push(font),
                Err(err) => log::warn!("skipping the system font {path}: {err}"),
            }
        }
        fonts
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
