//! Immediate-mode widgets that build a triangle mesh each frame.

use std::collections::HashMap;

use crate::atlas::{ATLAS_SIZE, GlyphAtlas};
use crate::font::Fonts;
use crate::text::{Align, TextLayout, TextStyle, layout};

/// A color in sRGB with straight (not premultiplied) alpha.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Color(pub [u8; 4]);

impl Color {
    /// Opaque white.
    pub const WHITE: Self = Self([255, 255, 255, 255]);
    /// Opaque black.
    pub const BLACK: Self = Self([0, 0, 0, 255]);
    /// Nothing.
    pub const TRANSPARENT: Self = Self([0, 0, 0, 0]);

    /// A color from sRGB components and alpha.
    pub const fn rgba(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self([r, g, b, a])
    }
}

/// A vertex of the UI mesh: a position in pixels from the top-left corner
/// of the screen, coordinates into the glyph atlas, and a color.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct UiVertex {
    /// Pixels from the top-left corner.
    pub position: [f32; 2],
    /// Atlas coordinates, 0 to 1.
    pub uv: [f32; 2],
    /// sRGB color with straight alpha, multiplied by the atlas coverage.
    pub color: Color,
}

impl UiVertex {
    /// Size of one vertex in [`UiOutput::vertex_bytes`].
    pub const SIZE: usize = 20;
}

/// What a frame of UI draws: triangles over the glyph atlas.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct UiOutput {
    /// Vertices.
    pub vertices: Vec<UiVertex>,
    /// Triangle list indices into `vertices`.
    pub indices: Vec<u32>,
}

impl UiOutput {
    /// The vertices as little-endian bytes: position and UV as `f32`, then
    /// the color as four bytes.
    pub fn vertex_bytes(&self) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(self.vertices.len() * UiVertex::SIZE);
        for v in &self.vertices {
            for f in v.position.iter().chain(&v.uv) {
                bytes.extend_from_slice(&f.to_le_bytes());
            }
            bytes.extend_from_slice(&v.color.0);
        }
        bytes
    }

    /// The indices as little-endian `u32` bytes.
    pub fn index_bytes(&self) -> Vec<u8> {
        self.indices.iter().flat_map(|i| i.to_le_bytes()).collect()
    }

    fn quad(
        &mut self,
        min: [f32; 2],
        max: [f32; 2],
        uv_min: [f32; 2],
        uv_max: [f32; 2],
        color: Color,
    ) {
        let base = self.vertices.len() as u32;
        for (x, y, u, v) in [
            (min[0], min[1], uv_min[0], uv_min[1]),
            (max[0], min[1], uv_max[0], uv_min[1]),
            (max[0], max[1], uv_max[0], uv_max[1]),
            (min[0], max[1], uv_min[0], uv_max[1]),
        ] {
            self.vertices.push(UiVertex {
                position: [x, y],
                uv: [u, v],
                color,
            });
        }
        self.indices
            .extend([base, base + 1, base + 2, base, base + 2, base + 3]);
    }
}

/// The pointer as the game saw it this frame.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct UiInput {
    /// The pointer (mouse or touch) in pixels from the top-left corner, if
    /// it is over the window.
    pub pointer: Option<[f32; 2]>,
    /// Whether the primary button is held or the screen touched.
    pub down: bool,
}

/// A key that edits text, for [`Ui::key`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum UiKey {
    /// Deletes the character before the caret.
    Backspace,
    /// Deletes the character after the caret.
    Delete,
    /// Moves the caret one character back in reading order.
    Back,
    /// Moves the caret one character forward in reading order.
    Forward,
    /// Moves the caret to the start of the text.
    Home,
    /// Moves the caret to the end of the text.
    End,
    /// Submits the text and leaves the field.
    Enter,
    /// Leaves the field.
    Escape,
}

/// What a [`Ui::text_edit`] did this frame.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TextEditResponse {
    /// The text changed.
    pub changed: bool,
    /// Enter was pressed in the field.
    pub submitted: bool,
    /// The field has the keyboard focus.
    pub focused: bool,
}

/// Text input or a key waiting for the focused field.
#[derive(Clone, Debug, PartialEq)]
enum TextEvent {
    Text(String),
    Key(UiKey),
}

/// Where an area sits on the screen. `Start` and `End` follow the UI's
/// reading direction, so a right-to-left UI mirrors them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Anchor {
    /// The top corner where reading starts.
    TopStart,
    /// Top, centered.
    TopCenter,
    /// The top corner where reading ends.
    TopEnd,
    /// The middle of the screen.
    Center,
    /// The bottom corner where reading starts.
    BottomStart,
    /// Bottom, centered.
    BottomCenter,
    /// The bottom corner where reading ends.
    BottomEnd,
}

/// Colors and sizes of the widgets.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Style {
    /// Text size in pixels.
    pub text_size: f32,
    /// Text color.
    pub text: Color,
    /// Background of areas that have one.
    pub panel: Color,
    /// Button background.
    pub button: Color,
    /// Button background under the pointer.
    pub button_hovered: Color,
    /// Button background while pressed.
    pub button_pressed: Color,
    /// Filled part of progress bars.
    pub progress: Color,
    /// Empty part of progress bars.
    pub progress_track: Color,
    /// Background of text fields.
    pub field: Color,
    /// Background of the text field that has the keyboard focus.
    pub field_focused: Color,
    /// Space around an area's contents and inside buttons.
    pub padding: f32,
    /// Space between widgets.
    pub spacing: f32,
    /// Space between an area and the screen's edge.
    pub margin: f32,
}

impl Default for Style {
    fn default() -> Self {
        Self {
            text_size: 22.0,
            text: Color::rgba(235, 235, 240, 255),
            panel: Color::rgba(20, 22, 28, 200),
            button: Color::rgba(60, 64, 78, 255),
            button_hovered: Color::rgba(80, 86, 104, 255),
            button_pressed: Color::rgba(44, 48, 60, 255),
            progress: Color::rgba(90, 190, 120, 255),
            progress_track: Color::rgba(50, 52, 60, 255),
            field: Color::rgba(34, 36, 44, 255),
            field_focused: Color::rgba(28, 30, 38, 255),
            padding: 10.0,
            spacing: 8.0,
            margin: 16.0,
        }
    }
}

/// How the widgets of a container are arranged.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Container {
    /// Whether widgets go side by side instead of one under the other.
    row: bool,
    /// The container's inner edges: left, top and right, in area space.
    left: f32,
    top: f32,
    right: f32,
    /// Where the next widget goes: its distance from the start edge (along
    /// a row) and its top.
    cursor: [f32; 2],
    /// The bottom of the tallest widget so far.
    bottom: f32,
}

/// The area being built: its contents are laid out at the origin and moved
/// into place when it ends.
struct OpenArea {
    id: String,
    anchor: Anchor,
    background: Option<Color>,
    first_vertex: usize,
    first_index: usize,
    /// Where the area was placed last frame, for hit-testing this frame.
    offset: [f32; 2],
}

/// An immediate-mode UI: call [`begin`](Self::begin), add areas and
/// widgets, then [`end`](Self::end) and draw the output.
pub struct Ui {
    /// The fonts text is set in.
    pub fonts: Fonts,
    /// Widget colors and sizes.
    pub style: Style,
    /// Whether the UI reads right to left: areas mirror their anchors,
    /// rows run from the right and text starts at the right.
    pub rtl: bool,
    atlas: GlyphAtlas,
    output: UiOutput,
    screen: [f32; 2],
    input: UiInput,
    was_down: bool,
    /// The widget pressed while the button is held.
    pressed: Option<String>,
    /// The text field with the keyboard focus, and its caret as a byte
    /// index into its text.
    focus: Option<(String, usize)>,
    /// Typed text and keys for the focused field.
    events: Vec<TextEvent>,
    area: Option<OpenArea>,
    containers: Vec<Container>,
    offsets: HashMap<String, [f32; 2]>,
}

impl std::fmt::Debug for Ui {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Ui")
            .field("fonts", &self.fonts)
            .field("style", &self.style)
            .field("rtl", &self.rtl)
            .finish_non_exhaustive()
    }
}

impl Default for Ui {
    fn default() -> Self {
        Self::new(Fonts::default())
    }
}

impl Ui {
    /// A UI that sets text in `fonts`.
    pub fn new(fonts: Fonts) -> Self {
        Self {
            fonts,
            style: Style::default(),
            rtl: false,
            atlas: GlyphAtlas::new(),
            output: UiOutput::default(),
            screen: [0.0; 2],
            input: UiInput::default(),
            was_down: false,
            pressed: None,
            focus: None,
            events: Vec::new(),
            area: None,
            containers: Vec::new(),
            offsets: HashMap::new(),
        }
    }

    /// The glyph atlas the output's UV coordinates point into.
    pub fn atlas(&self) -> &GlyphAtlas {
        &self.atlas
    }

    /// The glyph atlas, to mark it uploaded.
    pub fn atlas_mut(&mut self) -> &mut GlyphAtlas {
        &mut self.atlas
    }

    /// Starts a frame on a screen of `size` pixels.
    pub fn begin(&mut self, size: [f32; 2], input: UiInput) {
        self.screen = size;
        self.was_down = self.input.down;
        self.input = input;
        self.output.vertices.clear();
        self.output.indices.clear();
    }

    /// Text typed since the last frame, such as winit's `KeyEvent::text`,
    /// for the text field with the focus. Control characters are dropped.
    /// Call it any time before that field is added; what no field takes is
    /// dropped at [`end`](Self::end).
    pub fn text(&mut self, text: &str) {
        let text: String = text.chars().filter(|c| !c.is_control()).collect();
        if !text.is_empty() {
            self.events.push(TextEvent::Text(text));
        }
    }

    /// A key pressed since the last frame, for the text field with the
    /// focus. Like [`text`](Self::text), in the order they happened.
    pub fn key(&mut self, key: UiKey) {
        self.events.push(TextEvent::Key(key));
    }

    /// Whether a text field has the keyboard focus, so that the game
    /// should not also treat keys as its own controls.
    pub fn wants_keyboard(&self) -> bool {
        self.focus.is_some()
    }

    /// Ends the frame and returns what to draw.
    pub fn end(&mut self) -> &UiOutput {
        assert!(self.area.is_none(), "an area was not ended");
        if !self.input.down {
            self.pressed = None;
        }
        self.events.clear();
        &self.output
    }

    /// Adds an area at `anchor`, `width` pixels wide, with an optional
    /// background, and lays out `add` inside it in a column. `id` must be
    /// unique within the frame.
    pub fn area(
        &mut self,
        id: &str,
        anchor: Anchor,
        width: f32,
        background: Option<Color>,
        add: impl FnOnce(&mut Self),
    ) {
        assert!(self.area.is_none(), "areas do not nest");
        let offset = self.offsets.get(id).copied().unwrap_or([0.0; 2]);
        self.area = Some(OpenArea {
            id: id.to_owned(),
            anchor,
            background,
            first_vertex: self.output.vertices.len(),
            first_index: self.output.indices.len(),
            offset,
        });
        let p = self.style.padding;
        self.containers.push(Container {
            row: false,
            left: p,
            top: p,
            right: width - p,
            cursor: [0.0, p],
            bottom: p,
        });
        add(self);
        let column = self.containers.pop().expect("the area's column");
        let area = self.area.take().expect("opened above");
        let height = column.bottom + p;

        let m = self.style.margin;
        let [sw, sh] = self.screen;
        let start = |rtl: bool| if rtl { sw - m - width } else { m };
        let x = match area.anchor {
            Anchor::TopStart | Anchor::BottomStart => start(self.rtl),
            Anchor::TopEnd | Anchor::BottomEnd => start(!self.rtl),
            Anchor::TopCenter | Anchor::Center | Anchor::BottomCenter => {
                ((sw - width) * 0.5).round()
            }
        };
        let y = match area.anchor {
            Anchor::TopStart | Anchor::TopCenter | Anchor::TopEnd => m,
            Anchor::Center => ((sh - height) * 0.5).round(),
            Anchor::BottomStart | Anchor::BottomCenter | Anchor::BottomEnd => sh - m - height,
        };
        // Move the contents from area space to the screen.
        for v in &mut self.output.vertices[area.first_vertex..] {
            v.position[0] += x;
            v.position[1] += y;
        }
        if let Some(color) = area.background {
            // The background goes under the contents.
            let mut background = UiOutput::default();
            let white = GlyphAtlas::white_uv();
            background.quad([x, y], [x + width, y + height], white, white, color);
            let base = self.output.vertices.len() as u32;
            self.output.vertices.extend(background.vertices);
            let indices: Vec<u32> = background.indices.iter().map(|i| i + base).collect();
            self.output
                .indices
                .splice(area.first_index..area.first_index, indices);
        }
        self.offsets.insert(area.id, [x, y]);
    }

    /// Lays out `add` side by side, from the start edge.
    pub fn row(&mut self, add: impl FnOnce(&mut Self)) {
        let parent = *self.containers.last().expect("rows go inside areas");
        self.containers.push(Container {
            row: true,
            left: parent.left,
            top: parent.cursor[1],
            right: parent.right,
            cursor: [0.0, parent.cursor[1]],
            bottom: parent.cursor[1],
        });
        add(self);
        let row = self.containers.pop().expect("pushed above");
        self.advance(row.right - row.left, row.bottom - row.top);
    }

    /// Reserves `width` by `height` pixels in the current container and
    /// returns its top-left corner in area space.
    fn allocate(&mut self, width: f32, height: f32) -> [f32; 2] {
        let rtl = self.rtl;
        let c = self.containers.last().expect("widgets go inside areas");
        let x = if c.row {
            if rtl {
                c.right - c.cursor[0] - width
            } else {
                c.left + c.cursor[0]
            }
        } else if rtl {
            c.right - width
        } else {
            c.left
        };
        let at = [x, c.cursor[1]];
        self.advance(width, height);
        at
    }

    fn advance(&mut self, width: f32, height: f32) {
        let spacing = self.style.spacing;
        let c = self.containers.last_mut().expect("widgets go inside areas");
        if c.row {
            c.cursor[0] += width + spacing;
            c.bottom = c.bottom.max(c.cursor[1] + height);
        } else {
            c.bottom = c.cursor[1] + height;
            c.cursor[1] += height + spacing;
        }
    }

    /// The width left in the current column, or the whole row's width.
    fn available_width(&self) -> f32 {
        let c = self.containers.last().expect("widgets go inside areas");
        (c.right - c.left - if c.row { c.cursor[0] } else { 0.0 }).max(0.0)
    }

    /// Lays out `text` in the UI's direction, wrapped to `wrap_width`.
    fn text_layout(&self, text: &str, wrap_width: Option<f32>, align: Align) -> TextLayout {
        layout(
            &self.fonts,
            text,
            &TextStyle {
                size: self.style.text_size,
                wrap_width,
                align,
                rtl: None,
            },
        )
    }

    /// Draws a laid out text with its top-left corner at `at`.
    fn draw_text(&mut self, text: &TextLayout, at: [f32; 2], color: Color) {
        let texel = 1.0 / ATLAS_SIZE as f32;
        for g in &text.glyphs {
            let Some(found) = self.atlas.glyph(&self.fonts, g.font, g.glyph, text.size) else {
                continue;
            };
            if found.width == 0 {
                continue;
            }
            let x = (at[0] + g.position[0] + found.offset[0]).round();
            let y = (at[1] + g.position[1] + found.offset[1]).round();
            let (w, h) = (found.width as f32, found.height as f32);
            let uv = [found.x as f32 * texel, found.y as f32 * texel];
            self.output.quad(
                [x, y],
                [x + w, y + h],
                uv,
                [uv[0] + w * texel, uv[1] + h * texel],
                color,
            );
        }
    }

    /// Draws a filled rectangle in area space.
    fn rect(&mut self, min: [f32; 2], max: [f32; 2], color: Color) {
        let white = GlyphAtlas::white_uv();
        self.output.quad(min, max, white, white, color);
    }

    /// Text that wraps to the width of its column.
    pub fn label(&mut self, text: &str) {
        let width = self.available_width();
        let layout = self.text_layout(text, Some(width), Align::Start);
        let height = layout.bounds[1];
        let at = self.allocate(width, height);
        let color = self.style.text;
        self.draw_text(&layout, at, color);
    }

    /// A button with a text on it. Returns `true` in the frame it is
    /// released under the pointer after being pressed on.
    pub fn button(&mut self, id: &str, text: &str) -> bool {
        let p = self.style.padding;
        let layout = self.text_layout(text, None, Align::Start);
        let size = [layout.bounds[0] + 2.0 * p, layout.bounds[1] + p];
        let at = self.allocate(size[0], size[1]);
        let offset = self.area.as_ref().map_or([0.0; 2], |a| a.offset);
        let hovered = self.input.pointer.is_some_and(|[px, py]| {
            let (x, y) = (px - offset[0], py - offset[1]);
            x >= at[0] && x < at[0] + size[0] && y >= at[1] && y < at[1] + size[1]
        });
        let key = self.area.as_ref().map_or(String::new(), |a| a.id.clone()) + "/" + id;
        if hovered && self.input.down && !self.was_down {
            self.pressed = Some(key.clone());
        }
        let held = self.pressed.as_deref() == Some(key.as_str());
        let clicked = held && hovered && !self.input.down;
        let color = match (held && self.input.down, hovered) {
            (true, _) => self.style.button_pressed,
            (false, true) => self.style.button_hovered,
            (false, false) => self.style.button,
        };
        self.rect(at, [at[0] + size[0], at[1] + size[1]], color);
        let text_color = self.style.text;
        self.draw_text(&layout, [at[0] + p, at[1] + p * 0.5], text_color);
        clicked
    }

    /// A single-line text field as wide as its column, editing `text`.
    /// Clicking it takes the keyboard focus; clicking elsewhere, Enter or
    /// Escape gives it up. It takes what [`text`](Self::text) and
    /// [`key`](Self::key) received. The caret moves in reading order, one
    /// character at a time. `id` must be unique within its area.
    pub fn text_edit(&mut self, id: &str, text: &mut String) -> TextEditResponse {
        let p = self.style.padding;
        let width = self.available_width();
        // An empty text has no lines; a space has one.
        let line = self.text_layout(" ", None, Align::Start).bounds[1];
        let size = [width, line + p];
        let at = self.allocate(size[0], size[1]);
        let offset = self.area.as_ref().map_or([0.0; 2], |a| a.offset);
        let hovered = self.input.pointer.is_some_and(|[px, py]| {
            let (x, y) = (px - offset[0], py - offset[1]);
            x >= at[0] && x < at[0] + size[0] && y >= at[1] && y < at[1] + size[1]
        });
        let key = self.area.as_ref().map_or(String::new(), |a| a.id.clone()) + "/" + id;
        let focused_here =
            |focus: &Option<(String, usize)>| focus.as_ref().is_some_and(|(k, _)| *k == key);
        if self.input.down && !self.was_down {
            if hovered {
                if !focused_here(&self.focus) {
                    self.focus = Some((key.clone(), text.len()));
                }
            } else if focused_here(&self.focus) {
                self.focus = None;
            }
        }

        let mut response = TextEditResponse::default();
        if focused_here(&self.focus) {
            let mut caret = self.focus.as_ref().map_or(0, |(_, c)| *c).min(text.len());
            while !text.is_char_boundary(caret) {
                caret -= 1;
            }
            let previous = |text: &str, i: usize| {
                text[..i]
                    .chars()
                    .next_back()
                    .map_or(i, |c| i - c.len_utf8())
            };
            let next =
                |text: &str, i: usize| text[i..].chars().next().map_or(i, |c| i + c.len_utf8());
            let mut leave = false;
            for event in std::mem::take(&mut self.events) {
                match event {
                    TextEvent::Text(typed) => {
                        text.insert_str(caret, &typed);
                        caret += typed.len();
                        response.changed = true;
                    }
                    TextEvent::Key(UiKey::Backspace) if caret > 0 => {
                        let start = previous(text, caret);
                        text.replace_range(start..caret, "");
                        caret = start;
                        response.changed = true;
                    }
                    TextEvent::Key(UiKey::Delete) if caret < text.len() => {
                        let end = next(text, caret);
                        text.replace_range(caret..end, "");
                        response.changed = true;
                    }
                    TextEvent::Key(UiKey::Back) => caret = previous(text, caret),
                    TextEvent::Key(UiKey::Forward) => caret = next(text, caret),
                    TextEvent::Key(UiKey::Home) => caret = 0,
                    TextEvent::Key(UiKey::End) => caret = text.len(),
                    TextEvent::Key(UiKey::Enter) => {
                        response.submitted = true;
                        leave = true;
                    }
                    TextEvent::Key(UiKey::Escape) => leave = true,
                    TextEvent::Key(_) => {}
                }
                if leave {
                    break;
                }
            }
            self.focus = if leave {
                None
            } else {
                Some((key.clone(), caret))
            };
        }
        let caret = self
            .focus
            .as_ref()
            .filter(|(k, _)| *k == key)
            .map(|(_, caret)| *caret);
        response.focused = caret.is_some();

        let color = if response.focused {
            self.style.field_focused
        } else {
            self.style.field
        };
        self.rect(at, [at[0] + size[0], at[1] + size[1]], color);
        // One line, never wrapped: a long text scrolls instead.
        let inner = (width - 2.0 * p).max(0.0);
        let mut layout = self.text_layout(text, None, Align::Start);
        let rtl = if text.is_empty() {
            self.rtl
        } else {
            layout.lines.first().is_some_and(|l| l.rtl)
        };
        if rtl {
            // Right-to-left text starts at the right edge.
            let shift = inner - layout.lines.first().map_or(0.0, |l| l.width);
            for g in &mut layout.glyphs {
                g.position[0] += shift;
            }
        }
        let caret_x = caret.map(|caret| caret_position(&layout, caret, rtl, inner));
        // Scroll so that the caret stays inside the field.
        let scroll = caret_x.map_or(0.0, |x| {
            if x > inner {
                inner - x
            } else if x < 0.0 {
                -x
            } else {
                0.0
            }
        });
        let origin = [at[0] + p, at[1] + p * 0.5];
        // Glyphs that do not fit whole inside the field are not drawn.
        layout.glyphs.retain_mut(|g| {
            g.position[0] += scroll;
            g.position[0] >= -0.5 && g.position[0] + g.advance <= inner + 0.5
        });
        let text_color = self.style.text;
        self.draw_text(&layout, origin, text_color);
        if let Some(x) = caret_x {
            let x = (origin[0] + x + scroll)
                .round()
                .min(origin[0] + inner - 2.0);
            self.rect([x, origin[1]], [x + 2.0, origin[1] + line], text_color);
        }
        response
    }

    /// A bar filled to `fraction` (0 to 1) from the start edge, `height`
    /// pixels tall and as wide as its column.
    pub fn progress_bar(&mut self, fraction: f32, height: f32) {
        let width = self.available_width();
        let at = self.allocate(width, height);
        let fraction = if fraction.is_nan() {
            0.0
        } else {
            fraction.clamp(0.0, 1.0)
        };
        let track = self.style.progress_track;
        self.rect(at, [at[0] + width, at[1] + height], track);
        let filled = (width * fraction).round();
        let x = if self.rtl {
            at[0] + width - filled
        } else {
            at[0]
        };
        let fill = self.style.progress;
        self.rect([x, at[1]], [x + filled, at[1] + height], fill);
    }
}

/// Where the caret before byte `caret` of a one-line layout goes, in pixels
/// from the layout's left edge. `end` is the right edge of an empty field.
fn caret_position(layout: &TextLayout, caret: usize, rtl: bool, end: f32) -> f32 {
    if layout.glyphs.is_empty() {
        return if rtl { end } else { 0.0 };
    }
    // The glyph that shows the character at the caret, or the last one
    // before it when it is inside a cluster.
    let at = layout
        .glyphs
        .iter()
        .filter(|g| g.cluster <= caret)
        .max_by_key(|g| g.cluster);
    let after_all = layout.glyphs.iter().all(|g| g.cluster < caret);
    match at {
        // Past the last character: where reading ends.
        Some(_) if after_all => {
            if rtl {
                layout
                    .glyphs
                    .iter()
                    .map(|g| g.position[0])
                    .fold(f32::MAX, f32::min)
            } else {
                layout
                    .glyphs
                    .iter()
                    .map(|g| g.position[0] + g.advance)
                    .fold(f32::MIN, f32::max)
            }
        }
        // Before the character: its leading edge.
        Some(g) if g.rtl => g.position[0] + g.advance,
        Some(g) => g.position[0],
        None => 0.0,
    }
}
