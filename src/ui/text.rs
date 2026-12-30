//! The text styles (`docs/design/design-system.md` §4.2). No other text style exists.

use std::borrow::Cow;

use iced::widget::text::{IntoFragment, LineHeight, Wrapping};
use iced::widget::{rich_text, span, text, Text};
use iced::{Color, Element, Font, Pixels};

use super::tokens::*;

fn styled<'a>(
    content: impl IntoFragment<'a>,
    size: f32,
    line: f32,
    font: Font,
    color: Color,
) -> Text<'a> {
    text(content)
        .size(size)
        .line_height(LineHeight::Absolute(Pixels(line)))
        .font(font)
        .color(color)
}

/// The label of a control that sets its own text color by state (a button): no color of its own.
pub fn label<'a>(content: impl IntoFragment<'a>, font: Font) -> Text<'a> {
    text(content)
        .size(TEXT_BODY)
        .line_height(LineHeight::Absolute(Pixels(LINE_BODY)))
        .font(font)
}

/// A page title; a panel's title; the title of a whole-window empty state.
pub fn heading<'a>(content: impl IntoFragment<'a>) -> Text<'a> {
    styled(content, TEXT_HEADING, LINE_HEADING, font_strong(), TEXT)
}

/// A section title; a dialog's title; the title of an empty pane.
pub fn title<'a>(content: impl IntoFragment<'a>) -> Text<'a> {
    styled(content, TEXT_TITLE, LINE_TITLE, font_strong(), TEXT)
}

/// Everything else: labels, values, lines of text.
pub fn body<'a>(content: impl IntoFragment<'a>) -> Text<'a> {
    styled(content, TEXT_BODY, LINE_BODY, font(), TEXT)
}

/// The value that matters in a line.
pub fn strong<'a>(content: impl IntoFragment<'a>) -> Text<'a> {
    styled(content, TEXT_BODY, LINE_BODY, font_strong(), TEXT)
}

/// Help, descriptions, meta.
pub fn secondary<'a>(content: impl IntoFragment<'a>) -> Text<'a> {
    styled(content, TEXT_BODY, LINE_BODY, font(), TEXT_SECONDARY)
}

/// What went wrong, next to where it did.
pub fn error<'a>(content: impl IntoFragment<'a>) -> Text<'a> {
    styled(content, TEXT_BODY, LINE_BODY, font(), ERROR)
}

/// File names, paths, timecodes, examples of names; in `TEXT_SECONDARY` (a file name in a list
/// takes `.color(TEXT)`).
pub fn mono<'a>(content: impl IntoFragment<'a>) -> Text<'a> {
    styled(content, TEXT_MONO, LINE_BODY, FONT_MONO, TEXT_SECONDARY)
}

/// Badges, counters, key caps, the second line of a dense row.
pub fn caption<'a>(content: impl IntoFragment<'a>) -> Text<'a> {
    styled(content, TEXT_CAPTION, LINE_CAPTION, font(), TEXT_SECONDARY)
}

/// A caption that is a fact to notice: a badge.
pub fn caption_strong<'a>(content: impl IntoFragment<'a>) -> Text<'a> {
    styled(
        content,
        TEXT_CAPTION,
        LINE_CAPTION,
        font_strong(),
        TEXT_SECONDARY,
    )
}

/// The label of a mini chip in a file list row.
pub fn chip_mini<'a>(content: impl IntoFragment<'a>) -> Text<'a> {
    styled(content, TEXT_CHIP_MINI, LINE_CHIP_MINI, font(), TAG_TEXT)
}

/// The cue under the windowed video, `scale` times its medium size.
pub fn subtitle<'a>(content: impl IntoFragment<'a>, scale: f32) -> Text<'a> {
    styled(
        content,
        TEXT_SUBTITLE * scale,
        LINE_SUBTITLE * scale,
        font(),
        TEXT,
    )
}

/// The caption over fullscreen video, `scale` times its medium size.
pub fn video_caption<'a>(content: impl IntoFragment<'a>, scale: f32) -> Text<'a> {
    styled(
        content,
        TEXT_VIDEO_CAPTION * scale,
        LINE_VIDEO_CAPTION * scale,
        font(),
        TEXT,
    )
}

/// The text of a tooltip. It breaks between words, and inside a word longer than the line (a file
/// name has no spaces): otherwise it runs past the tooltip's box, which stops at its widest.
pub fn tooltip<'a>(content: impl IntoFragment<'a>) -> Text<'a> {
    styled(content, TEXT_TOOLTIP, LINE_TOOLTIP, font(), TEXT).wrapping(Wrapping::WordOrGlyph)
}

/// The bundled Inter Regular, parsed once.
fn inter() -> Option<&'static ttf_parser::Face<'static>> {
    use std::sync::OnceLock;
    static INTER: OnceLock<Option<ttf_parser::Face<'static>>> = OnceLock::new();
    INTER
        .get_or_init(|| ttf_parser::Face::parse(FONT_FILES[0], 0).ok())
        .as_ref()
}

/// The bundled Inter SemiBold ([`strong`] text), parsed once.
fn inter_semibold() -> Option<&'static ttf_parser::Face<'static>> {
    use std::sync::OnceLock;
    static INTER_SEMIBOLD: OnceLock<Option<ttf_parser::Face<'static>>> = OnceLock::new();
    INTER_SEMIBOLD
        .get_or_init(|| ttf_parser::Face::parse(FONT_FILES[1], 0).ok())
        .as_ref()
}

/// How wide `c` is in `face` at `size` px; a character the face does not have (CJK, Hangul,
/// kana in Inter), or no face, counts as [`missing_advance`].
fn char_width(face: Option<&ttf_parser::Face<'_>>, c: char, size: f32) -> f32 {
    face.and_then(|face| advance_in(face, c, size))
        .unwrap_or_else(|| missing_advance(c, size))
}

/// How wide a character the font lacks draws at `size` px, in the font it falls back to: one em,
/// as the CJK fonts draw it, [`EMOJI_EM`] em for a colour emoji (#544, #572), nothing for a mark
/// drawn into the syllable before it (#573, see [`is_composing_cjk_mark`]).
fn missing_advance(c: char, size: f32) -> f32 {
    if is_composing_cjk_mark(c) {
        0.0
    } else if is_colour_emoji(c) {
        EMOJI_EM * size
    } else {
        size
    }
}

/// `c`'s own advance in `face` at `size` px, `None` when the face does not have it.
fn advance_in(face: &ttf_parser::Face<'_>, c: char, size: f32) -> Option<f32> {
    let advance = face.glyph_hor_advance(face.glyph_index(c)?)?;
    Some(f32::from(advance) * size / f32::from(face.units_per_em()))
}

/// How wide `c` is at `size` px in the UI language's Regular face: the CJK family's own advance
/// when the UI language draws in one and it has `c` (its Latin is wider than Inter's, #539),
/// else Inter's (see [`char_width`]).
fn regular_advance(cjk: Option<&ttf_parser::Face<'_>>, c: char, size: f32) -> f32 {
    cjk.and_then(|face| advance_in(face, c, size))
        .unwrap_or_else(|| char_width(inter(), c, size))
}

/// How wide `line` is at `size` px in the UI language's Regular font (see [`regular_advance`]).
pub fn text_width(line: &str, size: f32) -> f32 {
    let [cjk, _] = cjk_faces();
    line_width(line, |c| regular_advance(cjk, c, size))
}

/// How wide `line` is: the sum of its clusters (characters as the reader sees them), each
/// [`cluster_width`] wide with `advance`.
pub fn line_width(line: &str, advance: impl Fn(char) -> f32) -> f32 {
    use unicode_segmentation::UnicodeSegmentation;
    line.graphemes(true)
        .map(|g| cluster_width(g, &advance))
        .sum()
}

/// How wide one grapheme cluster draws, each character `advance(c)` wide: the sum of its
/// characters, except an emoji made of several that starts with an emoji (a family joined with
/// U+200D, a skin tone), is a text-style emoji with a skin tone (✌🏽), or holds U+FE0F or a keycap
/// mark (❤️, 1️⃣), which draws as one emoji, as wide as [`EMOJI_PROBE`] measures (#579).
/// Everything else keeps the sum, which errs wide:
/// - a flag, also with a mark after it: Segoe UI Emoji on Windows draws its two letters side by
///   side (on Linux and macOS a flag draws as one emoji, a little narrower);
/// - a skin tone after a letter, which draws as the letter and a swatch.
///
/// A joined emoji newer than the system's emoji font draws as its parts side by side and is
/// measured short; such names are rare.
pub fn cluster_width(cluster: &str, advance: impl Fn(char) -> f32) -> f32 {
    let mut chars = cluster.chars();
    let first = chars.next();
    let second = chars.next();
    let one_emoji = second.is_some()
        && !cluster.chars().any(is_regional_indicator)
        && (first.is_some_and(is_colour_emoji)
            || (first.is_some_and(takes_skin_tone) && second.is_some_and(is_skin_tone))
            || cluster
                .chars()
                .any(|c| matches!(c, '\u{FE0F}' | '\u{20E3}')));
    if one_emoji {
        advance(EMOJI_PROBE)
    } else {
        cluster.chars().map(advance).sum()
    }
}

/// An emoji drawn as text unless something follows it, and which a skin tone colours (☝, ✌, ✍, ⛹).
fn takes_skin_tone(c: char) -> bool {
    use unicode_properties::{EmojiStatus, UnicodeEmoji};
    c.emoji_status() == EmojiStatus::EmojiModifierBase
}

/// One of the five skin tones (U+1F3FB–U+1F3FF).
fn is_skin_tone(c: char) -> bool {
    ('\u{1F3FB}'..='\u{1F3FF}').contains(&c)
}

/// One of the 26 letters a flag is written with (U+1F1E6–U+1F1FF).
fn is_regional_indicator(c: char) -> bool {
    ('\u{1F1E6}'..='\u{1F1FF}').contains(&c)
}

/// A colour emoji no bundled font has, so every measure counts it as the emoji font draws one
/// ([`missing_advance`]): what an emoji made of several characters is measured as.
const EMOJI_PROBE: char = '\u{1F389}';

/// The bundled CJK files' faces, parsed once each (by the file's address), for the UI language
/// that draws in them.
fn cjk_faces() -> [Option<&'static ttf_parser::Face<'static>>; 2] {
    use std::collections::HashMap;
    use std::sync::{Mutex, OnceLock};
    type Faces = HashMap<usize, Option<&'static ttf_parser::Face<'static>>>;
    static PARSED: OnceLock<Mutex<Faces>> = OnceLock::new();
    let Some(files) = crate::ui::tokens::cjk_files() else {
        return [None, None];
    };
    let mut parsed = PARSED
        .get_or_init(Default::default)
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    files.map(|file| {
        *parsed.entry(file.as_ptr() as usize).or_insert_with(|| {
            ttf_parser::Face::parse(file, 0)
                .ok()
                .map(|face| &*Box::leak(Box::new(face)))
        })
    })
}

/// How wide `c` is at `size` px in the widest face a UI label can be drawn in, Regular or strong:
/// Inter Regular and SemiBold, and the CJK family's Regular and Bold when the UI language uses
/// it. No face is narrower everywhere (Inter SemiBold's space is narrower than Regular's, a CJK
/// font's digits wider than Inter's), so the widest of them is taken a character at a time.
fn any_style_advance(cjk: &[Option<&ttf_parser::Face<'_>>; 2], c: char, size: f32) -> f32 {
    let inter = char_width(inter(), c, size).max(char_width(inter_semibold(), c, size));
    cjk.iter()
        .flatten()
        .map(|face| char_width(Some(face), c, size))
        .fold(inter, f32::max)
}

/// How wide `line` is at most at `size` px in the UI's text styles, Regular or strong, in the UI
/// language's font: room for a label that is either, as its state changes (a checked tag, #528).
pub fn any_style_width(line: &str, size: f32) -> f32 {
    let cjk = cjk_faces();
    line_width(line, |c| any_style_advance(&cjk, c, size))
}

/// `line` in body text cut with "…" so it is at most `width` px wide, measured as
/// [`text_width`] (an average width a character can run past its room in Cyrillic or CJK,
/// #391). iced cannot cut text itself; a clipping container behind it keeps a misjudged line
/// from drawing past its background.
pub fn fit_body(line: &str, width: f32) -> Cow<'_, str> {
    fit_measured(line, width, TEXT_BODY)
}

/// `line` in caption text cut with "…" so it is at most `width` px wide, as [`fit_body`] (#399).
pub fn fit_caption(line: &str, width: f32) -> Cow<'_, str> {
    fit_measured(line, width, TEXT_CAPTION)
}

/// One pass that stops as soon as the line is known not to fit, so a long comment costs what
/// its row shows, not its whole length (it runs for every row on every view).
fn fit_measured(line: &str, width: f32, size: f32) -> Cow<'_, str> {
    let [cjk, _] = cjk_faces();
    fit_regular(line, width, size, cjk)
}

/// `line` cut with "…" to `width` px at `size` px, measured in `cjk` (the UI language's CJK
/// Regular face, if any) and Inter as [`regular_advance`].
fn fit_regular<'a>(
    line: &'a str,
    width: f32,
    size: f32,
    cjk: Option<&ttf_parser::Face<'_>>,
) -> Cow<'a, str> {
    cut_with_ellipsis(
        line,
        measured_cut(line, width, |c| regular_advance(cjk, c, size)),
    )
}

/// `line` cut with "…" so it is at most `width` px wide at `size` px measured as
/// [`any_style_width`]: it fits whether it is drawn Regular or strong (#528).
pub fn fit_any_style(line: &str, width: f32, size: f32) -> Cow<'_, str> {
    let cjk = cjk_faces();
    cut_with_ellipsis(
        line,
        measured_cut(line, width, |c| any_style_advance(&cjk, c, size)),
    )
}

/// `line` up to `end` with "…" after it, or whole when `end` is `None`.
fn cut_with_ellipsis(line: &str, end: Option<usize>) -> Cow<'_, str> {
    match end {
        Some(end) => Cow::Owned(format!("{}…", line[..end].trim_end())),
        None => Cow::Borrowed(line),
    }
}

/// Where `line` must stop to end in "…" within `width` px, each character `advance(c)` wide: the
/// byte index the "…" goes after, or `None` when the whole line fits. One pass, stopping early.
/// It cuts between whole characters as the reader sees them (grapheme clusters, each as wide as
/// its characters), never inside a flag, an emoji sequence or a syllable (#568).
fn measured_cut(line: &str, width: f32, advance: impl Fn(char) -> f32) -> Option<usize> {
    use unicode_segmentation::UnicodeSegmentation;
    let room = width - advance('…');
    let mut used = 0.0;
    // Where the text stops if it gets a "…": the last cluster that fits in `room`.
    let mut cut = None;
    for (at, cluster) in line.grapheme_indices(true) {
        used += cluster_width(cluster, &advance);
        if cut.is_none() && used > room {
            cut = Some(at);
        }
        if used > width {
            return Some(cut.unwrap_or(at));
        }
    }
    None
}

/// How many em a colour emoji takes when the font lacks it ([`missing_advance`]): Noto Color Emoji draws one 1.245 em
/// wide, Segoe UI Emoji a little less, so a name of emoji errs wide rather than short (#544).
const EMOJI_EM: f32 = 1.25;

/// The bundled JetBrains Mono, parsed once.
fn mono_face() -> Option<&'static ttf_parser::Face<'static>> {
    use std::sync::OnceLock;
    static MONO: OnceLock<Option<ttf_parser::Face<'static>>> = OnceLock::new();
    MONO.get_or_init(|| ttf_parser::Face::parse(FONT_FILES[2], 0).ok())
        .as_ref()
}

/// How wide `c` is in `mono` text: `MONO_CHAR_WIDTH` (JetBrains Mono's fixed advance) for a
/// character the font has; nothing for one it draws with no advance, a combining accent as in a
/// name copied from a Mac (NFD, #547); one em for one it does not have (CJK, Hangul, kana), as
/// the CJK fonts draw it (#538). Without the font every character counts as one em, so a name
/// errs wide. A decomposed Japanese or Korean name (NFD, from a Mac) is drawn composed, so its
/// marks take no room: a dakuten or handakuten, and a Hangul syllable's vowel and final jamo,
/// count as nothing, its initial jamo as the syllable's em (#551). A colour emoji the font does
/// not have counts as [`EMOJI_EM`] em, as the emoji fonts draw it (#544).
fn mono_advance(c: char) -> f32 {
    let missing = missing_advance(c, TEXT_MONO);
    let Some(face) = mono_face() else {
        return missing;
    };
    match face.glyph_index(c) {
        Some(glyph) if face.glyph_hor_advance(glyph) == Some(0) => 0.0,
        Some(_) => MONO_CHAR_WIDTH,
        None => missing,
    }
}

/// A character drawn as a colour emoji when the font lacks it: one with Unicode's
/// Emoji_Presentation (🎉, ✅, ⭐, the regional indicators of a flag, the skin tones), or any
/// emoji in the pictograph planes from U+1F000 (🕴, which the emoji font draws in colour too).
fn is_colour_emoji(c: char) -> bool {
    use unicode_properties::{EmojiStatus, UnicodeEmoji};
    match c.emoji_status() {
        EmojiStatus::EmojiPresentation
        | EmojiStatus::EmojiPresentationAndModifierBase
        | EmojiStatus::EmojiPresentationAndEmojiComponent
        | EmojiStatus::EmojiPresentationAndModifierAndEmojiComponent => true,
        _ => c >= '\u{1F000}' && c.is_emoji_char(),
    }
}

/// A combining kana voicing mark (U+3099, U+309A), or a conjoining Hangul vowel or final jamo
/// (U+1160–U+11FF, U+D7B0–U+D7FF): drawn as part of the character or syllable before it.
fn is_composing_cjk_mark(c: char) -> bool {
    matches!(c, '\u{3099}' | '\u{309A}' | '\u{1160}'..='\u{11FF}' | '\u{D7B0}'..='\u{D7FF}')
}

/// How wide `line` is in `mono` text, each character [`mono_advance`] wide.
pub fn mono_width(line: &str) -> f32 {
    line_width(line, mono_advance)
}

/// `line` in `mono` text cut with "…" so it is at most `width` px wide, each character
/// [`mono_advance`] wide: a CJK name is cut where it really ends, not at half its width (#538).
pub fn fit_mono(line: &str, width: f32) -> Cow<'_, str> {
    cut_with_ellipsis(line, measured_cut(line, width, mono_advance))
}

/// How wide `c` counts in a wrapped-line estimate of body text: `average`, the caller's
/// per-character estimate, or one em for a character Inter does not have (CJK, Hangul, kana),
/// which the CJK font draws that wide (#548), a colour emoji [`EMOJI_EM`] em (#572).
fn estimated_body_advance(c: char, average: f32) -> f32 {
    match inter() {
        Some(face) if face.glyph_index(c).is_some() => average,
        _ => missing_advance(c, TEXT_BODY),
    }
}

/// How a line of body text wraps in rows `width` px wide, by [`wrap_estimate`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WrapEstimate {
    /// The rows it takes, or `max_rows + 1` when it takes more.
    pub rows: usize,
    /// When it takes more than `max_rows`: the byte index to cut it at so that it ends with "…"
    /// within `max_rows` rows.
    pub cut: Option<usize>,
}

/// An estimate of how `line` (no line break in it) wraps in rows `width` px wide, each
/// character `average` wide, or as wide as the fallback font draws it: one em, an emoji
/// [`EMOJI_EM`] em ([`estimated_body_advance`]). It wraps row by row as the text does, between
/// whole characters as the reader sees them (grapheme clusters, #568): a CJK or emoji line
/// breaks between any two of them, so the room one leaves at a row's end is lost, and a row
/// holding one keeps an em more for the line-break rules that move a character to the next row
/// (#548). A Latin row fills to `width`, as the old estimate.
pub fn wrap_estimate(line: &str, width: f32, average: f32, max_rows: usize) -> WrapEstimate {
    use unicode_segmentation::UnicodeSegmentation;
    let ellipsis = estimated_body_advance('…', average);
    let limit = |wide: bool| if wide { width - TEXT_BODY } else { width };
    let mut rows = 1;
    let mut used = 0.0;
    let mut wide = false;
    // Where the "…" would go, while on the last row allowed.
    let mut cut = 0;
    for (at, cluster) in line.grapheme_indices(true) {
        let advance = cluster_width(cluster, |c| estimated_body_advance(c, average));
        // Wide when one of its characters is (CJK, an emoji), not because it has several (an
        // accent written apart, NFD).
        let cluster_wide = cluster
            .chars()
            .any(|c| estimated_body_advance(c, average) > average);
        let row_wide = wide || cluster_wide;
        if used > 0.0 && used + advance > limit(row_wide) {
            if rows == max_rows {
                return WrapEstimate {
                    rows: rows + 1,
                    cut: Some(cut),
                };
            }
            rows += 1;
            used = 0.0;
            wide = false;
            if rows == max_rows {
                cut = at;
            }
        }
        used += advance;
        wide = wide || cluster_wide;
        if rows == max_rows && used + ellipsis <= limit(wide) {
            cut = at + cluster.len();
        }
    }
    WrapEstimate { rows, cut: None }
}

/// How wide a character is in caption text: the measured counterpart of [`text_width`] at
/// `TEXT_CAPTION`, in the UI language's font (#539), for cuts that are not from the end of a line
/// (a path cut from its front, #408). Not the `CAPTION_CHAR_WIDTH` average. Looks the font up
/// once, so take it once per line, not per character.
pub fn caption_advance() -> impl Fn(char) -> f32 {
    let [cjk, _] = cjk_faces();
    move |c| regular_advance(cjk, c, TEXT_CAPTION)
}

/// How a run of a [`body_runs`] line is drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Run {
    Plain,
    Strong,
    Mono,
}

/// A line of body text that wraps, made of runs in the body, strong and mono styles: release notes.
pub fn body_runs<'a, M: 'a>(runs: impl IntoIterator<Item = (Run, String)>) -> Element<'a, M> {
    let spans: Vec<iced::widget::text::Span<'a, (), Font>> = runs
        .into_iter()
        .map(|(run, content)| match run {
            Run::Plain => span(content),
            Run::Strong => span(content).font(font_strong()),
            Run::Mono => span(content).font(FONT_MONO).size(TEXT_MONO),
        })
        .collect();
    rich_text(spans)
        .size(TEXT_BODY)
        .line_height(LineHeight::Absolute(Pixels(LINE_BODY)))
        .font(font())
        .color(TEXT)
        .into()
}

/// A caption `line` with the byte `ranges` of it marked (a search's hits): the marked parts in the
/// accent color on its tint. Cut with "…" to `width` like [`fit_caption`]; a mark that runs past
/// the cut is cut with it. One line, like every comment line of the list.
pub fn caption_marked<'a, M: 'a>(
    line: &str,
    ranges: &[std::ops::Range<usize>],
    width: f32,
) -> Element<'a, M> {
    // Measured like `fit_caption`, so Cyrillic or CJK keeps its "…" (#408).
    let cut = measured_cut(line, width, caption_advance());
    let too_long = cut.is_some();
    let end = cut.unwrap_or(line.len());
    let shown = &line[..end];
    let mut spans: Vec<iced::widget::text::Span<'a, (), Font>> = Vec::new();
    let mut at = 0;
    for range in ranges {
        let (start, stop) = (range.start.min(end), range.end.min(end));
        if start >= stop {
            continue;
        }
        if start > at {
            spans.push(span(shown[at..start].to_string()));
        }
        spans.push(
            span(shown[start..stop].to_string())
                .color(ACCENT_TEXT)
                .background(ACCENT_TINT),
        );
        at = stop;
    }
    if at < shown.len() {
        spans.push(span(shown[at..].trim_end().to_string()));
    }
    if too_long {
        spans.push(span("…"));
    }
    rich_text(spans)
        .size(TEXT_CAPTION)
        .line_height(LineHeight::Absolute(Pixels(LINE_CAPTION)))
        .font(font())
        .color(TEXT_SECONDARY)
        .wrapping(Wrapping::None)
        .into()
}

/// A body-size `content` that wraps, with the byte `ranges` of it marked (a search's hits) in the
/// accent color on its tint; the rest in `color`. Like [`caption_marked`], for a list's rows.
pub fn body_marked<'a, M: 'a>(
    content: &str,
    ranges: &[std::ops::Range<usize>],
    color: Color,
) -> Element<'a, M> {
    let mut spans: Vec<iced::widget::text::Span<'a, (), Font>> = Vec::new();
    let mut at = 0;
    for range in ranges {
        let (start, stop) = (range.start.min(content.len()), range.end.min(content.len()));
        if start >= stop || start < at {
            continue;
        }
        if start > at {
            spans.push(span(content[at..start].to_string()));
        }
        spans.push(
            span(content[start..stop].to_string())
                .color(ACCENT_TEXT)
                .background(ACCENT_TINT),
        );
        at = stop;
    }
    if at < content.len() {
        spans.push(span(content[at..].to_string()));
    }
    rich_text(spans)
        .size(TEXT_BODY)
        .line_height(LineHeight::Absolute(Pixels(LINE_BODY)))
        .font(font())
        .color(color)
        .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// #528: a label is measured at least as wide as it draws in every face it can be drawn in,
    /// Regular or strong, Inter or a CJK family: digits draw wider in Noto Sans CJK than in Inter
    /// SemiBold, and Inter SemiBold's space is narrower than Regular's.
    #[test]
    fn a_label_is_measured_as_wide_as_its_widest_face() {
        let parse = |file: &'static [u8]| ttf_parser::Face::parse(file, 0).ok();
        let files: Vec<&'static [u8]> = crate::ui::tokens::cjk_font_files().collect();
        let (jp_regular, jp_bold) = (parse(files[0]), parse(files[1]));
        assert!(jp_regular.is_some() && jp_bold.is_some());
        let cjk = [jp_regular.as_ref(), jp_bold.as_ref()];
        let faces = [inter(), inter_semibold(), cjk[0], cjk[1]];
        for name in ["take11", "1111111", "U U U U U U", "still", "記者会見"] {
            let measured: f32 = name.chars().map(|c| any_style_advance(&cjk, c, 13.0)).sum();
            for face in faces {
                let drawn: f32 = name.chars().map(|c| char_width(face, c, 13.0)).sum();
                assert!(drawn <= measured + 0.001, "{name}: {drawn} > {measured}");
            }
        }
    }

    /// Issue #391: a measured cut is never wider than its room, in Latin, Cyrillic or CJK, and
    /// a line that fits is left whole.
    #[test]
    fn a_measured_cut_stays_within_its_room_in_every_script() {
        for line in [
            "Reordering below reorders the folder",
            "Порядок нижче — для всієї теки",
            "下での並べ替えはフォルダー全体に適用されます",
            "아래에서 순서를 바꾸면 폴더 전체의 순서가 바뀝니다",
        ] {
            assert_eq!(
                fit_body(line, 10_000.0),
                line,
                "a line that fits stays whole"
            );
            for room in [60.0, 120.0, 190.0] {
                let cut = fit_body(line, room);
                assert!(cut.ends_with('…'), "{cut}");
                assert!(
                    text_width(&cut, TEXT_BODY) <= room,
                    "{cut}: {} > {room}",
                    text_width(&cut, TEXT_BODY)
                );
            }
        }
        // CJK takes about an em a character, Latin about half.
        assert!(text_width("下での", TEXT_BODY) > 2.5 * TEXT_BODY);
        assert!(text_width("abc", TEXT_BODY) < 2.0 * TEXT_BODY);
    }

    /// Issue #399: a measured caption cut is never wider than its room either.
    #[test]
    fn a_measured_caption_cut_stays_within_its_room() {
        for line in [
            "Съёмка на набережной, закат",
            "夕方の海岸で撮影した素材",
            "Wide shot at dusk, harbour",
        ] {
            assert_eq!(fit_caption(line, 10_000.0), line);
            for room in [40.0, 90.0] {
                let cut = fit_caption(line, room);
                assert!(cut.ends_with('…'), "{cut}");
                assert!(text_width(&cut, TEXT_CAPTION) <= room, "{cut}");
            }
        }
        assert!(text_width("abc", TEXT_CAPTION) < text_width("abc", TEXT_BODY));
    }

    /// Issue #408: a marked caption line is cut where `fit_caption` cuts it, so Cyrillic or CJK
    /// keeps its "…" within the room.
    #[test]
    fn a_marked_line_is_cut_by_its_measured_width() {
        for line in [
            "Съёмка на набережной: закат и огни",
            "夕方の港の空撮。ロケ地は函館の港",
        ] {
            let end = measured_cut(line, 90.0, caption_advance()).expect("too long for 90 px");
            let shown = format!("{}…", &line[..end]);
            assert!(text_width(&shown, TEXT_CAPTION) <= 90.0, "{shown}");
            assert_eq!(
                fit_caption(line, 90.0),
                format!("{}…", line[..end].trim_end())
            );
        }
    }

    /// #548: a Latin row fills to its width at the caller's average; a CJK row holds whole
    /// characters, one em each, with one em kept for the line-break rules.
    #[test]
    fn a_wrap_estimate_fills_latin_rows_and_keeps_cjk_rows_whole() {
        let room = 46.0 * 7.0;
        assert_eq!(wrap_estimate(&"x".repeat(46), room, 7.0, 9).rows, 1);
        assert_eq!(wrap_estimate(&"x".repeat(47), room, 7.0, 9).rows, 2);
        let per_row = ((room - TEXT_BODY) / TEXT_BODY).floor() as usize;
        assert_eq!(wrap_estimate(&"夜".repeat(per_row), room, 7.0, 9).rows, 1);
        assert_eq!(
            wrap_estimate(&"夜".repeat(per_row + 1), room, 7.0, 9).rows,
            2
        );
        let long = "夜".repeat(per_row * 5);
        let estimate = wrap_estimate(&long, room, 7.0, 3);
        assert_eq!(estimate.rows, 4);
        let kept = long[..estimate.cut.unwrap()].chars().count();
        assert!(kept <= 3 * per_row, "{kept}");
        assert!(kept >= 3 * per_row - 2, "{kept}");
    }

    /// #547: a combining accent draws with no advance in JetBrains Mono, so a name in NFD (as
    /// from a Mac) measures as wide as the same name in NFC, and is not cut where it fits.
    #[test]
    fn a_name_with_combining_accents_measures_as_its_composed_form() {
        let nfc = "Сцена_й_ё_café.mov";
        let nfd = "Сцена_и\u{306}_е\u{308}_cafe\u{301}.mov";
        assert!((mono_width(nfc) - mono_width(nfd)).abs() < 0.01);
        assert_eq!(fit_mono(nfd, mono_width(nfc)), nfd);
    }

    /// #551: a Japanese or Korean name in NFD measures as its composed form: a voiced kana is
    /// one em, not two, and a Hangul syllable of two or three jamo is one em, not three.
    #[test]
    fn a_decomposed_japanese_or_korean_name_measures_as_composed() {
        for (nfc, nfd) in [
            ("がぱ.mov", "か\u{3099}は\u{309A}.mov"),
            (
                "한국.mov",
                "\u{1112}\u{1161}\u{11AB}\u{1100}\u{116E}\u{11A8}.mov",
            ),
            ("가.mov", "\u{1100}\u{1161}.mov"),
        ] {
            assert!((mono_width(nfc) - mono_width(nfd)).abs() < 0.01, "{nfc}");
            assert_eq!(fit_mono(nfd, mono_width(nfc)), nfd, "{nfc}");
        }
    }

    /// #539: in a CJK UI, Latin is measured in the CJK font that draws it (its i, l, t and 1 are
    /// wider than Inter's), for every bundled language; a character the subset lacks (Cyrillic)
    /// falls back to Inter, as it is drawn.
    #[test]
    fn a_cjk_ui_measures_latin_in_its_own_font() {
        let line = "little1111";
        let in_inter: f32 = line
            .chars()
            .map(|c| regular_advance(None, c, TEXT_BODY))
            .sum();
        for file in crate::ui::tokens::cjk_font_files().step_by(2) {
            let face = ttf_parser::Face::parse(file, 0).expect("a CJK Regular face");
            let in_cjk: f32 = line
                .chars()
                .map(|c| regular_advance(Some(&face), c, TEXT_BODY))
                .sum();
            assert!(in_cjk > in_inter * 1.1, "{in_cjk} vs {in_inter}");
            // Fitted to its Inter width, the line no longer fits whole in the CJK font.
            assert_eq!(fit_regular(line, in_inter, TEXT_BODY, None), line);
            assert!(fit_regular(line, in_inter, TEXT_BODY, Some(&face)).ends_with('…'));
            assert_eq!(
                regular_advance(Some(&face), 'Ж', TEXT_BODY),
                regular_advance(None, 'Ж', TEXT_BODY)
            );
        }
        // Caption cuts that are not from the end (a search hit, a path) measure the same way.
        for c in line.chars().chain(['Ж', '漢']) {
            assert_eq!(
                caption_advance()(c),
                regular_advance(cjk_faces()[0], c, TEXT_CAPTION)
            );
        }
    }

    /// #572: emoji in body, caption and label text are measured as wide as the emoji font draws
    /// them, so a cut line keeps its "…" inside its room.
    #[test]
    fn colour_emoji_count_as_wide_as_drawn_in_body_caption_label_and_wrap_estimates() {
        let drawn = |line: &str, size: f32| -> f32 {
            line.chars()
                .map(|c| {
                    if is_colour_emoji(c) {
                        1.245 * size
                    } else {
                        char_width(inter(), c, size)
                    }
                })
                .sum()
        };
        let line = "🎉".repeat(40);
        let body = fit_body(&line, 200.0);
        assert!(body.ends_with('…'));
        assert!(drawn(&body, TEXT_BODY) <= 200.0, "{body}");
        let caption = fit_caption(&line, 200.0);
        assert!(caption.ends_with('…'));
        assert!(drawn(&caption, TEXT_CAPTION) <= 200.0, "{caption}");
        let label = fit_any_style(&line, 120.0, TEXT_BODY);
        assert!(label.ends_with('…'));
        assert!(drawn(&label, TEXT_BODY) <= 120.0, "{label}");
        assert!(text_width("✅", TEXT_BODY) >= EMOJI_EM * TEXT_BODY);
        // A letter Inter lacks still counts one em, and Inter's own letters their advance.
        assert_eq!(text_width("漢", TEXT_BODY), TEXT_BODY);
        assert!(text_width("a", TEXT_BODY) < TEXT_BODY);
        // The marker comment's row estimate counts an emoji as wide too.
        let rows = |line: &str| wrap_estimate(line, 10.0 * TEXT_BODY, 7.0, usize::MAX).rows;
        assert_eq!(rows(&"漢".repeat(8)), 1);
        assert_eq!(rows(&"🎉".repeat(8)), 2);
    }

    /// #573: a decomposed Korean or Japanese name (NFD, from a Mac) measures as its composed
    /// form in body text (in a CJK face never shorter), so it is not cut where it fits.
    #[test]
    fn decomposed_korean_or_japanese_body_text_measures_as_composed() {
        let composed = "한국어 촬영 자료";
        let decomposed = "\u{1112}\u{1161}\u{11AB}\u{1100}\u{116E}\u{11A8}\u{110B}\u{1165} \
                          \u{110E}\u{116A}\u{11AF}\u{110B}\u{1167}\u{11BC} \
                          \u{110C}\u{1161}\u{1105}\u{116D}";
        let kana = ("がっこう", "か\u{3099}っこう");
        let width = |line: &str, cjk: Option<&ttf_parser::Face<'_>>| -> f32 {
            line.chars()
                .map(|c| regular_advance(cjk, c, TEXT_BODY))
                .sum()
        };
        let faces = crate::ui::tokens::cjk_font_files()
            .step_by(2)
            .map(|file| ttf_parser::Face::parse(file, 0).expect("a CJK Regular face"))
            .collect::<Vec<_>>();
        for cjk in std::iter::once(None).chain(faces.iter().map(Some)) {
            for (nfc, nfd) in [(composed, decomposed), kana] {
                let (nfc_width, nfd_width) = (width(nfc, cjk), width(nfd, cjk));
                // Never shorter: the bundled subsets have the composed syllable (a little narrower
                // than an em) but none of its jamo, and the initial jamo counts one em.
                assert!(nfd_width >= nfc_width - 0.01, "{nfc}");
                let syllables = nfc.chars().filter(|c| !c.is_whitespace()).count() as f32;
                assert!(
                    nfd_width - nfc_width <= 0.1 * TEXT_BODY * syllables,
                    "{nfc}"
                );
                if cjk.is_none() {
                    let room = nfc_width + 1.0;
                    assert_eq!(fit_regular(nfd, room, TEXT_BODY, cjk), nfd, "{nfc}");
                }
            }
        }
        // No bundled font has the marks; the fallback for a missing character counts them as nothing.
        assert_eq!(char_width(inter(), '\u{1161}', TEXT_BODY), 0.0);
        assert_eq!(char_width(None, '\u{3099}', TEXT_BODY), 0.0);
        // The wrapped-line estimate of a marker comment, and a strong label, count it the same.
        let rows = |line: &str| wrap_estimate(line, 7.0 * TEXT_BODY, 7.0, usize::MAX).rows;
        assert_eq!(rows(decomposed), rows(composed));
        assert!(
            (any_style_width(decomposed, TEXT_BODY) - any_style_width(composed, TEXT_BODY)).abs()
                < 0.01
        );
    }

    /// #568: a cut line ends in "…" after a whole flag, emoji sequence or accented letter, never
    /// inside one.
    #[test]
    fn a_cut_never_splits_a_flag_or_an_emoji_sequence() {
        use unicode_segmentation::UnicodeSegmentation;
        let lines = [
            "🇺🇸🇩🇪🇫🇷🇯🇵🇺🇸🇩🇪🇫🇷🇯🇵.mp4",
            "👨\u{200D}👩\u{200D}👧👍🏽❤\u{FE0F}👨\u{200D}👩\u{200D}👧👍🏽❤\u{FE0F}",
            "cafe\u{301} cafe\u{301} cafe\u{301} cafe\u{301}",
            "\u{1112}\u{1161}\u{11AB}\u{1100}\u{116E}\u{11A8}\u{1112}\u{1161}\u{11AB}\u{1100}\u{116E}\u{11A8}",
        ];
        for line in lines {
            let boundaries: Vec<usize> = line.grapheme_indices(true).map(|(at, _)| at).collect();
            let whole = |cut: &str| {
                let kept = cut.trim_end_matches('…').trim_end();
                kept.is_empty() || kept.len() == line.len() || boundaries.contains(&kept.len())
            };
            for step in 1..60 {
                let width = step as f32 * 4.0;
                for cut in [
                    fit_mono(line, width),
                    fit_body(line, width),
                    fit_caption(line, width),
                ] {
                    assert!(whole(&cut), "{line:?} at {width}: {cut:?}");
                }
                for max_rows in [1, 2] {
                    let estimate = wrap_estimate(line, width.max(TEXT_BODY * 2.0), 7.0, max_rows);
                    if let Some(cut) = estimate.cut {
                        assert!(cut == 0 || boundaries.contains(&cut), "{line:?}: {cut}");
                    }
                }
            }
        }
    }

    /// #568: an accent written apart (NFD, from a Mac) does not make a Latin row "wide" in the
    /// wrap estimate: it wraps as a line of as many plain letters does (Inter has the accent, so
    /// it counts as an average letter either way).
    #[test]
    fn a_decomposed_latin_line_is_not_a_wide_row() {
        let rows = |line: &str, width: f32| wrap_estimate(line, width, 7.0, usize::MAX).rows;
        let decomposed = "Re\u{301}sume\u{301} cafe\u{301} nai\u{308}ve ".repeat(4);
        let plain = "Rexsumex cafex naixve ".repeat(4);
        assert_eq!(decomposed.chars().count(), plain.chars().count());
        for width in (10..60).map(|step| step as f32 * 7.0) {
            assert_eq!(rows(&decomposed, width), rows(&plain, width), "{width}");
        }
    }

    /// #579: an emoji made of several characters counts as the one emoji it draws, in every
    /// measure; a flag stays its two letters, as Windows draws it; other clusters are the sum of
    /// their characters.
    #[test]
    fn a_joined_emoji_counts_as_one_emoji() {
        let one = mono_width("🎉");
        for joined in [
            "👨\u{200D}👩\u{200D}👧",
            "👍🏽",
            "❤\u{FE0F}",
            "1\u{FE0F}\u{20E3}",
            "👩\u{200D}💻",
            // An emoji drawn as text on its own, with a skin tone, as phones write it.
            "✌🏽",
            "☝🏽",
            "✍🏽",
            "⛹🏽",
            "⛹🏽\u{200D}♀",
        ] {
            assert_eq!(mono_width(joined), one, "{joined:?}");
            let body = text_width("🎉", TEXT_BODY);
            assert_eq!(text_width(joined, TEXT_BODY), body, "{joined:?}");
            let label = any_style_width("🎉", TEXT_BODY);
            assert_eq!(any_style_width(joined, TEXT_BODY), label, "{joined:?}");
        }
        // The probe is an emoji no bundled font has, so it measures as the emoji font draws one.
        assert!(one >= EMOJI_EM * TEXT_MONO);
        let cjk = crate::ui::tokens::cjk_font_files().map(|f| ttf_parser::Face::parse(f, 0).ok());
        let faces: Vec<_> = [inter(), inter_semibold(), mono_face()]
            .into_iter()
            .map(|face| face.cloned())
            .chain(cjk)
            .flatten()
            .collect();
        for face in &faces {
            assert!(face.glyph_index(EMOJI_PROBE).is_none());
        }
        // A flag stays two letters, also with a mark after it; a skin tone after a letter keeps
        // the letter and the swatch.
        assert_eq!(mono_width("🇵🇹"), 2.0 * one);
        assert_eq!(
            mono_width("🇵🇹\u{FE0F}"),
            mono_width("🇵🇹") + mono_width("\u{FE0F}")
        );
        assert_eq!(mono_width("a🏽"), mono_width("a") + one);
        assert_eq!(mono_width("e\u{301}"), mono_width("é"));
        // A name of joined emoji is cut where it really ends: ten families fit ten emoji.
        let families = "👨\u{200D}👩\u{200D}👧".repeat(10);
        assert_eq!(fit_mono(&families, 10.0 * one + 0.5), families);
        let rows = |line: &str| wrap_estimate(line, 10.0 * TEXT_BODY, 7.0, usize::MAX).rows;
        assert_eq!(rows(&"👍🏽".repeat(7)), rows(&"🎉".repeat(7)));
    }

    #[test]
    fn a_colour_emoji_counts_wider_than_one_em_in_mono() {
        let name = "🎉🎉🎉🎉🎉🎉🎉🎉🎉🎉.mp4";
        let emoji = 10.0 * EMOJI_EM * TEXT_MONO;
        assert!(mono_width(name) >= emoji, "{}", mono_width(name));
        // A row as wide as ten one-em emoji and the extension: the name no longer fits whole.
        let row = 10.0 * TEXT_MONO + mono_width(".mp4");
        assert!(
            fit_mono(name, row).ends_with('…'),
            "{}",
            fit_mono(name, row)
        );
        assert_eq!(fit_mono(name, mono_width(name)), name);
        // Emoji outside the pictograph planes, a flag's letters and a skin tone count as wide; a
        // symbol JetBrains Mono draws itself (⚡) stays one mono cell.
        for c in ['✅', '⭐', '☕', '⚽', '\u{1F1FA}', '\u{1F3FD}', '🀄'] {
            assert!(mono_advance(c) >= EMOJI_EM * TEXT_MONO, "{c}");
        }
        assert_eq!(mono_advance('⚡'), MONO_CHAR_WIDTH);
        assert_eq!(mono_advance('a'), MONO_CHAR_WIDTH);
    }

    #[test]
    fn a_mono_line_longer_than_its_room_ends_in_an_ellipsis() {
        assert_eq!(fit_mono("short", 100.0), "short");
        let cut = fit_mono("a very long comment line", 10.0 * MONO_CHAR_WIDTH);
        assert!(cut.ends_with('…'));
        assert!(cut.chars().count() <= 10, "{cut}");
    }
}
