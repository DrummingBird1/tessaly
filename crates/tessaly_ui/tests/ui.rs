//! Bidirectional layout and widgets, with the built-in font, which has no
//! Hebrew or Arabic glyphs: reordering and alignment do not need them.

use tessaly_ui::{Align, Anchor, Color, Font, Fonts, TextStyle, Ui, UiInput, layout};

/// The clusters of the first line's glyphs, left to right.
fn visual_clusters(text: &str, style: &TextStyle) -> Vec<usize> {
    let l = layout(&Fonts::default(), text, style);
    let mut glyphs = l.glyphs.clone();
    glyphs.sort_by(|a, b| a.position[0].total_cmp(&b.position[0]));
    glyphs.iter().map(|g| g.cluster).collect()
}

#[test]
fn latin_text_lays_out_left_to_right() {
    let l = layout(&Fonts::default(), "Hello", &TextStyle::default());
    assert_eq!(l.lines.len(), 1);
    assert!(!l.lines[0].rtl);
    let xs: Vec<f32> = l.glyphs.iter().map(|g| g.position[0]).collect();
    assert!(xs.windows(2).all(|w| w[0] < w[1]), "{xs:?}");
    assert!(l.glyphs.iter().all(|g| g.glyph != 0));
    assert!(l.bounds[0] > 40.0 && l.bounds[1] >= 20.0, "{:?}", l.bounds);
}

#[test]
fn hebrew_inside_latin_is_reversed() {
    // "abc " then alef, bet, gimel (two bytes each), then " def".
    let text = "abc \u{5d0}\u{5d1}\u{5d2} def";
    let clusters = visual_clusters(text, &TextStyle::default());
    assert_eq!(clusters, [0, 1, 2, 3, 8, 6, 4, 10, 11, 12, 13]);
}

#[test]
fn hebrew_paragraphs_read_right_to_left() {
    // Shalom, then a Latin word: the paragraph is right to left, so the
    // Latin word ends up on the left.
    let text = "\u{5e9}\u{5dc}\u{5d5}\u{5dd} hi";
    let style = TextStyle {
        wrap_width: Some(400.0),
        ..TextStyle::default()
    };
    let l = layout(&Fonts::default(), text, &style);
    assert!(l.lines[0].rtl);
    let clusters = visual_clusters(text, &style);
    assert_eq!(clusters, [9, 10, 8, 6, 4, 2, 0]);
    // Aligned to the start, which is the right edge.
    let right = l
        .glyphs
        .iter()
        .map(|g| g.position[0])
        .fold(0.0_f32, f32::max);
    assert!(right > 300.0, "{right}");
    // Forcing left to right keeps the Hebrew word reversed but puts it
    // first.
    let ltr = TextStyle {
        rtl: Some(false),
        ..TextStyle::default()
    };
    assert_eq!(visual_clusters(text, &ltr), [6, 4, 2, 0, 8, 9, 10]);
}

#[test]
fn long_text_wraps_at_spaces() {
    let style = TextStyle {
        wrap_width: Some(120.0),
        ..TextStyle::default()
    };
    let text = "one two three four five";
    let l = layout(&Fonts::default(), text, &style);
    assert!(l.lines.len() >= 3, "{:?}", l.lines);
    for line in &l.lines {
        assert!(line.width <= 120.0 || !text[line.range.clone()].contains(' '));
        assert!(!text[line.range.clone()].ends_with(' '));
    }
    // Line breaks start paragraphs.
    let two = layout(&Fonts::default(), "a\nb", &TextStyle::default());
    assert_eq!(two.lines.len(), 2);
    let centered = layout(
        &Fonts::default(),
        "a",
        &TextStyle {
            wrap_width: Some(100.0),
            align: Align::Center,
            ..TextStyle::default()
        },
    );
    assert!((centered.glyphs[0].position[0] - 44.0).abs() < 6.0);
}

fn frame(ui: &mut Ui, pointer: [f32; 2], down: bool) -> bool {
    ui.begin(
        [800.0, 600.0],
        UiInput {
            pointer: Some(pointer),
            down,
        },
    );
    let mut clicked = false;
    ui.area("menu", Anchor::TopStart, 200.0, Some(Color::BLACK), |ui| {
        ui.label("Menu");
        clicked = ui.button("play", "Play");
    });
    ui.end();
    clicked
}

#[test]
fn buttons_click_on_release() {
    let mut ui = Ui::default();
    // The first frame places the area; the button is about 60 px down.
    assert!(!frame(&mut ui, [0.0, 0.0], false));
    let on = [40.0, 80.0];
    assert!(!frame(&mut ui, on, true));
    assert!(frame(&mut ui, on, false), "released over the button");
    // Pressing elsewhere and releasing over it does nothing.
    assert!(!frame(&mut ui, [500.0, 500.0], true));
    assert!(!frame(&mut ui, on, false));
}

#[test]
fn right_to_left_mirrors_the_layout() {
    let mut ui = Ui::default();
    ui.rtl = true;
    ui.begin([800.0, 600.0], UiInput::default());
    ui.area("hud", Anchor::TopStart, 200.0, Some(Color::BLACK), |ui| {
        ui.progress_bar(0.25, 10.0);
    });
    let output = ui.end().clone();
    let xs = output.vertices.iter().map(|v| v.position[0]);
    let min = xs.clone().fold(f32::MAX, f32::min);
    let max = xs.fold(0.0_f32, f32::max);
    // The area hugs the right edge, inside the margin.
    assert_eq!((min, max), (584.0, 784.0));
    // The background is drawn first, then the track, then the fill,
    // which starts at the right.
    let quad = |i: usize| &output.vertices[output.indices[i * 6] as usize..][..4];
    assert_eq!(quad(0)[0].color, Color::BLACK);
    let fill = quad(2);
    assert_eq!(fill[0].color, ui.style.progress);
    assert_eq!((fill[0].position[0], fill[1].position[0]), (729.0, 774.0));
}

#[test]
fn fonts_must_be_fonts() {
    assert!(Font::from_bytes(b"not a font".to_vec()).is_err());
}

/// With a system font that has Hebrew and Arabic, they get real glyphs and
/// Arabic letters take their joined forms.
#[test]
fn system_fonts_shape_hebrew_and_arabic() {
    let candidates = [
        "C:/Windows/Fonts/arial.ttf",
        "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
        "/System/Library/Fonts/Supplemental/Arial.ttf",
    ];
    let Some(bytes) = candidates.iter().find_map(|p| std::fs::read(p).ok()) else {
        eprintln!("skipped: no system font with Hebrew and Arabic");
        return;
    };
    let mut fonts = Fonts::default();
    fonts.push(Font::from_bytes(bytes).unwrap());
    let style = TextStyle::default();
    let hebrew = layout(&fonts, "\u{5e9}\u{5dc}\u{5d5}\u{5dd}", &style);
    assert!(hebrew.glyphs.iter().all(|g| g.font == 1 && g.glyph != 0));
    // Seen alone, seen at the start of a word: different glyphs.
    let alone = layout(&fonts, "\u{633}", &style).glyphs[0].glyph;
    let word = layout(&fonts, "\u{633}\u{644}\u{627}\u{645}", &style);
    let first = word.glyphs.iter().find(|g| g.cluster == 0).unwrap();
    assert_ne!(alone, first.glyph, "Arabic letters join");
}

#[test]
fn lines_break_where_unicode_allows() {
    let narrow = |width: f32| TextStyle {
        wrap_width: Some(width),
        ..TextStyle::default()
    };
    let lines = |text: &str, width: f32| -> Vec<String> {
        layout(&Fonts::default(), text, &narrow(width))
            .lines
            .iter()
            .map(|l| text[l.range.clone()].to_owned())
            .collect()
    };
    // After a hyphen.
    assert_eq!(lines("well-known", 80.0), ["well-", "known"]);
    // Between ideographs, which have no spaces.
    let ideographs = lines("\u{6f22}\u{5b57}\u{6f22}\u{5b57}\u{6f22}\u{5b57}", 40.0);
    assert!(ideographs.len() >= 2, "{ideographs:?}");
    assert!(ideographs.iter().all(|l| !l.is_empty()));
    // A word wider than the line is split between characters, and every
    // piece fits.
    let word = "Supercalifragilistic";
    let style = narrow(70.0);
    let l = layout(&Fonts::default(), word, &style);
    assert!(l.lines.len() >= 3, "{:?}", l.lines);
    assert!(
        l.lines.iter().all(|line| line.width <= 70.0),
        "{:?}",
        l.lines
    );
    let joined: String = l
        .lines
        .iter()
        .map(|line| &word[line.range.clone()])
        .collect();
    assert_eq!(joined, word);
    // A combining mark stays with its letter: "e" and an acute accent.
    let accented = "e\u{301}e\u{301}e\u{301}e\u{301}e\u{301}e\u{301}";
    for line in layout(&Fonts::default(), accented, &narrow(20.0)).lines {
        assert!(!accented[line.range].starts_with('\u{301}'));
    }
    // The line separator always breaks.
    assert_eq!(lines("a\u{2028}b", 400.0).len(), 2);
}

/// One frame with a text field; returns its response and the text.
fn field_frame(
    ui: &mut Ui,
    text: &mut String,
    pointer: [f32; 2],
    down: bool,
    events: impl FnOnce(&mut Ui),
) -> tessaly_ui::TextEditResponse {
    events(ui);
    ui.begin(
        [800.0, 600.0],
        UiInput {
            pointer: Some(pointer),
            down,
        },
    );
    let mut response = Default::default();
    ui.area("chat", Anchor::TopStart, 300.0, None, |ui| {
        response = ui.text_edit("message", text);
    });
    ui.end();
    response
}

#[test]
fn text_fields_take_typing_while_focused() {
    use tessaly_ui::UiKey;

    let mut ui = Ui::default();
    let mut text = String::new();
    let on = [50.0, 30.0];
    let off = [500.0, 500.0];
    // Placed; typing without the focus goes nowhere.
    let r = field_frame(&mut ui, &mut text, off, false, |ui| ui.text("lost"));
    assert!(!r.focused && text.is_empty());
    // A click focuses it.
    field_frame(&mut ui, &mut text, on, true, |_| {});
    let r = field_frame(&mut ui, &mut text, on, false, |_| {});
    assert!(r.focused && ui.wants_keyboard());
    let r = field_frame(&mut ui, &mut text, on, false, |ui| {
        ui.text("hel");
        ui.text("lo\u{7}");
    });
    assert!(r.changed);
    assert_eq!(text, "hello");
    // Editing at the caret, with a two-byte character.
    field_frame(&mut ui, &mut text, on, false, |ui| {
        ui.key(UiKey::Backspace);
        ui.key(UiKey::Home);
        ui.key(UiKey::Delete);
        ui.text("\u{5e9}");
        ui.key(UiKey::End);
        ui.key(UiKey::Back);
        ui.text("!");
    });
    assert_eq!(text, "\u{5e9}el!l");
    // The caret is drawn: the field, the glyphs and a 2 px wide bar.
    let output = ui.end().clone();
    assert!(output.vertices.len() >= 4 * 3, "{}", output.vertices.len());
    // Enter submits and leaves the field.
    let r = field_frame(&mut ui, &mut text, on, false, |ui| ui.key(UiKey::Enter));
    assert!(r.submitted && !r.focused && !ui.wants_keyboard());
    // Clicking elsewhere also leaves it.
    field_frame(&mut ui, &mut text, on, true, |_| {});
    assert!(ui.wants_keyboard());
    field_frame(&mut ui, &mut text, off, false, |_| {});
    field_frame(&mut ui, &mut text, off, true, |_| {});
    assert!(!ui.wants_keyboard());
}

#[test]
fn long_text_in_a_field_scrolls_to_the_caret() {
    let mut ui = Ui::default();
    let mut text = "a long line of text that does not fit in the field".to_owned();
    let on = [50.0, 30.0];
    field_frame(&mut ui, &mut text, on, false, |_| {});
    field_frame(&mut ui, &mut text, on, true, |_| {});
    field_frame(&mut ui, &mut text, on, false, |_| {});
    let output = ui.end().clone();
    // Nothing is drawn outside the field.
    let max = output
        .vertices
        .iter()
        .map(|v| v.position[0])
        .fold(0.0_f32, f32::max);
    assert!(max <= 16.0 + 300.0, "{max}");
}

#[test]
fn system_fallbacks_follow_the_built_in_font() {
    let fonts = Fonts::with_system_fallbacks();
    assert!(!fonts.fonts().is_empty());
    if fonts.fonts().len() == 1 {
        eprintln!("skipped: no system font with Hebrew");
        return;
    }
    let l = layout(
        &fonts,
        "Hi \u{5e9}\u{5dc}\u{5d5}\u{5dd}",
        &TextStyle::default(),
    );
    assert!(l.glyphs.iter().all(|g| g.glyph != 0));
    // Latin stays in the built-in font.
    assert!(
        l.glyphs
            .iter()
            .filter(|g| g.cluster < 2)
            .all(|g| g.font == 0)
    );
    assert!(
        l.glyphs
            .iter()
            .filter(|g| g.cluster > 2)
            .all(|g| g.font > 0)
    );
}
