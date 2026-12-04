//! Shaping and laying out paragraphs of bidirectional text.

use std::ops::Range;

use unicode_bidi::{BidiInfo, Level};
use unicode_linebreak::{BreakClass, BreakOpportunity, break_property, linebreaks};

use crate::font::Fonts;

/// Horizontal alignment, relative to the reading direction: `Start` is the
/// left edge for left-to-right paragraphs and the right edge for
/// right-to-left ones.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Align {
    /// Where reading starts.
    #[default]
    Start,
    /// Centered.
    Center,
    /// Where reading ends.
    End,
}

/// A glyph placed in a layout.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlacedGlyph {
    /// Index of the font in [`Fonts`].
    pub font: u16,
    /// Glyph index in that font.
    pub glyph: u16,
    /// Position of the glyph's origin: x from the layout's left edge and y
    /// of the baseline from its top, in pixels.
    pub position: [f32; 2],
    /// Byte index in the text of the first character the glyph shows.
    pub cluster: usize,
    /// How far the glyph moves the pen, in pixels.
    pub advance: f32,
    /// Whether the glyph is in a right-to-left run: its text starts at its
    /// right edge.
    pub rtl: bool,
}

/// One line of a layout.
#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    /// Byte range of the line in the text, without the trailing space or
    /// line break.
    pub range: Range<usize>,
    /// Width of the line's glyphs in pixels.
    pub width: f32,
    /// Whether its paragraph reads right to left.
    pub rtl: bool,
}

/// A paragraph or more of text, shaped, broken into lines and placed.
#[derive(Clone, Debug, PartialEq)]
pub struct TextLayout {
    /// Text size in pixels.
    pub size: f32,
    /// The glyphs, line by line, each line from left to right.
    pub glyphs: Vec<PlacedGlyph>,
    /// The lines, top to bottom.
    pub lines: Vec<Line>,
    /// Width (the longest line, or the wrap width when aligned) and height
    /// of the layout in pixels.
    pub bounds: [f32; 2],
}

/// How to lay out text.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TextStyle {
    /// Size in pixels from the highest ascender to the lowest descender.
    pub size: f32,
    /// Lines wrap to fit this width where the Unicode line breaking
    /// algorithm allows (after spaces and hyphens, between ideographs), and
    /// words wider than a line are split between characters; `None` never
    /// wraps.
    pub wrap_width: Option<f32>,
    /// Alignment of each line.
    pub align: Align,
    /// Forces the base direction of every paragraph (`true` for right to
    /// left); `None` takes it from the first strong character, as the
    /// Unicode bidirectional algorithm does.
    pub rtl: Option<bool>,
}

impl Default for TextStyle {
    fn default() -> Self {
        Self {
            size: 20.0,
            wrap_width: None,
            align: Align::Start,
            rtl: None,
        }
    }
}

/// A shaped glyph before placement: advances are in pixels.
struct Shaped {
    font: u16,
    glyph: u16,
    advance: f32,
    offset: [f32; 2],
    cluster: usize,
}

/// Shapes `text` (a single directional run) with one font per stretch of
/// characters, returning glyphs in visual order (left to right).
fn shape_run(fonts: &Fonts, text: &str, base: usize, rtl: bool, size: f32) -> Vec<Shaped> {
    // Stretches of characters that use the same font, in logical order.
    let mut stretches: Vec<(usize, Range<usize>)> = Vec::new();
    for (i, c) in text.char_indices() {
        let font = fonts.font_for(c);
        let font = match stretches.last() {
            // Spaces and marks stay with the stretch they are in.
            Some(&(last, _)) if c.is_whitespace() || !fonts.fonts()[font].has_char(c) => last,
            _ => font,
        };
        match stretches.last_mut() {
            Some((last, range)) if *last == font => range.end = i + c.len_utf8(),
            _ => stretches.push((font, i..i + c.len_utf8())),
        }
    }
    if rtl {
        stretches.reverse();
    }
    let mut out = Vec::new();
    for (font, range) in stretches {
        let f = &fonts.fonts()[font];
        let face = f.face();
        let data = harfrust::ShaperData::new(&face);
        let shaper = data.shaper(&face).build();
        let scale = f.scale(size);
        let mut buffer = harfrust::UnicodeBuffer::new();
        buffer.push_str(&text[range.clone()]);
        buffer.set_direction(if rtl {
            harfrust::Direction::RightToLeft
        } else {
            harfrust::Direction::LeftToRight
        });
        buffer.guess_segment_properties();
        let shaped = shaper.shape(buffer, &[]);
        for (info, pos) in shaped.glyph_infos().iter().zip(shaped.glyph_positions()) {
            out.push(Shaped {
                font: font as u16,
                glyph: info.glyph_id as u16,
                advance: pos.x_advance as f32 * scale,
                offset: [pos.x_offset as f32 * scale, -pos.y_offset as f32 * scale],
                cluster: base + range.start + info.cluster as usize,
            });
        }
    }
    out
}

/// The width of `text` set in one direction.
fn measure(fonts: &Fonts, text: &str, rtl: bool, size: f32) -> f32 {
    shape_run(fonts, text, 0, rtl, size)
        .iter()
        .map(|g| g.advance)
        .sum()
}

/// Lays out `text`: paragraphs split at line breaks, each line wrapped where
/// the line breaking algorithm allows and reordered for display by the Unicode bidirectional
/// algorithm, then shaped run by run.
pub fn layout(fonts: &Fonts, text: &str, style: &TextStyle) -> TextLayout {
    let size = style.size;
    let (ascent, descent, gap) = fonts.fonts()[0].metrics(size);
    let line_height = (ascent - descent + gap).ceil();
    let base_level = style
        .rtl
        .map(|rtl| if rtl { Level::rtl() } else { Level::ltr() });
    let bidi = BidiInfo::new(text, base_level);
    let mut lines = Vec::new();

    for paragraph in &bidi.paragraphs {
        let rtl = paragraph.level.is_rtl();
        let mut range = paragraph.range.clone();
        // The paragraph separator is not drawn.
        while text[range.clone()].ends_with(['\n', '\r']) {
            range.end -= 1;
        }
        let fits = |r: Range<usize>| {
            style
                .wrap_width
                .is_none_or(|w| measure(fonts, &text[r], rtl, size) <= w)
        };
        let mut start = range.start;
        // The end of the text that fits on the line so far.
        let mut end = start;
        for (break_at, mandatory) in break_points(text, range.clone()) {
            if !fits(trim_end(text, start..break_at)) {
                if end > start {
                    lines.push((paragraph, trim_end(text, start..end), rtl));
                    start = end;
                }
                // A word wider than a whole line is split between
                // characters.
                while !fits(trim_end(text, start..break_at)) {
                    let split = longest_fitting(text, start..break_at, fits);
                    lines.push((paragraph, start..split, rtl));
                    start = split;
                }
            }
            end = break_at;
            if mandatory && break_at < range.end {
                lines.push((paragraph, trim_end(text, start..end), rtl));
                start = end;
            }
        }
        lines.push((paragraph, trim_end(text, start..end.max(start)), rtl));
    }

    let mut glyphs = Vec::new();
    let mut out_lines = Vec::new();
    let mut placed: Vec<(usize, f32)> = Vec::new();
    for (i, (paragraph, range, rtl)) in lines.into_iter().enumerate() {
        let first = glyphs.len();
        let mut x = 0.0;
        let baseline = i as f32 * line_height + ascent;
        if !range.is_empty() {
            let (levels, runs) = bidi.visual_runs(paragraph, range.clone());
            for run in runs {
                let run_rtl = levels[run.start].is_rtl();
                for g in shape_run(fonts, &text[run.clone()], run.start, run_rtl, size) {
                    glyphs.push(PlacedGlyph {
                        font: g.font,
                        glyph: g.glyph,
                        position: [x + g.offset[0], baseline + g.offset[1]],
                        cluster: g.cluster,
                        advance: g.advance,
                        rtl: run_rtl,
                    });
                    x += g.advance;
                }
            }
        }
        placed.push((first, x));
        out_lines.push(Line {
            range,
            width: x,
            rtl,
        });
    }

    let widest = out_lines.iter().map(|l| l.width).fold(0.0_f32, f32::max);
    let width = style.wrap_width.map_or(widest, |w| w.max(widest));
    for (i, line) in out_lines.iter().enumerate() {
        let end_aligned = match style.align {
            Align::Start => line.rtl,
            Align::End => !line.rtl,
            Align::Center => false,
        };
        let shift = match style.align {
            Align::Center => ((width - line.width) * 0.5).round(),
            _ if end_aligned => width - line.width,
            _ => 0.0,
        };
        let end = placed.get(i + 1).map_or(glyphs.len(), |p| p.0);
        for g in &mut glyphs[placed[i].0..end] {
            g.position[0] += shift;
        }
    }
    TextLayout {
        size,
        glyphs,
        bounds: [width, out_lines.len() as f32 * line_height],
        lines: out_lines,
    }
}

/// Where lines of `range` may break, by the Unicode line breaking algorithm
/// (UAX #14): byte offsets where the next line would start, and whether the
/// break is mandatory. The last one is `range.end`.
fn break_points(text: &str, range: Range<usize>) -> Vec<(usize, bool)> {
    let slice = &text[range.clone()];
    let mut points: Vec<(usize, bool)> = linebreaks(slice)
        .filter(|&(i, _)| i < slice.len())
        .map(|(i, kind)| (range.start + i, kind == BreakOpportunity::Mandatory))
        .collect();
    points.push((range.end, false));
    points
}

/// The end of the longest start of `range` that `fits`, splitting between
/// characters but never before a combining mark or joiner. At least one
/// character, so that a line never stays empty.
fn longest_fitting(text: &str, range: Range<usize>, fits: impl Fn(Range<usize>) -> bool) -> usize {
    let slice = &text[range.clone()];
    let mut ends = Vec::new();
    let mut chars = slice.char_indices().peekable();
    while let Some((i, c)) = chars.next() {
        let end = i + c.len_utf8();
        let next_attaches = chars.peek().is_some_and(|&(_, next)| {
            matches!(
                break_property(next as u32),
                BreakClass::CombiningMark | BreakClass::ZeroWidthJoiner
            )
        });
        if !next_attaches {
            ends.push(range.start + end);
        }
    }
    let first = ends.first().copied().unwrap_or(range.end);
    ends.into_iter()
        .take_while(|&end| fits(range.start..end))
        .last()
        .unwrap_or(first)
}

/// `range` without trailing whitespace.
fn trim_end(text: &str, range: Range<usize>) -> Range<usize> {
    let trimmed = text[range.clone()].trim_end_matches(char::is_whitespace);
    range.start..range.start + trimmed.len()
}
