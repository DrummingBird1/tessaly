//! A texture of rasterized glyphs.

use std::collections::HashMap;

use ab_glyph::{Font as _, GlyphId, PxScale};

use crate::font::Fonts;

/// Width and height of the atlas in pixels.
pub const ATLAS_SIZE: u32 = 1024;

/// Where a glyph is in the atlas, and how to place it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AtlasGlyph {
    /// Top-left corner in the atlas, in pixels.
    pub x: u32,
    /// Top-left corner in the atlas, in pixels.
    pub y: u32,
    /// Size in pixels; 0 for glyphs without ink, such as spaces.
    pub width: u32,
    /// Size in pixels.
    pub height: u32,
    /// Offset of the top-left corner from the glyph's origin on the
    /// baseline, in pixels (y grows downwards).
    pub offset: [f32; 2],
}

/// Rasterized glyphs packed in rows into a single-channel coverage image.
/// The pixel at (0, 0) is always fully covered, so solid shapes can sample
/// it.
pub struct GlyphAtlas {
    pixels: Vec<u8>,
    glyphs: HashMap<(u16, u16, u32), AtlasGlyph>,
    /// The current row: its top, height and next free x.
    row: (u32, u32, u32),
    dirty: bool,
    full: bool,
}

impl std::fmt::Debug for GlyphAtlas {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GlyphAtlas")
            .field("glyphs", &self.glyphs.len())
            .field("full", &self.full)
            .finish_non_exhaustive()
    }
}

impl Default for GlyphAtlas {
    fn default() -> Self {
        Self::new()
    }
}

impl GlyphAtlas {
    /// An empty atlas.
    pub fn new() -> Self {
        let mut pixels = vec![0; (ATLAS_SIZE * ATLAS_SIZE) as usize];
        // A white 2x2 block for solid shapes.
        for (x, y) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
            pixels[(y * ATLAS_SIZE + x) as usize] = 255;
        }
        Self {
            pixels,
            glyphs: HashMap::new(),
            row: (0, 2, 3),
            dirty: true,
            full: false,
        }
    }

    /// The coverage of every pixel, row by row, `ATLAS_SIZE` squared bytes.
    pub fn pixels(&self) -> &[u8] {
        &self.pixels
    }

    /// Whether glyphs were added since [`mark_clean`](Self::mark_clean).
    pub fn is_dirty(&self) -> bool {
        self.dirty
    }

    /// Marks the atlas as uploaded.
    pub fn mark_clean(&mut self) {
        self.dirty = false;
    }

    /// The UV coordinates of the always-covered pixel.
    pub fn white_uv() -> [f32; 2] {
        let center = 1.0 / ATLAS_SIZE as f32;
        [center, center]
    }

    /// The glyph `glyph` of font `font` at `size` pixels, rasterized on
    /// first use. `None` if the atlas is full.
    pub fn glyph(&mut self, fonts: &Fonts, font: u16, glyph: u16, size: f32) -> Option<AtlasGlyph> {
        let key = (font, glyph, size.to_bits());
        if let Some(&found) = self.glyphs.get(&key) {
            return Some(found);
        }
        let raster = fonts.fonts()[usize::from(font)].raster();
        let scaled = GlyphId(glyph).with_scale(PxScale::from(size));
        let Some(outline) = raster.outline_glyph(scaled) else {
            let empty = AtlasGlyph {
                x: 0,
                y: 0,
                width: 0,
                height: 0,
                offset: [0.0; 2],
            };
            self.glyphs.insert(key, empty);
            return Some(empty);
        };
        let bounds = outline.px_bounds();
        let (width, height) = (bounds.width() as u32, bounds.height() as u32);
        let (x, y) = self.allocate(width, height)?;
        outline.draw(|gx, gy, coverage| {
            let index = ((y + gy) * ATLAS_SIZE + x + gx) as usize;
            self.pixels[index] = (coverage.clamp(0.0, 1.0) * 255.0).round() as u8;
        });
        self.dirty = true;
        let found = AtlasGlyph {
            x,
            y,
            width,
            height,
            offset: [bounds.min.x, bounds.min.y],
        };
        self.glyphs.insert(key, found);
        Some(found)
    }

    /// Finds room for a `width` by `height` image with a pixel of padding.
    fn allocate(&mut self, width: u32, height: u32) -> Option<(u32, u32)> {
        if self.full || width + 2 > ATLAS_SIZE || height + 2 > ATLAS_SIZE {
            return None;
        }
        let (mut top, mut row_height, mut x) = self.row;
        if x + width + 1 > ATLAS_SIZE {
            top += row_height + 1;
            row_height = 0;
            x = 1;
        }
        if top + height + 1 > ATLAS_SIZE {
            self.full = true;
            log::warn!("the glyph atlas is full; some text will be missing");
            return None;
        }
        self.row = (top, row_height.max(height), x + width + 1);
        Some((x, top))
    }
}
