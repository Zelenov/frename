//! Clip markers: moments of a video with a color, a name and a comment, kept in the video's
//! XMP where Premiere Pro shows them on the clip after import (see `metadata::markers_xmp`).
//!
//! Also the one-line text form of a marker that the batch action "Markers ⇄ comment" writes
//! into comments and reads back: `<time>[–<time>] — <name>[ — <comment>]`. The segment lines of
//! a comment's AI block (`0:00–0:14 Street.`) become markers too, in [`AI_MARKER_COLOR`].

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use regex::Regex;

/// How close two markers are to count as the same moment: `F2` opens the marker under the
/// playhead instead of adding one this close to it, and the batch skips a duplicate this close.
pub const MARKER_SNAP_MS: u64 = 500;

/// The color of the AI's markers: those written from a comment's AI block are White, the one
/// Premiere marker color without a hue, so they stand apart from the editor's own.
pub const AI_MARKER_COLOR: MarkerColor = MarkerColor::White;

/// Whether an AI marker may have `color`: white for stories and beats, or the pause colour.
pub(crate) fn is_ai_color(color: MarkerColor) -> bool {
    color == AI_MARKER_COLOR || color == PAUSE_MARKER_COLOR
}

/// The color of the AI's pause markers (#680): a stretch with no speech and nothing new on
/// screen, which can be cut out. Its own color, so pauses stand apart on the timeline from the
/// white stories and beats and from the editor's green.
pub const PAUSE_MARKER_COLOR: MarkerColor = MarkerColor::Cyan;

/// The namespace of the GUIDs of markers frename makes: a marker's `xmpDM:guid` is the UUID v5
/// of its short id in it, so the two always go together.
const MARKER_GUID_NAMESPACE: uuid::Uuid =
    uuid::Uuid::from_u128(0x5c2f_8a61_3d4e_4b0f_9a7c_1e2d_6b8f_0a93);

/// The `xmpDM:guid` of a marker frename makes with the short id `id` (#388).
pub(crate) fn guid_for_id(id: &str) -> String {
    uuid::Uuid::new_v5(&MARKER_GUID_NAMESPACE, id.as_bytes()).to_string()
}

/// One clip marker.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Marker {
    /// Premiere's `xmpDM:guid`. `None` for markers other tools wrote without one: frename shows
    /// those but never changes them, since it could not find them again in the file.
    pub guid: Option<String>,
    /// The marker's id in the clip's description file (`clip.describe.json`): 6 lower-case
    /// Crockford base32 characters, kept in the `frename_id` cue point parameter. A marker read
    /// without one (made in Premiere) gets one when it is read; `None` only for read-only
    /// markers.
    pub id: Option<String>,
    /// Made by an AI run and not changed by the editor since (`frename_by` = `ai`). A white
    /// marker with no `frename_id`, written by an AI run before ids existed, is read as AI too.
    pub ai: bool,
    pub start_ms: u64,
    /// 0 for a point marker.
    pub duration_ms: u64,
    /// One line.
    pub name: String,
    /// Line breaks as `\n`.
    pub comment: String,
    pub color: MarkerColor,
}

impl Marker {
    /// A new point marker at `start_ms` with a fresh short id and the GUID made from it, green
    /// like Premiere's default.
    pub fn new(start_ms: u64) -> Self {
        let id = clipscribe::describe_file::new_id(&HashSet::new());
        Self {
            guid: Some(guid_for_id(&id)),
            id: Some(id),
            ai: false,
            start_ms,
            duration_ms: 0,
            name: String::new(),
            comment: String::new(),
            color: MarkerColor::Green,
        }
    }

    /// Whether frename may change or delete it.
    pub fn is_editable(&self) -> bool {
        self.guid.is_some()
    }

    /// Whether it is a pause an AI run marked and the editor left as it is: an AI marker in
    /// [`PAUSE_MARKER_COLOR`] (the AI's other markers are white). A new run replaces it, and it
    /// has no item in the clip's description file (pauses there have no ids).
    pub fn is_ai_pause(&self) -> bool {
        self.ai && self.color == PAUSE_MARKER_COLOR
    }

    /// Whether it has no name yet and frename may name it: what "Describe all unnamed" sends.
    pub fn is_unnamed(&self) -> bool {
        self.is_editable() && self.name.trim().is_empty()
    }

    pub fn end_ms(&self) -> u64 {
        self.start_ms.saturating_add(self.duration_ms)
    }

    /// Whether `guid` is this marker's GUID.
    pub fn has_guid(&self, guid: &str) -> bool {
        self.guid.as_deref() == Some(guid)
    }
}

/// The name and comment `marker` gets from an AI's `name` and `description` of its moment
/// ("Describe with AI" on a marker). Offered, not forced: a name the editor gave stays, and so
/// does their comment, with the description added on a line of its own; a comment that already
/// holds the description is left as it is, so asking again adds nothing twice.
pub fn marker_text_with_moment(marker: &Marker, name: &str, description: &str) -> (String, String) {
    let description = description.trim();
    let new_name = if marker.name.trim().is_empty() {
        one_line(name)
    } else {
        marker.name.clone()
    };
    let comment = marker.comment.trim_end();
    // Already there as a line of its own, or at the end of the comment once joined into one line
    // (a multi-line description under the editor's note; a marker line in a comment joins its
    // lines); not merely inside a longer line of the editor's.
    let wanted = one_line(description);
    let described = comment.lines().any(|line| one_line(line) == wanted)
        || ends_with_words(&one_line(comment), &wanted);
    let new_comment = if description.is_empty() || described {
        marker.comment.clone()
    } else if comment.trim().is_empty() {
        description.to_string()
    } else {
        format!("{comment}\n{description}")
    };
    (new_name, new_comment)
}

/// Whether `text` ends with `tail` starting at a word: at the start of `text`, or after a space
/// (not in the middle of a longer word).
fn ends_with_words(text: &str, tail: &str) -> bool {
    text.strip_suffix(tail)
        .is_some_and(|rest| rest.is_empty() || rest.ends_with(char::is_whitespace))
}

/// The markers `kept` for a clip after a refused save, with those that came into its file since
/// (`in_file`, as read now): added by another program, or part of a copy that has gone on. One
/// whose GUID is in `known` was shown before, so when `kept` lacks it, the user deleted it.
pub fn with_markers_added_elsewhere(
    kept: &[Marker],
    in_file: &[Marker],
    known: &HashSet<String>,
) -> Vec<Marker> {
    let guid = |m: &Marker| m.guid.as_deref().map(crate::metadata::normalize_guid);
    let mut seen: HashSet<String> = known
        .iter()
        .map(|g| crate::metadata::normalize_guid(g))
        .collect();
    seen.extend(kept.iter().filter_map(guid));
    let new = |m: &&Marker| guid(m).is_some_and(|g| !seen.contains(&g));
    let mut markers = kept.to_vec();
    markers.extend(in_file.iter().filter(new).cloned());
    sort_markers(&mut markers);
    markers
}

/// Whether `a` and `b` are the same markers, their short ids aside: a marker that has none in its
/// file gets a new one at every read, until the file can be written.
pub(crate) fn same_markers_but_ids(a: &[Marker], b: &[Marker]) -> bool {
    let without_ids = |markers: &[Marker]| -> Vec<Marker> {
        let markers = markers.iter().cloned();
        markers.map(|m| Marker { id: None, ..m }).collect()
    };
    without_ids(a) == without_ids(b)
}

/// Sort markers by time, the order every list shows them in.
pub fn sort_markers(markers: &mut [Marker]) {
    markers.sort_by(|a, b| {
        a.start_ms
            .cmp(&b.start_ms)
            .then_with(|| a.duration_ms.cmp(&b.duration_ms))
    });
}

/// Give every editable marker without a short id (made in Premiere, or by frename before ids)
/// a new one, and a marker whose id another marker already has (a copy) a new one too. Returns
/// whether any marker got one: the caller writes them into the file so they stay.
pub(crate) fn give_ids(markers: &mut [Marker]) -> bool {
    use clipscribe::describe_file::{is_short_id, new_id};
    // Every id in the list, so a new one repeats none of them.
    let mut taken: HashSet<String> = markers.iter().filter_map(|m| m.id.clone()).collect();
    let mut seen: HashSet<String> = HashSet::new();
    let mut given = false;
    for marker in markers.iter_mut().filter(|m| m.is_editable()) {
        let keep = marker
            .id
            .as_deref()
            .is_some_and(|id| is_short_id(id) && !seen.contains(id));
        if !keep {
            let id = new_id(&taken);
            taken.insert(id.clone());
            marker.id = Some(id);
            given = true;
        }
        seen.extend(marker.id.clone());
    }
    given
}

/// A marker color as Premiere stores it: a `keywordExtDVAv1_…` cue point parameter holding
/// `{"color":<0xAABBGGRR>}`, or no parameter for the default green.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MarkerColor {
    Green,
    Red,
    Orange,
    Yellow,
    White,
    Blue,
    Cyan,
    Lavender,
    Magenta,
    /// A value frename does not know, kept as it is until the user picks a color.
    Other(u32),
}

impl MarkerColor {
    /// The colors the picker offers, in Premiere's order.
    pub const ALL: [MarkerColor; 9] = [
        MarkerColor::Green,
        MarkerColor::Red,
        MarkerColor::Orange,
        MarkerColor::Yellow,
        MarkerColor::White,
        MarkerColor::Blue,
        MarkerColor::Cyan,
        MarkerColor::Lavender,
        MarkerColor::Magenta,
    ];

    /// The stored value; `None` for green, which Premiere writes as no value at all.
    pub fn value(self) -> Option<u32> {
        match self {
            Self::Green => None,
            Self::Red => Some(4_281_740_498),
            Self::Orange => Some(4_280_578_025),
            Self::Yellow => Some(4_281_049_552),
            Self::White => Some(4_294_967_295),
            Self::Blue => Some(4_294_741_314),
            Self::Cyan => Some(4_292_277_273),
            Self::Lavender => Some(4_289_825_711),
            Self::Magenta => Some(4_294_902_015),
            Self::Other(value) => Some(value),
        }
    }

    /// The color a stored value stands for.
    pub fn from_value(value: Option<u32>) -> Self {
        let Some(value) = value else {
            return Self::Green;
        };
        Self::ALL
            .into_iter()
            .find(|c| c.value() == Some(value))
            .unwrap_or(Self::Other(value))
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Green => "Green",
            Self::Red => "Red",
            Self::Orange => "Orange",
            Self::Yellow => "Yellow",
            Self::White => "White",
            Self::Blue => "Blue",
            Self::Cyan => "Cyan",
            Self::Lavender => "Lavender",
            Self::Magenta => "Magenta",
            Self::Other(_) => "Other",
        }
    }

    /// The picker color called `name`, ignoring case; `None` for any other word.
    pub fn from_name(name: &str) -> Option<Self> {
        let name = name.trim();
        Self::ALL
            .into_iter()
            .find(|c| c.name().eq_ignore_ascii_case(name))
    }
}

// ---------------------------------------------------------------------------
// Times and the one-line text form
// ---------------------------------------------------------------------------

/// `m:ss` below an hour, `h:mm:ss` from an hour, with `.mmm` when the milliseconds are not zero.
pub fn format_marker_time(ms: u64) -> String {
    let total = ms / 1000;
    let (hours, minutes, seconds) = (total / 3600, total / 60 % 60, total % 60);
    let whole = if hours > 0 {
        format!("{hours}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes}:{seconds:02}")
    };
    match ms % 1000 {
        0 => whole,
        millis => format!("{whole}.{millis:03}"),
    }
}

/// The marker as one comment line: `<time>[–<time>][ [color]] — <name>[ — <comment>]`. The
/// color is written only when it is not the default green and is one the picker offers (a
/// color frename does not know has no name). Line breaks of the marker's comment become spaces.
/// A name that would not read back as itself with its comment (it holds a ` — ` or ` -- `, or
/// starts or ends with one) is written in double quotes, a quote in it doubled (#643).
pub fn format_marker_line(marker: &Marker) -> String {
    let mut line = format_marker_time(marker.start_ms);
    if marker.duration_ms > 0 {
        line.push('–');
        line.push_str(&format_marker_time(marker.end_ms()));
    }
    if !matches!(marker.color, MarkerColor::Green | MarkerColor::Other(_)) {
        line.push_str(&format!(" [{}]", marker.color.name().to_lowercase()));
    }
    let comment = marker
        .comment
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let name = marker.name.trim();
    line.push_str(" — ");
    if read_rest(&plain_rest(name, &comment)) == (name.to_string(), comment.clone()) {
        line.push_str(name);
    } else {
        line.push_str(&format!("\"{}\"", name.replace('"', "\"\"")));
    }
    if !comment.is_empty() {
        line.push_str(" — ");
        line.push_str(&comment);
    }
    line.trim_end().to_string()
}

/// The markers as a text list: [`format_marker_line`] for each, in time order, one per line, with
/// a line break after the last. Empty for no markers. [`parse_marker_line`] reads every line back.
pub fn markers_text(markers: &[Marker]) -> String {
    let mut sorted = markers.to_vec();
    sort_markers(&mut sorted);
    sorted
        .iter()
        .map(|marker| format!("{}\n", format_marker_line(marker)))
        .collect()
}

/// `text` with the line breaks of this system: `\r\n` on Windows, `\n` elsewhere.
pub fn native_line_breaks(text: &str) -> String {
    if cfg!(windows) {
        text.replace("\r\n", "\n").replace('\n', "\r\n")
    } else {
        text.to_string()
    }
}

/// Where the video's markers go as text: `clip.markers.txt` next to `clip.mov`.
pub fn markers_text_path(video: &Path) -> PathBuf {
    video.with_extension("markers.txt")
}

/// Write [`markers_text`] of `markers` to `path`: UTF-8 without a byte order mark, with the line
/// breaks of this system. The file is replaced whole, never left cut off.
pub fn write_markers_text(path: &Path, markers: &[Marker]) -> std::io::Result<()> {
    crate::write_atomically(path, native_line_breaks(&markers_text(markers)))
}

/// A comment line that starts with a time: the marker it stands for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MarkerLine {
    pub start_ms: u64,
    pub duration_ms: u64,
    pub name: String,
    pub comment: String,
    /// The `[color]` after the time; green when the line has none.
    pub color: MarkerColor,
}

/// A time is `h:mm:ss`, `m:ss` or `mm:ss` with optional `.mmm`, or the old screenshot form
/// `HH-MM-SS-mmm`.
const TIME: &str = r"\d{2}-\d{2}-\d{2}-\d{3}|(?:\d{1,2}:)?\d{1,2}:\d{2}(?:\.\d{1,3})?";

fn line_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        // A range is two times joined by a dash with no spaces. The time must be followed by a
        // separator, so `12:30 call the client back` is not a marker.
        Regex::new(&format!(
            r"^\s*(?P<start>{TIME})(?:[–-](?P<end>{TIME}))?(?:\s*\[(?P<color>[^\[\]]*)\])?\s*(?:—|–|--|-|:)(?P<rest>.*)$"
        ))
        .expect("marker line regex")
    })
}

fn ai_line_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        // The AI block writes `0:00–0:14 Street.`: white space after the time is enough, since
        // every line of the block below its first is a segment.
        Regex::new(&format!(
            r"^\s*(?P<start>{TIME})(?:[–-](?P<end>{TIME}))?(?:\s*(?:—|–|--|-|:)\s*|\s+)(?P<rest>\S.*)$"
        ))
        .expect("AI line regex")
    })
}

/// Start and duration of the times [`line_re`] or [`ai_line_re`] captured.
fn captured_span(caps: &regex::Captures<'_>) -> Option<(u64, u64)> {
    let start_ms = parse_time(&caps["start"])?;
    let duration_ms = match caps.name("end") {
        Some(end) => parse_time(end.as_str())?.checked_sub(start_ms)?,
        None => 0,
    };
    Some((start_ms, duration_ms))
}

/// Milliseconds of one time as [`line_re`] matches it; `None` when a field is out of range.
pub(crate) fn parse_time(text: &str) -> Option<u64> {
    let fields: Vec<&str> = text.split('-').collect();
    if let [h, m, s, ms] = fields.as_slice() {
        let (h, m, s, ms): (u64, u64, u64, u64) = (
            h.parse().ok()?,
            m.parse().ok()?,
            s.parse().ok()?,
            ms.parse().ok()?,
        );
        return (m < 60 && s < 60).then_some(((h * 60 + m) * 60 + s) * 1000 + ms);
    }
    let (clock, millis) = match text.split_once('.') {
        Some((clock, millis)) => {
            // `.5` is half a second: pad to three digits.
            let padded = format!("{millis:0<3}");
            (clock, padded.parse::<u64>().ok()?)
        }
        None => (text, 0),
    };
    let parts: Vec<u64> = clock
        .split(':')
        .map(str::parse)
        .collect::<Result<_, _>>()
        .ok()?;
    let (h, m, s) = match parts.as_slice() {
        [m, s] => (0, *m, *s),
        [h, m, s] if *m < 60 => (*h, *m, *s),
        _ => return None,
    };
    (s < 60).then_some(((h * 60 + m) * 60 + s) * 1000 + millis)
}

/// The separators between a marker line's name and its comment.
const NAME_SEPARATORS: [&str; 2] = [" — ", " -- "];

/// Split the rest of a marker line (after the time and color) at the first separator: the
/// name before it, the comment after it.
fn split_plain(rest: &str) -> (&str, &str) {
    if let Some(comment) = rest.strip_prefix("— ").or_else(|| rest.strip_prefix("-- ")) {
        return ("", comment);
    }
    NAME_SEPARATORS
        .iter()
        .filter_map(|sep| rest.find(sep).map(|at| (at, sep.len())))
        .min()
        .map_or((rest, ""), |(at, len)| (&rest[..at], &rest[at + len..]))
}

/// The rest of a marker line with `name` and `comment` written plainly: `name — comment`.
fn plain_rest(name: &str, comment: &str) -> String {
    if comment.is_empty() {
        name.to_string()
    } else {
        format!("{name} — {comment}")
    }
}

/// The name and comment in the rest of a marker line (after the time and color). A name in
/// double quotes is read whole, without them, only when written plainly it would not read
/// back as itself (it holds a separator, or starts or ends with one); any other line splits at
/// its first separator, as it always did. [`format_marker_line`] quotes a name exactly when
/// this would not give it back plainly, so every line it writes reads back as written (#643).
fn read_rest(rest: &str) -> (String, String) {
    let rest = rest.trim();
    if let Some((name, comment)) = quoted_name(rest) {
        let read = (name.trim().to_string(), comment.trim().to_string());
        // Shorter than `rest`: the quotes are gone, so this ends.
        if read_rest(&plain_rest(&read.0, &read.1)) != read {
            return read;
        }
    }
    let (name, comment) = split_plain(rest);
    (name.trim().to_string(), comment.trim().to_string())
}

/// A name in double quotes at the start of `rest` (a quote in it doubled), as
/// [`format_marker_line`] writes it, and what follows it: only when the closing quote ends the
/// line or comes right before a separator.
fn quoted_name(rest: &str) -> Option<(String, &str)> {
    let body = rest.strip_prefix('"')?;
    let mut name = String::new();
    let mut chars = body.char_indices().peekable();
    while let Some((at, c)) = chars.next() {
        if c != '"' {
            name.push(c);
            continue;
        }
        if chars.peek().is_some_and(|(_, next)| *next == '"') {
            chars.next();
            name.push('"');
            continue;
        }
        let after = &body[at + 1..];
        if after.trim().is_empty() {
            return Some((name, ""));
        }
        return NAME_SEPARATORS
            .iter()
            .find_map(|sep| after.strip_prefix(sep))
            .map(|comment| (name, comment));
    }
    None
}

/// Read a comment line written by [`format_marker_line`] or by hand (`03:24 — shaky`).
/// `None` for a line that does not start with a time and a separator.
///
/// The rest of the line is split on the first ` — ` or ` -- `: the name before it, the comment
/// after it. A plain ` - ` does not split, since names often contain one. A name in double
/// quotes (as [`format_marker_line`] writes one that holds a separator) is read whole.
pub fn parse_marker_line(line: &str) -> Option<MarkerLine> {
    let caps = line_re().captures(line)?;
    let (start_ms, duration_ms) = captured_span(&caps)?;
    // A bracket after the time is a color; a word that is none makes the line no marker.
    let color = match caps.name("color") {
        Some(word) => MarkerColor::from_name(word.as_str())?,
        None => MarkerColor::Green,
    };
    let (name, comment) = read_rest(&caps["rest"]);
    Some(MarkerLine {
        start_ms,
        duration_ms,
        name,
        comment,
        color,
    })
}

/// Read a story or beat line of a comment's AI block (`0:00–0:14 Street.` or `0:04 Gate.`, as
/// [`crate::ai::block::format_block`] writes them): the whole text is the name. `None` for a line
/// that does not start with a time, such as the block's `AI: ` summary line.
pub fn parse_ai_line(line: &str) -> Option<MarkerLine> {
    let caps = ai_line_re().captures(line)?;
    let (start_ms, duration_ms) = captured_span(&caps)?;
    Some(MarkerLine {
        start_ms,
        duration_ms,
        name: caps["rest"].trim().to_string(),
        comment: String::new(),
        color: MarkerColor::Green,
    })
}

/// The segments of the comment's AI block, as markers would hold them.
fn ai_segments(comment: &str) -> Vec<MarkerLine> {
    crate::ai::block::ai_block(comment)
        .map(|block| block.lines().filter_map(parse_ai_line).collect())
        .unwrap_or_default()
}

/// `existing` with its AI markers (those an AI run made that the editor has not changed since,
/// see [`Marker::ai`]) replaced by `new_ai`, as a new AI run writes them. Every other marker
/// stays: the editor's, or AI ones the editor changed. Also returns the GUIDs of the AI markers
/// it dropped, which a write of the list deletes from the file.
pub fn replace_ai_markers(
    existing: &[Marker],
    new_ai: Vec<Marker>,
) -> (Vec<Marker>, std::collections::HashSet<String>) {
    let (old_ai, kept): (Vec<&Marker>, Vec<&Marker>) =
        existing.iter().partition(|m| m.ai && m.is_editable());
    let dropped = old_ai.iter().filter_map(|m| m.guid.clone()).collect();
    let mut markers: Vec<Marker> = kept.into_iter().cloned().collect();
    markers.extend(new_ai);
    sort_markers(&mut markers);
    (markers, dropped)
}

/// A new AI marker for one moment of an AI description, in [`AI_MARKER_COLOR`].
pub fn ai_marker(segment: &MarkerLine) -> Marker {
    let mut marker = Marker::new(segment.start_ms);
    marker.duration_ms = segment.duration_ms;
    marker.name = segment.name.clone();
    marker.comment = segment.comment.clone();
    marker.color = AI_MARKER_COLOR;
    marker.ai = true;
    marker
}

/// Markers kept in a comment (see [`crate::MarkerStorage::Comment`]): `comment` without the
/// lines that are markers, and those markers. The editor's timecoded lines are the editor's
/// markers; the segment lines of the AI block are markers in [`AI_MARKER_COLOR`], and the block
/// keeps its summary. [`markers_into_comment`] puts them back.
pub fn markers_from_comment(comment: &str) -> (String, Vec<Marker>) {
    let moved = comment_to_markers(comment, &[], None);
    let mut markers = moved.added;
    sort_markers(&mut markers);
    let text = moved.comment;
    let Some(block) = crate::ai::block::ai_block_range(&text) else {
        return (text, markers);
    };
    // The block's segment lines are the AI markers now: the block keeps the rest.
    let kept: Vec<&str> = text[block.clone()]
        .lines()
        .filter(|line| parse_ai_line(line).is_none())
        .collect();
    let text = format!(
        "{}{}{}",
        &text[..block.start],
        kept.join("\n"),
        &text[block.end..]
    );
    (text, markers)
}

/// Give markers read from a comment the ids they had before: a line holds none, so
/// [`markers_from_comment`] gives each a new one, and the undo steps, which find a marker by its
/// GUID, would no longer know it (#745). `known` are the clip's markers as it was left. A marker
/// on the moment of one of them is that one. The markers that also have its name and are the
/// AI's or the editor's like it come first, so another line on the moment cannot take its ids.
pub fn keep_marker_ids(read: &mut [Marker], known: &[Marker]) {
    let mut left: Vec<&Marker> = known.iter().filter(|m| m.guid.is_some()).collect();
    let mut unmatched: Vec<&mut Marker> = read.iter_mut().collect();
    for exact in [true, false] {
        unmatched.retain_mut(|marker| {
            let was = left.iter().position(|m| {
                same_moment(
                    m.start_ms,
                    m.duration_ms,
                    marker.start_ms,
                    marker.duration_ms,
                ) && (!exact || (m.name.trim() == marker.name && m.ai == marker.ai))
            });
            let Some(was) = was.map(|at| left.remove(at)) else {
                return true;
            };
            marker.guid = was.guid.clone();
            marker.id = was.id.clone();
            false
        });
    }
}

/// A segment line of the AI block for `marker`: `0:00–0:14 Street.`
fn format_ai_line(marker: &Marker) -> String {
    let mut line = format_marker_time(marker.start_ms);
    if marker.duration_ms > 0 {
        line.push('–');
        line.push_str(&format_marker_time(marker.end_ms()));
    }
    format!("{line} {}", marker.name.trim())
}

/// `comment` (as [`markers_from_comment`] left it) with `markers` written back as lines: the
/// editor's at the end of the editor's text, in time order; the AI's (see [`Marker::ai`], in
/// [`AI_MARKER_COLOR`], or a pause in [`PAUSE_MARKER_COLOR`]) as the AI block's segment lines,
/// under its summary; a comment has no colors, so a pause reads back white. An editor's white
/// marker (one the editor renamed, moved or made) is an editor's line, so it reads back as the
/// editor's and a new AI run keeps it (#676). Without a block, the AI's markers are plain lines
/// too.
pub fn markers_into_comment(comment: &str, markers: &[Marker]) -> String {
    let mut sorted = markers.to_vec();
    sort_markers(&mut sorted);
    let block = crate::ai::block::ai_block_range(comment);
    let (ai, mine): (Vec<&Marker>, Vec<&Marker>) = sorted
        .iter()
        .partition(|m| m.ai && is_ai_color(m.color) && block.is_some());
    let (editor, block_text, after) = match &block {
        Some(range) => (
            &comment[..range.start],
            &comment[range.clone()],
            &comment[range.end..],
        ),
        None => (comment, "", ""),
    };
    let mut result = editor.trim_end().to_string();
    for marker in &mine {
        if !result.is_empty() {
            result.push('\n');
        }
        result.push_str(&format_marker_line(marker));
    }
    if block.is_none() {
        return result;
    }
    // The summary line first, the segments under it, then whatever else the block holds.
    let mut lines = block_text.lines();
    let mut block_out: Vec<String> = lines.next().map(str::to_string).into_iter().collect();
    block_out.extend(ai.iter().map(|m| format_ai_line(m)));
    block_out.extend(lines.map(str::to_string));
    if !result.is_empty() {
        result.push_str("\n\n");
    }
    result.push_str(&block_out.join("\n"));
    result.push_str(after);
    result
}

/// The marker lines of `markers`, sorted, for comparing one set of markers with another.
fn sorted_marker_lines(markers: &[Marker]) -> Vec<String> {
    let mut lines: Vec<String> = markers.iter().map(format_marker_line).collect();
    lines.sort();
    lines
}

/// `comment` holds exactly `markers`, each as it is: none was merged into another or lost a part
/// the line format cannot hold. Only then may the markers leave the video, since after that the
/// comment is all there is.
///
/// An AI pause ([`Marker::is_ai_pause`]) in the comment's AI block is a line with no colour and
/// reads back white (#680), so it is compared as white there.
pub fn comment_holds_markers(comment: &str, markers: &[Marker]) -> bool {
    let in_block = crate::ai::block::ai_block_range(comment).is_some();
    let wanted: Vec<Marker> = markers
        .iter()
        .cloned()
        .map(|mut m| {
            if in_block && m.is_ai_pause() {
                m.color = AI_MARKER_COLOR;
            }
            m
        })
        .collect();
    sorted_marker_lines(&wanted) == sorted_marker_lines(&markers_from_comment(comment).1)
}

/// The `saved` comment has exactly the markers of the `written` one, both as read back from a
/// comment (so what the line format cannot hold counts on neither side). This tells whether a write of
/// the markers took: a saved comment that lacks a marker lost it, and one that still has a marker the
/// written one lacks kept a deleted one, so the write did not reach the file. A line typed into
/// the comment box is in the written comment too, so it is on both sides.
pub fn comment_kept_markers(written: &str, saved: &str) -> bool {
    sorted_marker_lines(&markers_from_comment(written).1)
        == sorted_marker_lines(&markers_from_comment(saved).1)
}

/// What "comment → markers" does to one file: the markers to add and the comment left over.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommentToMarkers {
    /// New markers, not yet in `existing`.
    pub added: Vec<Marker>,
    /// Markers of `existing` that a line renamed or recolored: the same moment (start and
    /// length), so the marker keeps its GUID and Premiere sees no new one.
    pub updated: Vec<Marker>,
    /// The comment without the lines that became markers.
    pub comment: String,
    /// Lines that became markers, duplicates of existing markers included.
    pub lines_moved: usize,
    /// Lines left in the comment because their time is past the end of the clip.
    pub past_end: usize,
    /// Segment lines of the AI block that are markers now, already existing ones included.
    /// They stay in the comment: the block is where the AI's text lives.
    pub ai_lines: usize,
}

/// Turn the timecoded lines of `comment` into markers. A line for a moment that already has a
/// marker (same start within [`SAME_MOMENT_MS`] and same length) adds nothing, leaves the
/// comment, and updates that marker's name, comment and color in place when they differ (the
/// first line for a moment sets them, further lines join the text; a marker without a GUID
/// cannot be changed, so a line that says something else stays). A line whose name an existing
/// marker has within [`MARKER_SNAP_MS`] is that marker too. With the clip length known, a line
/// past its end stays in the comment.
///
/// The segment lines of the comment's AI block become markers in [`AI_MARKER_COLOR`], points
/// and ranges alike, and stay in the comment: the block is the AI's text, and a new AI run
/// replaces it.
pub fn comment_to_markers(
    comment: &str,
    existing: &[Marker],
    clip_duration_ms: Option<u64>,
) -> CommentToMarkers {
    let block = crate::ai::block::ai_block_range(comment);
    let mut added: Vec<Marker> = Vec::new();
    // The existing markers some line was about, as the lines leave them.
    let mut touched: Vec<Marker> = Vec::new();
    let mut kept: Vec<&str> = Vec::new();
    let mut lines_moved: usize = 0;
    let mut past_end = 0;
    let mut ai_lines = 0;
    let mut offset = 0;
    for raw in comment.split_inclusive('\n') {
        let in_block = block.as_ref().is_some_and(|b| b.contains(&offset));
        offset += raw.len();
        let line = raw.trim_end_matches(['\n', '\r']);
        let parsed = if in_block {
            kept.push(line);
            parse_ai_line(line)
        } else {
            parse_marker_line(line)
        };
        let Some(parsed) = parsed else {
            if !in_block {
                kept.push(line);
            }
            continue;
        };
        if clip_duration_ms.is_some_and(|clip| parsed.start_ms > clip) {
            if !in_block {
                past_end += 1;
                kept.push(line);
            }
            continue;
        }
        if in_block {
            ai_lines += 1;
        } else {
            lines_moved += 1;
        }
        // Another line for a moment already given: its text joins the marker's, so a line is
        // never dropped without a trace. An AI segment only ever adds its marker once: it meets
        // only a marker an earlier segment line added (`ai`), never an editor's white line on the
        // same moment, which is white too (#676), so this is not [`is_at`], which goes by color.
        let pending = added.iter_mut().find(|m| {
            if in_block {
                m.ai && same_moment(
                    m.start_ms,
                    m.duration_ms,
                    parsed.start_ms,
                    parsed.duration_ms,
                )
            } else {
                is_at(m, &parsed, false)
            }
        });
        if let Some(pending) = pending {
            if !in_block {
                join_text(pending, &parsed);
            }
            continue;
        }
        // A marker the line can change is preferred (the first one if several): one without a
        // GUID is read-only.
        let found = existing
            .iter()
            .filter(|m| is_at(m, &parsed, in_block))
            .min_by_key(|m| m.guid.is_none());
        if let Some(found) = found {
            if !in_block {
                match found.guid.as_ref() {
                    // It cannot be renamed: a line saying something else stays in the comment.
                    None if !has_text(found, &parsed) => {
                        lines_moved = lines_moved.saturating_sub(1);
                        kept.push(line);
                    }
                    None => {}
                    Some(guid) => {
                        match touched.iter_mut().find(|m| m.guid.as_ref() == Some(guid)) {
                            // Later lines for the moment join what the first one set.
                            Some(marker) => join_text(marker, &parsed),
                            // The first line for a moment sets the marker. What the line cannot
                            // say stays: a color frename has no word for, a comment it has none of.
                            None => {
                                let mut marker = found.clone();
                                if !has_text(found, &parsed) {
                                    marker.name = parsed.name.clone();
                                    if !parsed.comment.is_empty() {
                                        marker.comment = parsed.comment.clone();
                                    }
                                }
                                let unnamed_color = matches!(found.color, MarkerColor::Other(_))
                                    && parsed.color == MarkerColor::Green;
                                if !unnamed_color {
                                    marker.color = parsed.color;
                                }
                                touched.push(marker);
                            }
                        }
                    }
                }
            }
            continue;
        }
        // The same name close by (a range cut short, a nudged start) is the same marker: as
        // before, the line is consumed and adds nothing.
        let same_name_close_by = existing.iter().chain(added.iter()).any(|m| {
            m.name.trim() == parsed.name && m.start_ms.abs_diff(parsed.start_ms) <= MARKER_SNAP_MS
        });
        if same_name_close_by {
            continue;
        }
        let mut marker = Marker::new(parsed.start_ms);
        marker.duration_ms = parsed.duration_ms;
        marker.name = parsed.name;
        marker.comment = parsed.comment;
        marker.color = if in_block {
            AI_MARKER_COLOR
        } else {
            parsed.color
        };
        marker.ai = in_block;
        added.push(marker);
    }
    // Only the markers a line really changed are updates.
    // A line of the editor's changed them: they are the editor's now, not the AI's (#388).
    let updated = touched
        .into_iter()
        .filter(|marker| existing.iter().all(|m| m != marker))
        .map(|mut marker| {
            marker.ai = false;
            marker
        })
        .collect();
    CommentToMarkers {
        added,
        updated,
        comment: kept.join("\n").trim().to_string(),
        lines_moved,
        past_end,
        ai_lines,
    }
}

/// "Markers → comment": `comment` with a line per marker appended in time order, leaving out
/// lines already in it and the markers its AI block holds as segments. The lines go above the
/// AI block, into the editor's text, so a new AI run does not replace them. Returns the new
/// comment and how many lines were added.
pub fn markers_to_comment(comment: &str, markers: &[Marker]) -> (String, usize) {
    let mut sorted = markers.to_vec();
    sort_markers(&mut sorted);
    let present: Vec<&str> = comment.lines().map(str::trim).collect();
    let segments = ai_segments(comment);
    let new_lines: Vec<String> = sorted
        .iter()
        .filter(|m| {
            !segments.iter().any(|s| {
                s.start_ms == m.start_ms
                    && s.duration_ms == m.duration_ms
                    && s.name == m.name.trim()
            })
        })
        .map(format_marker_line)
        .filter(|line| !present.contains(&line.as_str()))
        .fold(Vec::new(), |mut lines, line| {
            if !lines.contains(&line) {
                lines.push(line);
            }
            lines
        });
    if new_lines.is_empty() {
        return (comment.to_string(), 0);
    }
    let added = new_lines.len();
    let (editor, block) = match crate::ai::block::ai_block_range(comment) {
        Some(range) => comment.split_at(range.start),
        None => (comment, ""),
    };
    let mut result = editor.trim_end().to_string();
    for line in new_lines {
        if !result.is_empty() {
            result.push('\n');
        }
        result.push_str(&line);
    }
    if !block.is_empty() {
        result.push_str("\n\n");
        result.push_str(block);
    }
    (result, added)
}

/// Whether the marker `m` is the one a line is about, told by color (white is the AI's): the
/// AI's segments only meet white markers, the editor's lines the others, and the moment is the
/// same.
fn is_at(m: &Marker, line: &MarkerLine, in_block: bool) -> bool {
    (m.color == AI_MARKER_COLOR) == in_block
        && same_moment(m.start_ms, m.duration_ms, line.start_ms, line.duration_ms)
}

/// The text of a line added to a marker's own (see [`merge_text`]).
fn join_text(marker: &mut Marker, line: &MarkerLine) {
    marker.name = merge_text(&marker.name, &line.name);
    marker.comment = merge_text(&marker.comment, &line.comment);
}

/// `text` on one line, its runs of whitespace (line breaks too) one space each: how a marker's
/// text reads back from a comment line.
fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Whether the marker already says what the line says. A line holds a comment on one line,
/// its words separated by single spaces (see [`format_marker_line`]), so the marker's comment
/// (which may break lines, or carry the `\r\n` of Premiere) is compared the same way.
fn has_text(marker: &Marker, line: &MarkerLine) -> bool {
    one_line(&marker.name) == one_line(&line.name)
        && one_line(&marker.comment) == one_line(&line.comment)
}

/// How far apart two starts may be and still be one moment: about a frame. Much less than
/// [`MARKER_SNAP_MS`], so two cues a few tenths of a second apart stay two markers.
const SAME_MOMENT_MS: u64 = 40;

/// Whether two markers (or a marker and a line) are on one moment: starts within
/// [`SAME_MOMENT_MS`] and the same length. A range and a point at one start are two moments.
fn same_moment(a_start_ms: u64, a_duration_ms: u64, b_start_ms: u64, b_duration_ms: u64) -> bool {
    a_start_ms.abs_diff(b_start_ms) <= SAME_MOMENT_MS && a_duration_ms == b_duration_ms
}

/// The markers of a clip with the ones on the same moment (same start within
/// [`SAME_MOMENT_MS`], same length) merged into one, and how many were merged away. The first
/// keeps its GUID and color. A marker without a GUID is read-only (it cannot be saved), so it
/// never merges, and markers of the AI and of the editor never merge, nor white ones with others
/// (see [`Marker::ai`], [`AI_MARKER_COLOR`]). Names: when one holds the other the longer stays,
/// otherwise both are kept as `name — other name`; comments are joined the same way, so nothing
/// is lost silently.
pub fn merge_duplicate_markers(markers: &[Marker]) -> (Vec<Marker>, usize) {
    let mut merged: Vec<Marker> = Vec::new();
    let mut count = 0;
    for marker in markers {
        let same = merged.iter_mut().find(|m| {
            m.guid.is_some()
                && marker.guid.is_some()
                && same_moment(m.start_ms, m.duration_ms, marker.start_ms, marker.duration_ms)
                // White markers and markers of other colors never merge: the comment keeps the
                // AI's segments (white) apart from the editor's lines.
                && (m.color == AI_MARKER_COLOR) == (marker.color == AI_MARKER_COLOR)
                // An editor's white marker never merges into the AI's: a new AI run would drop
                // it, and the editor's text with it (#669).
                && m.ai == marker.ai
        });
        match same {
            Some(kept) => {
                kept.name = merge_text(&kept.name, &marker.name);
                kept.comment = merge_text(&kept.comment, &marker.comment);
                count += 1;
            }
            None => merged.push(marker.clone()),
        }
    }
    (merged, count)
}

/// Two texts of one marker as one: the longer when it holds the other, else both as
/// `a — b`. That joiner also separates a line's name from its comment, so after one round
/// through the comment the second text reads back as the marker's comment, and stays so.
fn merge_text(a: &str, b: &str) -> String {
    let (a, b) = (a.trim(), b.trim());
    if b.is_empty() || a.contains(b) {
        a.to_string()
    } else if a.is_empty() || b.contains(a) {
        b.to_string()
    } else {
        format!("{a} — {b}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// #798: a marker that came into the file after a refused save is shown with the kept ones; one
    /// the user deleted is not.
    #[test]
    fn markers_added_elsewhere_join_the_kept_ones() {
        let (kept, added, deleted) = (Marker::new(5_000), Marker::new(1_000), Marker::new(9_000));
        let known: HashSet<String> = deleted.guid.iter().cloned().collect();
        let mut added_as_premiere_writes = added.clone();
        added_as_premiere_writes.guid = added.guid.map(|g| format!("xmp:id:{g}"));
        let in_file = [
            added_as_premiere_writes.clone(),
            kept.clone(),
            deleted.clone(),
        ];

        let shown = with_markers_added_elsewhere(std::slice::from_ref(&kept), &in_file, &known);

        assert_eq!(shown, [added_as_premiere_writes, kept]);
    }

    fn span_marker(
        start_ms: u64,
        duration_ms: u64,
        name: &str,
        comment: &str,
        color: MarkerColor,
    ) -> Marker {
        let mut marker = Marker::new(start_ms);
        marker.duration_ms = duration_ms;
        marker.name = name.to_string();
        marker.comment = comment.to_string();
        marker.color = color;
        marker
    }

    /// #643: a name that holds a separator, starts with one or with a quote comes back as it
    /// was typed, comment and all, through the comment and back.
    #[test]
    fn a_name_with_a_separator_or_quotes_comes_back_whole() {
        for name in [
            "Take 3 -- nice light",
            "Take 3 — nice light",
            "— opening",
            "-- opening",
            "\"Quote\" said",
            "\"Quoted\"",
            "\"a -- b\"",
            "\"— x\"",
            "\"-- x\"",
            "\"x —\"",
            "a\" — b",
            "x —",
            "x --",
            "—",
            "plain",
        ] {
            for comment in [
                "",
                "the comment — with -- separators",
                "use this one\"",
                "tight\" — check focus",
            ] {
                let mut marker = Marker::new(5_000);
                marker.name = name.into();
                marker.comment = comment.into();
                let text = markers_into_comment("My note", std::slice::from_ref(&marker));
                let (rest, back) = markers_from_comment(&text);
                assert_eq!(rest, "My note", "{text}");
                assert_eq!(back.len(), 1, "{text}");
                assert_eq!(back[0].name, name, "{text}");
                assert_eq!(back[0].comment, comment, "{text}");
            }
        }
    }

    /// #643: every name and comment made of words, spaces, dashes and quotes (up to three
    /// pieces each) comes back exactly as written.
    #[test]
    fn every_short_name_and_comment_comes_back_as_written() {
        let pieces = ["a", " ", "—", "-", "\"", "--"];
        let mut texts = vec![String::new()];
        for _ in 0..3 {
            let longer: Vec<String> = texts
                .iter()
                .flat_map(|t| pieces.iter().map(move |p| format!("{t}{p}")))
                .collect();
            texts.extend(longer);
        }
        texts.sort();
        texts.dedup();
        // What the line keeps: names trimmed, comments with single spaces.
        let kept: Vec<String> = texts
            .iter()
            .map(|t| t.split_whitespace().collect::<Vec<_>>().join(" "))
            .collect();
        for name in &kept {
            for comment in &kept {
                let mut marker = Marker::new(5_000);
                marker.name = name.clone();
                marker.comment = comment.clone();
                let line = format_marker_line(&marker);
                let read = parse_marker_line(&line).expect("a marker line");
                assert_eq!(
                    (read.name.as_str(), read.comment.as_str()),
                    (name.as_str(), comment.as_str()),
                    "{line}"
                );
            }
        }
    }

    /// #643: the line written for a name that needs quotes, a quote in it doubled.
    #[test]
    fn a_name_with_a_separator_is_written_in_quotes() {
        let mut marker = Marker::new(5_000);
        marker.name = "Take 3 -- nice light".into();
        assert_eq!(
            format_marker_line(&marker),
            "0:05 — \"Take 3 -- nice light\""
        );
        marker.name = "a\" — b".into();
        marker.comment = "c".into();
        assert_eq!(format_marker_line(&marker), "0:05 — \"a\"\" — b\" — c");
        marker.name = "plain".into();
        assert_eq!(format_marker_line(&marker), "0:05 — plain — c");
    }

    /// #643: lines typed by hand whose name needs no quotes read as before (quotes stay part of
    /// the name, the first separator splits); a quoted name holding a separator is read whole.
    #[test]
    fn hand_written_lines_with_quotes_read_as_before() {
        let line = parse_marker_line("0:05 — \"Quote\" said — later").expect("a marker line");
        assert_eq!(
            (line.name.as_str(), line.comment.as_str()),
            ("\"Quote\" said", "later")
        );
        let line = parse_marker_line("0:05 — Take 3 -- nice light").expect("a marker line");
        assert_eq!(
            (line.name.as_str(), line.comment.as_str()),
            ("Take 3", "nice light")
        );
        let line = parse_marker_line("0:05 — \"Unclosed").expect("a marker line");
        assert_eq!(line.name, "\"Unclosed");
        // A name in quotes that needs none keeps them, as it always did.
        let line = parse_marker_line("0:12 — \"We're live\" — host").expect("a marker line");
        assert_eq!(
            (line.name.as_str(), line.comment.as_str()),
            ("\"We're live\"", "host")
        );
        let line = parse_marker_line("0:05 — \"Intro\"").expect("a marker line");
        assert_eq!(line.name, "\"Intro\"");
    }

    #[test]
    fn no_markers_make_no_text() {
        assert_eq!(markers_text(&[]), "");
    }

    #[test]
    fn markers_text_has_one_line_each_in_time_order() {
        let text = markers_text(&[
            span_marker(
                41_000,
                6_000,
                "Lion crossing",
                "walks left to right",
                MarkerColor::Red,
            ),
            span_marker(12_500, 0, "Lion", "", MarkerColor::Green),
        ]);
        assert_eq!(
            text,
            "0:12.500 — Lion\n0:41–0:47 [red] — Lion crossing — walks left to right\n"
        );
    }

    #[test]
    fn the_text_reads_back_as_the_same_markers() {
        let markers = [
            span_marker(0, 0, "Start", "", MarkerColor::Green),
            span_marker(41_000, 0, "Lion", "", MarkerColor::Green),
            span_marker(
                41_000,
                6_000,
                "Lion crossing",
                "walks left to right",
                MarkerColor::Red,
            ),
            span_marker(
                3_725_250,
                1_500,
                "Late",
                "after the hour",
                MarkerColor::Blue,
            ),
        ];
        let text = markers_text(&markers);
        let read: Vec<MarkerLine> = text.lines().filter_map(parse_marker_line).collect();
        assert_eq!(read.len(), markers.len(), "{text}");
        for (line, marker) in read.iter().zip(&markers) {
            assert_eq!(line.start_ms, marker.start_ms);
            assert_eq!(line.duration_ms, marker.duration_ms);
            assert_eq!(line.name, marker.name);
            assert_eq!(line.comment, marker.comment);
            assert_eq!(line.color, marker.color);
        }
    }

    #[test]
    fn a_comment_with_line_breaks_stays_on_its_marker_line() {
        let text = markers_text(&[span_marker(
            1_000,
            0,
            "A",
            "one\ntwo\r\nthree",
            MarkerColor::Green,
        )]);
        assert_eq!(text, "0:01 — A — one two three\n");
    }

    #[test]
    fn the_text_goes_next_to_the_video_as_clip_markers_txt() {
        assert_eq!(
            markers_text_path(Path::new("/footage/clip.mov")),
            Path::new("/footage/clip.markers.txt")
        );
    }

    #[test]
    fn the_file_is_utf8_without_a_byte_order_mark() {
        let dir = crate::test_support::fresh_dir("markers-text-file");
        let path = dir.join("clip.markers.txt");
        write_markers_text(
            &path,
            &[span_marker(1_000, 0, "Лев", "", MarkerColor::Green)],
        )
        .expect("write");
        let bytes = std::fs::read(&path).expect("read");
        assert!(!bytes.starts_with(&[0xEF, 0xBB, 0xBF]));
        let expected = native_line_breaks("0:01 — Лев\n");
        assert_eq!(String::from_utf8(bytes).expect("utf-8"), expected);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_marker_is_unnamed_when_it_is_editable_and_its_name_is_blank() {
        let mut marker = Marker::new(1_000);
        assert!(marker.is_unnamed());
        marker.name = "  ".to_string();
        assert!(marker.is_unnamed());
        marker.comment = "A comment is not a name".to_string();
        assert!(marker.is_unnamed());
        marker.name = "Lion".to_string();
        assert!(!marker.is_unnamed());
        let mut read_only = Marker::new(2_000);
        read_only.guid = None;
        assert!(!read_only.is_unnamed(), "frename may not name it");
    }

    fn named(name: &str, comment: &str) -> Marker {
        let mut marker = Marker::new(1_000);
        marker.name = name.to_string();
        marker.comment = comment.to_string();
        marker
    }

    #[test]
    fn a_moment_names_an_unnamed_marker_and_describes_it() {
        let text = marker_text_with_moment(&named("", ""), " Lion\nat dusk ", " A lion walks. ");
        assert_eq!(
            text,
            ("Lion at dusk".to_string(), "A lion walks.".to_string())
        );
    }

    #[test]
    fn a_moment_keeps_the_editors_name_and_comment() {
        let text = marker_text_with_moment(&named("Mine", "My note"), "Lion", "A lion walks.");
        assert_eq!(
            text,
            ("Mine".to_string(), "My note\nA lion walks.".to_string())
        );
        let blank = marker_text_with_moment(&named("  ", "  "), "Lion", "A lion walks.");
        assert_eq!(blank, ("Lion".to_string(), "A lion walks.".to_string()));
    }

    #[test]
    fn asking_again_adds_the_same_description_once() {
        let once = named("Lion", "My note\nA lion walks.");
        let again = marker_text_with_moment(&once, "Lion", "A lion walks.");
        assert_eq!(again, (once.name.clone(), once.comment.clone()));
        // A comment line joins the description's lines: still the same description.
        let joined = named("Lion", "A lion walks. It stops.");
        let again = marker_text_with_moment(&joined, "Lion", "A lion walks.\nIt stops.");
        assert_eq!(again, (joined.name.clone(), joined.comment.clone()));
        // A multi-line description under the editor's note, as written and as reloaded from a
        // comment line, which joins it.
        let twice = "A lion walks.\nIt stops.";
        for comment in [
            "Note\nA lion walks.\nIt stops.",
            "Note A lion walks. It stops.",
        ] {
            let noted = named("Lion", comment);
            let again = marker_text_with_moment(&noted, "Lion", twice);
            assert_eq!(again.1, comment, "added once");
        }
        // Inside a longer line of the editor's: not the description, so it is added.
        let inside = named("Lion", "Note: A lion walks. Keep it.");
        let added = marker_text_with_moment(&inside, "Lion", "A lion walks.");
        assert_eq!(added.1, "Note: A lion walks. Keep it.\nA lion walks.");
        // The end of a longer word is not the description either.
        let word = named("Lion", "Note: it stops.");
        let added = marker_text_with_moment(&word, "Lion", "tops.");
        assert_eq!(added.1, "Note: it stops.\ntops.");
        let empty = marker_text_with_moment(&named("", "note"), "", "  ");
        assert_eq!(empty, (String::new(), "note".to_string()));
    }

    fn line(start_ms: u64, duration_ms: u64, name: &str, comment: &str) -> MarkerLine {
        MarkerLine {
            start_ms,
            duration_ms,
            name: name.to_string(),
            comment: comment.to_string(),
            color: MarkerColor::Green,
        }
    }

    fn marker(start_ms: u64, duration_ms: u64, name: &str, comment: &str) -> Marker {
        let mut m = Marker::new(start_ms);
        m.duration_ms = duration_ms;
        m.name = name.to_string();
        m.comment = comment.to_string();
        m
    }

    #[test]
    fn plain_markers_are_held_exactly_and_kept() {
        let markers = [
            marker(1_000, 0, "Lion", ""),
            marker(5_000, 3_000, "Run", ""),
        ];
        let comment = markers_into_comment("A note", &markers);
        assert!(comment_holds_markers(&comment, &markers));
        assert!(comment_kept_markers(&comment, &comment));
        assert!(
            !comment_kept_markers(&comment, "A note"),
            "the save lost them"
        );
        // A line the saved comment has more is not what was written.
        let more = format!("{comment}\n0:41 — Typed");
        assert!(!comment_kept_markers(&comment, &more));
        // A marker comment with a line break goes through as well.
        let markers = [marker(65_000, 0, "Lion", "two\nlines")];
        let comment = markers_into_comment("", &markers);
        assert!(comment_holds_markers(&comment, &markers));
        assert!(comment_kept_markers(&comment, &comment));
    }

    /// Issue #278: a write that only deleted markers did not take when the saved comment still
    /// holds the deleted lines.
    #[test]
    fn a_saved_comment_that_still_holds_deleted_markers_is_not_a_write_that_took() {
        let both = [
            marker(1_000, 0, "Lion", ""),
            marker(5_000, 3_000, "Run", ""),
        ];
        let before = markers_into_comment("A note", &both);
        let after_delete = markers_into_comment("A note", &both[..1]);
        assert!(!comment_kept_markers(&after_delete, &before));
        let none = markers_into_comment("A note", &[]);
        assert!(!comment_kept_markers(&none, &before));
        assert!(comment_kept_markers(&none, &none));
    }

    /// A name with a separator in it, or one first, which the line format split before (#643):
    /// written in quotes, it is kept and held exactly, so the markers need not stay in the video.
    #[test]
    fn markers_with_a_separator_in_their_name_are_held_exactly() {
        let cases = [
            vec![marker(65_000, 0, "intro -- take 2", "")],
            vec![marker(65_000, 0, "— dash first", "")],
        ];
        for markers in cases {
            let comment = markers_into_comment("", &markers);
            assert!(comment_kept_markers(&comment, &comment), "{markers:?}");
            assert!(comment_holds_markers(&comment, &markers), "{markers:?}");
        }
    }

    #[test]
    fn markers_merged_or_cut_by_the_comment_are_not_held_exactly() {
        // Two unnamed points close by read back as one.
        let close = [marker(1_000, 0, "", ""), marker(1_300, 0, "", "")];
        // Two markers at one time read back as one.
        let mut red = marker(1_000, 0, "B", "");
        red.color = MarkerColor::Red;
        let same_time = [marker(1_000, 0, "A", ""), red];
        // An AI marker's line in the AI block has no room for its comment.
        let mut ai = marker(2_000, 0, "Street", "keep this note");
        ai.color = AI_MARKER_COLOR;
        ai.ai = true;
        let ai_block = "AI: Two lions.";
        for (comment, markers) in [
            ("", close.to_vec()),
            ("", same_time.to_vec()),
            (ai_block, vec![ai]),
        ] {
            let comment = markers_into_comment(comment, &markers);
            assert!(!comment_holds_markers(&comment, &markers), "{markers:?}");
        }
    }

    #[test]
    fn times_are_short_below_an_hour_and_show_milliseconds_only_when_there_are_some() {
        assert_eq!(format_marker_time(0), "0:00");
        assert_eq!(format_marker_time(204_000), "3:24");
        assert_eq!(format_marker_time(204_250), "3:24.250");
        assert_eq!(format_marker_time(3_600_000), "1:00:00");
        assert_eq!(format_marker_time(36_061_005), "10:01:01.005");
    }

    #[test]
    fn every_accepted_time_form_parses() {
        assert_eq!(
            parse_marker_line("03:24 — x"),
            Some(line(204_000, 0, "x", ""))
        );
        assert_eq!(
            parse_marker_line("3:24 — x"),
            Some(line(204_000, 0, "x", ""))
        );
        assert_eq!(
            parse_marker_line("1:02:03 — x"),
            Some(line(3_723_000, 0, "x", ""))
        );
        assert_eq!(
            parse_marker_line("0:01.5 - x"),
            Some(line(1_500, 0, "x", ""))
        );
        assert_eq!(
            parse_marker_line("0:01.250: x"),
            Some(line(1_250, 0, "x", ""))
        );
        assert_eq!(
            parse_marker_line("  0:05 – x"),
            Some(line(5_000, 0, "x", ""))
        );
        assert_eq!(
            parse_marker_line("00-00-02-440: old screenshot"),
            Some(line(2_440, 0, "old screenshot", ""))
        );
    }

    #[test]
    fn a_time_needs_a_separator_after_it() {
        assert_eq!(parse_marker_line("12:30 call the client back"), None);
        assert_eq!(parse_marker_line("no time here"), None);
        assert_eq!(parse_marker_line("see 0:12 — later"), None);
        assert_eq!(parse_marker_line("0:75 — bad seconds"), None);
    }

    #[test]
    fn an_unspaced_dash_makes_a_range_and_a_spaced_one_a_separator() {
        assert_eq!(
            parse_marker_line("0:41-0:47 — Lion"),
            Some(line(41_000, 6_000, "Lion", ""))
        );
        assert_eq!(
            parse_marker_line("0:41–0:47 — Lion"),
            Some(line(41_000, 6_000, "Lion", ""))
        );
        assert_eq!(
            parse_marker_line("0:41 - 0:47 is the best part"),
            Some(line(41_000, 0, "0:47 is the best part", ""))
        );
    }

    #[test]
    fn name_and_comment_split_on_the_first_long_dash_or_double_hyphen() {
        assert_eq!(
            parse_marker_line("3:24 — shaky - fix — stabilize — later"),
            Some(line(204_000, 0, "shaky - fix", "stabilize — later"))
        );
        assert_eq!(
            parse_marker_line("3:24 - Take 3 -- nice light"),
            Some(line(204_000, 0, "Take 3", "nice light"))
        );
        assert_eq!(
            parse_marker_line("3:24 — — only a comment"),
            Some(line(204_000, 0, "", "only a comment"))
        );
    }

    #[test]
    fn a_marker_line_reads_back_as_the_same_marker() {
        for m in [
            marker(204_000, 0, "Take 3", ""),
            marker(41_000, 6_000, "Lion", "roars twice"),
            marker(3_723_456, 1_000, "", "no name"),
            marker(1_500, 0, "", ""),
        ] {
            let parsed = parse_marker_line(&format_marker_line(&m)).expect("parses");
            assert_eq!(
                parsed,
                line(m.start_ms, m.duration_ms, &m.name, &m.comment),
                "{}",
                format_marker_line(&m)
            );
        }
        let multi = marker(0, 0, "Name", "line one\nline two");
        assert_eq!(
            format_marker_line(&multi),
            "0:00 — Name — line one line two"
        );
    }

    #[test]
    fn comment_lines_become_markers_and_leave_the_comment() {
        let comment = "Good take.\n0:12 — Take 3 — nice light\n12:30 call back\n0:41-0:47 — Lion";
        let result = comment_to_markers(comment, &[], None);
        assert_eq!(result.comment, "Good take.\n12:30 call back");
        assert_eq!(result.lines_moved, 2);
        let got: Vec<_> = result
            .added
            .iter()
            .map(|m| {
                (
                    m.start_ms,
                    m.duration_ms,
                    m.name.as_str(),
                    m.comment.as_str(),
                )
            })
            .collect();
        assert_eq!(
            got,
            [
                (12_000, 0, "Take 3", "nice light"),
                (41_000, 6_000, "Lion", "")
            ]
        );
        assert!(result.added.iter().all(|m| m.guid.is_some()));
    }

    #[test]
    fn a_line_past_the_end_of_the_clip_stays_and_an_unknown_length_accepts_all() {
        let comment = "0:01 — in\n9:00 — out";
        let known = comment_to_markers(comment, &[], Some(60_000));
        assert_eq!(known.added.len(), 1);
        assert_eq!(known.past_end, 1);
        assert_eq!(known.comment, "9:00 — out");
        assert_eq!(comment_to_markers(comment, &[], None).added.len(), 2);
    }

    #[test]
    fn an_existing_marker_is_not_added_twice_but_its_line_goes() {
        let existing = [marker(12_300, 0, "Take 3", "")];
        let result = comment_to_markers("0:12 — Take 3", &existing, None);
        assert!(result.added.is_empty());
        assert_eq!(result.lines_moved, 1);
        assert_eq!(result.comment, "");
    }

    #[test]
    fn markers_to_comment_appends_in_time_order_and_reruns_add_nothing() {
        let markers = [
            marker(41_000, 6_000, "Lion", ""),
            marker(12_000, 0, "Take 3", "a\nb"),
        ];
        let (comment, added) = markers_to_comment("Good take.", &markers);
        assert_eq!(comment, "Good take.\n0:12 — Take 3 — a b\n0:41–0:47 — Lion");
        assert_eq!(added, 2);
        assert_eq!(markers_to_comment(&comment, &markers), (comment.clone(), 0));
    }

    #[test]
    fn markers_to_comment_to_markers_round_trips_and_is_stable() {
        let markers = [
            marker(41_000, 6_000, "Lion", "one line"),
            marker(12_500, 0, "Take", ""),
        ];
        let (comment, _) = markers_to_comment("", &markers);
        let back = comment_to_markers(&comment, &[], None);
        assert_eq!(back.comment, "");
        let mut got: Vec<_> = back
            .added
            .iter()
            .map(|m| (m.start_ms, m.duration_ms, m.name.clone(), m.comment.clone()))
            .collect();
        got.sort();
        assert_eq!(
            got,
            [
                (12_500, 0, "Take".to_string(), String::new()),
                (41_000, 6_000, "Lion".to_string(), "one line".to_string())
            ]
        );
        // Comment → markers → comment gives the same lines back.
        let (again, _) = markers_to_comment("", &back.added);
        assert_eq!(again, comment);
    }

    #[test]
    fn every_color_survives_markers_to_comment_to_markers() {
        let markers: Vec<Marker> = MarkerColor::ALL
            .into_iter()
            .enumerate()
            .map(|(i, color)| {
                let mut m = marker(1_000 * (i as u64 + 1), 0, "Take", "");
                m.color = color;
                m
            })
            .collect();
        let (comment, _) = markers_to_comment("", &markers);
        assert!(comment.contains("0:02 [red] — Take"), "{comment}");
        assert!(
            comment.contains("0:01 — Take"),
            "green has no tag: {comment}"
        );
        let back = comment_to_markers(&comment, &[], None);
        let mut colors: Vec<_> = back.added.iter().map(|m| (m.start_ms, m.color)).collect();
        colors.sort_by_key(|c| c.0);
        let want: Vec<_> = markers.iter().map(|m| (m.start_ms, m.color)).collect();
        assert_eq!(colors, want);
        let (again, _) = markers_to_comment("", &back.added);
        assert_eq!(again, comment, "a second run changes nothing");
    }

    #[test]
    fn a_color_tag_reads_in_any_case_and_after_a_range() {
        let mut want = line(41_000, 6_000, "Lion", "roars");
        want.color = MarkerColor::Lavender;
        assert_eq!(
            parse_marker_line("0:41-0:47 [LaVender] — Lion — roars"),
            Some(want)
        );
    }

    #[test]
    fn old_and_hand_written_lines_have_the_default_color() {
        assert_eq!(
            parse_marker_line("03:24 — shaky").map(|l| l.color),
            Some(MarkerColor::Green)
        );
    }

    #[test]
    fn a_bracketed_word_in_the_name_is_not_a_color() {
        let mut m = marker(3_000, 0, "[B-roll] shot", "");
        assert_eq!(format_marker_line(&m), "0:03 — [B-roll] shot");
        assert_eq!(
            parse_marker_line("0:03 — [B-roll] shot"),
            Some(line(3_000, 0, "[B-roll] shot", ""))
        );
        // A name that is spelled like a color keeps it, and the color stays separate.
        m.name = "[red] shot".to_string();
        m.color = MarkerColor::Blue;
        let parsed = parse_marker_line(&format_marker_line(&m)).expect("parses");
        assert_eq!(
            (parsed.name.as_str(), parsed.color),
            ("[red] shot", MarkerColor::Blue)
        );
        // An unknown word before the separator makes the line no marker.
        assert_eq!(parse_marker_line("0:03 [B-roll] — shot"), None);
    }

    const AI_COMMENT: &str = "Mine\n0:02 — Take 3\n\nAI: A walk.\n0:00–0:14 Street, handheld.\n0:14–0:41 Market — spices.\n1:02 A dog barks.";

    fn spans(markers: &[Marker]) -> Vec<(u64, u64, &str, MarkerColor)> {
        markers
            .iter()
            .map(|m| (m.start_ms, m.duration_ms, m.name.as_str(), m.color))
            .collect()
    }

    #[test]
    fn ai_segment_lines_read_as_points_and_ranges() {
        assert_eq!(
            parse_ai_line("0:00–0:14 Street, handheld."),
            Some(line(0, 14_000, "Street, handheld.", ""))
        );
        assert_eq!(
            parse_ai_line("1:00:02-1:00:05 Late — still one name"),
            Some(line(3_602_000, 3_000, "Late — still one name", ""))
        );
        assert_eq!(
            parse_ai_line("1:02 A dog barks."),
            Some(line(62_000, 0, "A dog barks.", ""))
        );
        assert_eq!(parse_ai_line("0:05 — x"), Some(line(5_000, 0, "x", "")));
        assert_eq!(parse_ai_line("AI: A walk."), None);
        assert_eq!(parse_ai_line("— Claude Haiku 4.5, 2026-09-26 —"), None);
        assert_eq!(parse_ai_line("0:14–0:05 backwards"), None);
    }

    #[test]
    fn ai_segments_become_white_markers_and_stay_in_the_comment() {
        let result = comment_to_markers(AI_COMMENT, &[], None);
        assert_eq!(
            spans(&result.added),
            [
                (2_000, 0, "Take 3", MarkerColor::Green),
                (0, 14_000, "Street, handheld.", AI_MARKER_COLOR),
                (14_000, 27_000, "Market — spices.", AI_MARKER_COLOR),
                (62_000, 0, "A dog barks.", AI_MARKER_COLOR),
            ]
        );
        assert_eq!((result.lines_moved, result.ai_lines), (1, 3));
        // The editor's line leaves; the AI block stays as it was.
        assert_eq!(
            result.comment,
            "Mine\n\nAI: A walk.\n0:00–0:14 Street, handheld.\n0:14–0:41 Market — spices.\n1:02 A dog barks."
        );
        let again = comment_to_markers(&result.comment, &result.added, None);
        assert!(again.added.is_empty());
        assert_eq!(again.comment, result.comment);
    }

    #[test]
    fn ai_segments_past_the_end_of_the_clip_are_left_out() {
        let result = comment_to_markers(AI_COMMENT, &[], Some(30_000));
        assert_eq!(result.ai_lines, 2);
        assert!(result.comment.ends_with("1:02 A dog barks."));
    }

    #[test]
    fn markers_to_comment_skips_the_ai_blocks_segments_and_writes_above_it() {
        let block = "AI: A walk.\n0:00–0:14 Street.";
        let comment = format!("Mine\n\n{block}");
        let from_block = comment_to_markers(&comment, &[], None).added;
        let mut markers = from_block.clone();
        markers.push(marker(20_000, 5_000, "Lion", ""));
        let (result, added) = markers_to_comment(&comment, &markers);
        assert_eq!(added, 1);
        assert_eq!(result, format!("Mine\n0:20–0:25 — Lion\n\n{block}"));
        assert_eq!(crate::ai::block::ai_block(&result), Some(block));
        // A renamed AI marker is the editor's text now: it gets a line.
        let mut renamed = from_block;
        renamed[0].name = "Street at night".to_string();
        let (result, added) = markers_to_comment(&comment, &renamed);
        assert_eq!(added, 1);
        assert_eq!(
            result,
            format!("Mine\n0:00–0:14 [white] — Street at night\n\n{block}")
        );
    }

    #[test]
    fn a_new_ai_run_replaces_only_the_markers_the_editor_left_as_the_ai_made_them() {
        let mut old_ai = marker(0, 3_000, "Old moment", "");
        old_ai.color = AI_MARKER_COLOR;
        old_ai.ai = true;
        // An AI marker the editor recolored is theirs now.
        let mut recolored = marker(5_000, 2_000, "Kept by the editor", "");
        recolored.color = MarkerColor::Red;
        // White, but the editor's: it is not the AI's.
        let mut white = marker(7_000, 0, "White and mine", "");
        white.color = AI_MARKER_COLOR;
        let mine = marker(1_000, 0, "Mine", "");
        let segments = [line(0, 4_000, "New moment", "")];
        let new_ai: Vec<Marker> = segments.iter().map(ai_marker).collect();
        let (markers, dropped) =
            replace_ai_markers(&[old_ai.clone(), recolored, mine, white], new_ai);
        assert_eq!(
            spans(&markers),
            [
                (0, 4_000, "New moment", AI_MARKER_COLOR),
                (1_000, 0, "Mine", MarkerColor::Green),
                (5_000, 2_000, "Kept by the editor", MarkerColor::Red),
                (7_000, 0, "White and mine", AI_MARKER_COLOR),
            ]
        );
        assert!(markers[0].ai && markers[0].id.is_some());
        assert_eq!(dropped, [old_ai.guid.unwrap()].into_iter().collect());
    }

    /// A comment line that renames an AI marker makes it the editor's (#388).
    #[test]
    fn a_comment_line_that_changes_an_ai_marker_makes_it_the_editors() {
        let mut ai = marker(5_000, 0, "Gate", "");
        ai.ai = true;
        let moved = comment_to_markers("0:05 — The main gate", &[ai.clone()], None);
        assert_eq!(moved.updated.len(), 1);
        assert_eq!(moved.updated[0].name, "The main gate");
        assert!(!moved.updated[0].ai);
    }

    /// #745: read back from the comment they were written into, with or without an AI block,
    /// markers get their ids back, each its own. One a line typed since renamed keeps them too; a
    /// line for another moment is a new marker.
    #[test]
    fn markers_read_back_from_a_comment_keep_their_ids() {
        let ai = |start, duration, name, color| {
            let mut marker = marker(start, duration, name, "");
            (marker.ai, marker.color) = (true, color);
            marker
        };
        let known = [
            marker(1_000, 0, "", ""),
            marker(20_000, 3_000, "Range", "with a comment"),
            marker(30_000, 0, "Mine", ""),
            ai(40_000, 2_000, "Pause", PAUSE_MARKER_COLOR),
            // Without a block, the two lines for 0:30 would join into one marker.
            ai(30_000, 0, "Street", AI_MARKER_COLOR),
        ];
        let block = "AI: A walk.\n— Claude Haiku 4.5, 2026-09-26 —";
        for (text, known) in [("", &known[..4]), (block, &known[..])] {
            let comment = markers_into_comment(text, known);
            let comment = format!("0:01 — Lion\n0:50 — New\n{comment}");
            let (_, mut read) = markers_from_comment(&comment);
            keep_marker_ids(&mut read, known);
            for was in known {
                let ids = |m: &Marker| (m.guid.clone(), m.id.clone());
                let found = read.iter().filter(|m| ids(m) == ids(was));
                let found: Vec<_> = found.map(|m| m.start_ms).collect();
                assert_eq!(found, [was.start_ms], "{:?} in {comment}", was.name);
            }
            assert!(read.iter().any(|m| m.name == "Lion"), "{comment}");
            let new = read.iter().find(|m| m.start_ms == 50_000).expect("new");
            assert!(new.guid.is_some() && known.iter().all(|m| m.guid != new.guid));
        }
    }

    /// #745 (review): on one moment, a new line read first does not take the ids of the marker
    /// the next line is; the AI's and the editor's of one name each keep their own.
    #[test]
    fn a_marker_read_back_does_not_take_the_ids_of_another_on_its_moment() {
        let ai = |start, name| {
            let mut marker = marker(start, 5_000, name, "");
            (marker.ai, marker.color) = (true, AI_MARKER_COLOR);
            marker
        };
        let mine = marker(30_000, 5_000, "Mine", "");
        let mut read = [ai(29_980, "Street"), mine.clone()];
        let new = Marker::new(0).guid;
        read[0].guid = new.clone();
        read[1].guid = Marker::new(0).guid;
        keep_marker_ids(&mut read, std::slice::from_ref(&mine));
        assert_eq!(read[1].guid, mine.guid);
        assert_eq!(read[0].guid, new, "a new marker");

        let known = [ai(30_000, "Mine"), mine];
        let mut read = [known[1].clone(), known[0].clone()];
        for marker in &mut read {
            marker.guid = Marker::new(0).guid;
        }
        keep_marker_ids(&mut read, &known);
        assert_eq!(read[0].guid, known[1].guid, "the editor's");
        assert_eq!(read[1].guid, known[0].guid, "the AI's");
    }

    #[test]
    fn a_new_marker_has_a_short_id_and_the_guid_made_from_it() {
        let marker = Marker::new(0);
        let id = marker.id.clone().expect("an id");
        assert!(clipscribe::describe_file::is_short_id(&id), "{id}");
        assert_eq!(marker.guid, Some(guid_for_id(&id)));
        assert!(uuid::Uuid::parse_str(&guid_for_id(&id)).is_ok());
        assert!(!marker.ai);
    }

    #[test]
    fn markers_without_an_id_or_with_a_copied_one_get_a_new_one() {
        let mut premiere = marker(0, 0, "From Premiere", "");
        premiere.id = None;
        let first = marker(1_000, 0, "First", "");
        let mut copy = marker(2_000, 0, "Copy", "");
        copy.id = first.id.clone();
        let mut read_only = marker(3_000, 0, "Read-only", "");
        read_only.guid = None;
        read_only.id = None;
        let mut markers = vec![premiere, first.clone(), copy, read_only];
        assert!(give_ids(&mut markers));
        let ids: Vec<Option<String>> = markers.iter().map(|m| m.id.clone()).collect();
        assert!(ids[0]
            .as_deref()
            .is_some_and(clipscribe::describe_file::is_short_id));
        assert_eq!(ids[1], first.id, "the first keeps its id");
        assert!(ids[2].is_some() && ids[2] != first.id && ids[2] != ids[0]);
        assert_eq!(ids[3], None, "a read-only marker cannot keep one");
        assert!(!give_ids(&mut markers), "nothing more to give");
    }

    #[test]
    fn markers_kept_in_a_comment_come_out_and_go_back() {
        let (text, markers) = markers_from_comment(AI_COMMENT);
        assert_eq!(text, "Mine\n\nAI: A walk.");
        assert_eq!(
            spans(&markers),
            [
                (0, 14_000, "Street, handheld.", AI_MARKER_COLOR),
                (2_000, 0, "Take 3", MarkerColor::Green),
                (14_000, 27_000, "Market — spices.", AI_MARKER_COLOR),
                (62_000, 0, "A dog barks.", AI_MARKER_COLOR),
            ]
        );
        let back = markers_into_comment(&text, &markers);
        assert_eq!(
            back,
            "Mine\n0:02 — Take 3\n\nAI: A walk.\n0:00–0:14 Street, handheld.\n0:14–0:41 Market — spices.\n1:02 A dog barks."
        );
        // Stable: out and back again gives the same comment.
        let (text, markers) = markers_from_comment(&back);
        assert_eq!(markers_into_comment(&text, &markers), back);
    }

    #[test]
    fn an_editors_white_marker_on_a_described_clip_stays_the_editors() {
        // #676: a renamed AI marker is the editor's from then on, even while still white.
        let (text, mut markers) = markers_from_comment(AI_COMMENT);
        let street = markers
            .iter_mut()
            .find(|m| m.start_ms == 0)
            .expect("the AI's street marker");
        street.name = "Street, my take".to_string();
        street.ai = false;
        let mut own = marker(30_000, 0, "Mine too", "");
        own.color = AI_MARKER_COLOR;
        markers.push(own);

        // Saved into the comment, then the clip is opened again.
        let saved = markers_into_comment(&text, &markers);
        assert_eq!(
            saved,
            "Mine\n0:00–0:14 [white] — Street, my take\n0:02 — Take 3\n0:30 [white] — Mine too\n\nAI: A walk.\n0:14–0:41 Market — spices.\n1:02 A dog barks."
        );
        let (text_back, back) = markers_from_comment(&saved);
        assert_eq!(text_back, text);
        let editors: Vec<&str> = back
            .iter()
            .filter(|m| !m.ai)
            .map(|m| m.name.as_str())
            .collect();
        assert_eq!(editors, ["Street, my take", "Take 3", "Mine too"]);

        // A new AI run replaces only the AI's markers: the editor's white ones stay, also next
        // to a new segment on the very moment of the renamed one.
        let new_ai = |start_ms: u64, duration_ms: u64, name: &str| {
            let mut m = marker(start_ms, duration_ms, name, "");
            m.color = AI_MARKER_COLOR;
            m.ai = true;
            m
        };
        let (after, _) = replace_ai_markers(
            &back,
            vec![new_ai(0, 14_000, "Street again"), new_ai(5_000, 0, "New")],
        );
        let names: Vec<&str> = after.iter().map(|m| m.name.as_str()).collect();
        assert_eq!(
            names,
            [
                "Street, my take",
                "Street again",
                "Take 3",
                "New",
                "Mine too"
            ]
        );
        // Saved and opened again, both markers of that moment come back, each as whose it is.
        let saved_after = markers_into_comment(&text_back, &after);
        assert!(comment_holds_markers(&saved_after, &after), "{saved_after}");
        let (_, reopened) = markers_from_comment(&saved_after);
        let whose: Vec<(&str, bool)> = reopened
            .iter()
            .filter(|m| m.start_ms == 0)
            .map(|m| (m.name.as_str(), m.ai))
            .collect();
        assert_eq!(whose, [("Street, my take", false), ("Street again", true)]);
        // Stable: out and back again gives the same comment.
        assert_eq!(markers_into_comment(&text_back, &back), saved);
    }

    /// #680: markers moved into the comment of a described clip: an AI pause is a line of the
    /// AI block (it reads back as a white AI marker, which the next run replaces), and the
    /// comment counts as holding it, so the markers may leave the video.
    #[test]
    fn an_ai_pause_moved_into_the_comment_is_held_as_an_ai_line() {
        let mut pause = marker(8_000, 3_500, "Pause", "");
        pause.color = PAUSE_MARKER_COLOR;
        pause.ai = true;
        let mut beat = marker(2_000, 0, "Lion", "");
        beat.color = AI_MARKER_COLOR;
        beat.ai = true;
        let markers = [beat, pause];
        let comment = markers_into_comment("AI: Two lions.", &markers);
        assert_eq!(comment, "AI: Two lions.\n0:02 Lion\n0:08–0:11.500 Pause");
        assert!(comment_holds_markers(&comment, &markers), "{comment}");
        let (_, back) = markers_from_comment(&comment);
        assert!(
            back.iter().all(|m| m.ai && m.color == AI_MARKER_COLOR),
            "{back:?}"
        );
        // Without an AI block the pause is a plain line in its colour, held as it is.
        let plain = markers_into_comment("", &markers[1..]);
        assert_eq!(plain, "0:08–0:11.500 [cyan] — Pause");
        assert!(comment_holds_markers(&plain, &markers[1..]));
    }

    #[test]
    fn an_editors_white_marker_with_a_comment_is_held_exactly_on_a_described_clip() {
        let mut mine = marker(2_000, 0, "Street", "keep this note");
        mine.color = AI_MARKER_COLOR;
        let comment = markers_into_comment("AI: Two lions.", std::slice::from_ref(&mine));
        assert!(comment_holds_markers(&comment, &[mine]), "{comment}");
    }

    #[test]
    fn a_comment_without_markers_or_a_block_is_left_as_it_is() {
        assert_eq!(
            markers_from_comment("Just text"),
            ("Just text".to_string(), vec![])
        );
        assert_eq!(markers_into_comment("Just text", &[]), "Just text");
        let mut lion = marker(41_000, 6_000, "Lion", "roars");
        lion.color = MarkerColor::Red;
        assert_eq!(
            markers_into_comment("", &[lion]),
            "0:41–0:47 [red] — Lion — roars"
        );
    }

    #[test]
    fn colors_round_trip_through_their_stored_value() {
        for color in MarkerColor::ALL {
            assert_eq!(MarkerColor::from_value(color.value()), color);
        }
        assert_eq!(MarkerColor::from_value(Some(7)), MarkerColor::Other(7));
        assert_eq!(MarkerColor::Green.value(), None);
    }

    // Issue #145: one marker per moment, however often the markers pass through the comment.

    #[test]
    fn a_line_for_a_moment_that_has_a_marker_renames_it_in_place() {
        let existing = [marker(63_558, 0, "Субтитр: нет субтитра", "")];
        let guid = existing[0].guid.clone();
        let result = comment_to_markers("1:03.558 — нет субтитра", &existing, None);
        assert!(result.added.is_empty());
        assert_eq!(result.comment, "");
        assert_eq!(result.updated.len(), 1);
        assert_eq!(result.updated[0].name, "нет субтитра");
        assert_eq!(result.updated[0].guid, guid, "the GUID stays");
    }

    #[test]
    fn a_line_that_matches_its_marker_changes_nothing() {
        let existing = [marker(63_558, 0, "Lion", "")];
        let result = comment_to_markers("1:03.558 — Lion", &existing, None);
        assert!(result.added.is_empty() && result.updated.is_empty());
        assert_eq!(result.lines_moved, 1);
    }

    #[test]
    fn a_range_and_a_point_at_one_start_are_two_markers() {
        let existing = [marker(10_000, 0, "Point", "")];
        let result = comment_to_markers("0:10–0:14 — Range", &existing, None);
        assert_eq!(result.added.len(), 1);
        assert!(result.updated.is_empty());
    }

    #[test]
    fn a_renamed_marker_adds_its_line_and_the_next_comment_to_markers_keeps_one_marker() {
        let (comment, _) = markers_to_comment("Note", &[marker(63_558, 0, "Lion", "")]);
        let renamed = [marker(63_558, 0, "Lion roars", "")];
        let (both, added) = markers_to_comment(&comment, &renamed);
        assert_eq!(added, 1, "the user's own lines are never rewritten");
        assert_eq!(both, "Note\n1:03.558 — Lion\n1:03.558 — Lion roars");
        // One moment, one marker: the longer name holds the shorter, nothing is lost.
        let back = comment_to_markers(&both, &[], None);
        assert_eq!(back.added.len(), 1);
        assert_eq!(back.added[0].name, "Lion roars");
        assert_eq!(back.comment, "Note");
    }

    #[test]
    fn a_second_line_for_a_moment_is_never_dropped() {
        let result = comment_to_markers("0:10 — A\n0:10 — B", &[], None);
        assert_eq!(result.added.len(), 1);
        assert_eq!(result.added[0].name, "A — B", "both texts kept");
        let existing = [marker(10_000, 0, "Lion", "")];
        let result = comment_to_markers("0:10 — Zebra\n0:10 — Gnu", &existing, None);
        assert_eq!(result.updated.len(), 1);
        assert_eq!(result.updated[0].name, "Zebra — Gnu");
    }

    #[test]
    fn markers_a_few_tenths_apart_stay_two_markers() {
        let existing = [marker(10_000, 0, "Bar", "")];
        let result = comment_to_markers("0:10.4 — Foo", &existing, None);
        assert_eq!(result.added.len(), 1, "0.4 s is not the same moment");
        assert!(result.updated.is_empty());
        let all = [marker(10_000, 0, "A", ""), marker(10_400, 0, "B", "")];
        assert_eq!(merge_duplicate_markers(&all).1, 0);
    }

    #[test]
    fn an_ai_segment_and_the_editors_line_do_not_meet() {
        let mut ai = marker(10_000, 0, "AI", "");
        ai.color = AI_MARKER_COLOR;
        let result = comment_to_markers("0:10 — Mine", &[ai], None);
        assert_eq!(result.added.len(), 1, "the AI's marker is not renamed");
        assert!(result.updated.is_empty());
    }

    #[test]
    fn the_owners_two_sample_lines_merge_into_one_marker() {
        let a = marker(63_558, 0, "Субтитр: нет субтитра «Цельное дерево»", "");
        let b = marker(63_558, 0, "нет субтитра «Цельное дерево»", "");
        let guid = a.guid.clone();
        let (merged, away) = merge_duplicate_markers(&[a, b]);
        assert_eq!(away, 1);
        assert_eq!(merged.len(), 1);
        assert_eq!(
            merged[0].name, "Субтитр: нет субтитра «Цельное дерево»",
            "the longer"
        );
        assert_eq!(merged[0].guid, guid);
    }

    #[test]
    fn different_names_on_one_moment_are_both_kept() {
        let (merged, away) = merge_duplicate_markers(&[
            marker(5_000, 0, "Lion", "x"),
            marker(5_000, 0, "Zebra", ""),
        ]);
        assert_eq!((merged.len(), away), (1, 1));
        assert_eq!(merged[0].name, "Lion — Zebra");
        assert_eq!(merged[0].comment, "x");
    }

    #[test]
    fn markers_a_moment_apart_but_of_other_lengths_or_the_ais_do_not_merge() {
        let mut ai = marker(5_000, 0, "AI", "");
        ai.color = AI_MARKER_COLOR;
        let all = [
            marker(5_000, 0, "A", ""),
            marker(5_000, 2_000, "B", ""),
            marker(20_000, 0, "C", ""),
            ai,
        ];
        assert_eq!(merge_duplicate_markers(&all), (all.to_vec(), 0));
    }

    /// #669: an editor's white point on the moment of an AI point stays its own marker, so the
    /// next AI run (which drops the AI's) keeps it, text and all. Two AI points still merge.
    #[test]
    fn an_editors_white_marker_never_merges_into_the_ais() {
        let mut ai = marker(5_000, 0, "Gate", "");
        ai.color = AI_MARKER_COLOR;
        ai.ai = true;
        let mut mine = marker(5_000, 0, "Use this", "");
        mine.color = AI_MARKER_COLOR;
        let all = [ai.clone(), mine.clone()];
        assert_eq!(merge_duplicate_markers(&all), (all.to_vec(), 0));
        let all = [mine.clone(), ai.clone()];
        assert_eq!(merge_duplicate_markers(&all), (all.to_vec(), 0));

        let mut other_ai = marker(5_000, 0, "Gate opens", "");
        other_ai.color = AI_MARKER_COLOR;
        other_ai.ai = true;
        let (merged, away) = merge_duplicate_markers(&[ai, other_ai]);
        assert_eq!((merged.len(), away), (1, 1));
        assert!(merged[0].ai);
        let mut other_mine = marker(5_000, 0, "Keep", "");
        other_mine.color = AI_MARKER_COLOR;
        let (merged, away) = merge_duplicate_markers(&[mine, other_mine]);
        assert_eq!((merged.len(), away), (1, 1));
        assert!(!merged[0].ai);
    }

    /// Random-ish markers renamed between rounds: five XMP → comment → XMP rounds keep the
    /// count and the GUIDs, and the comment stops changing.
    #[test]
    fn repeated_round_trips_with_renames_keep_one_marker_per_moment() {
        let mut markers: Vec<Marker> = (0..6)
            .map(|i| {
                marker(
                    1_000 + 7_321 * i,
                    if i % 3 == 0 { 2_000 } else { 0 },
                    "start",
                    "",
                )
            })
            .collect();
        let guids: Vec<_> = markers.iter().map(|m| m.guid.clone()).collect();
        let mut comment = String::new();
        for round in 0..5 {
            for (i, m) in markers.iter_mut().enumerate() {
                if (i + round) % 2 == 0 {
                    m.name = format!("name {round} {i}");
                }
            }
            comment = markers_to_comment(&comment, &markers).0;
            let back = comment_to_markers(&comment, &markers, None);
            assert!(back.comment.is_empty(), "round {round}: {}", back.comment);
            assert!(back.added.is_empty(), "round {round}: {:?}", back.added);
            for m in markers.iter_mut() {
                if let Some(u) = back.updated.iter().find(|u| u.guid == m.guid) {
                    *m = u.clone();
                }
            }
            comment = back.comment;
            assert_eq!(markers.len(), 6);
            assert_eq!(
                markers.iter().map(|m| m.guid.clone()).collect::<Vec<_>>(),
                guids
            );
        }
        // The lines of the markers' own state are stable: a second run changes nothing.
        let (lines, _) = markers_to_comment("", &markers);
        let (stable, changed) = markers_to_comment(&lines, &markers);
        assert_eq!((changed, stable), (0, lines));
    }

    /// A merged name holds ` — `, which also separates a line's name from its comment: it is
    /// written in quotes, comes back as the same name (#643), and then stays as it is.
    #[test]
    fn a_merged_names_text_survives_the_round_trip_and_then_stays_put() {
        let (merged, _) =
            merge_duplicate_markers(&[marker(5_000, 0, "Lion", ""), marker(5_000, 0, "Zebra", "")]);
        let (line, _) = markers_to_comment("", &merged);
        let back = comment_to_markers(&line, &[], None);
        assert_eq!(back.added.len(), 1);
        assert_eq!(
            (back.added[0].name.as_str(), back.added[0].comment.as_str()),
            ("Lion — Zebra", "")
        );
        let (again, _) = markers_to_comment("", &back.added);
        assert_eq!(again, line, "the same line again");
    }

    /// A marker without a GUID is read-only: it cannot be saved, so it never merges and a line
    /// that says something else about its moment stays in the comment.
    #[test]
    fn markers_without_a_guid_are_never_merged_or_renamed() {
        let mut read_only = marker(10_000, 0, "Bar", "");
        read_only.guid = None;
        let with_guid = marker(10_000, 0, "Foo", "");
        let (kept, away) = merge_duplicate_markers(&[read_only.clone(), with_guid.clone()]);
        assert_eq!((kept.len(), away), (2, 0));

        let result = comment_to_markers("0:10 — Zebra\nnote", &[read_only.clone()], None);
        assert_eq!(result.lines_moved, 0, "not consumed");
        assert_eq!(result.comment, "0:10 — Zebra\nnote");
        assert!(result.added.is_empty() && result.updated.is_empty());
        // A line that only repeats the marker is consumed as before.
        let same = comment_to_markers("0:10 — Bar", &[read_only], None);
        assert_eq!((same.lines_moved, same.comment.as_str()), (1, ""));
        // With a marker that can be saved at the same moment, that one is renamed.
        let both = [marker(10_000, 0, "Bar", ""), with_guid];
        let mut first = both[0].clone();
        first.guid = None;
        let result = comment_to_markers("0:10 — Zebra", &[first, both[1].clone()], None);
        assert_eq!(result.updated.len(), 1);
        assert_eq!(result.updated[0].guid, both[1].guid);
    }

    #[test]
    fn a_comment_with_trailing_space_or_crlf_is_not_a_change() {
        let existing = [marker(10_000, 0, "Lion", "roars \r\n")];
        let result = comment_to_markers("0:10 — Lion — roars", &existing, None);
        assert!(result.updated.is_empty(), "{:?}", result.updated);
    }

    #[test]
    fn a_matching_first_line_does_not_let_a_later_line_replace_the_name() {
        let existing = [marker(10_000, 0, "Lion roars", "")];
        let result = comment_to_markers("0:10 — Lion roars\n0:10 — Lion", &existing, None);
        assert_eq!(result.comment, "");
        assert!(result.updated.is_empty(), "{:?}", result.updated);
    }

    #[test]
    fn a_color_frename_has_no_word_for_and_a_comment_the_line_lacks_survive_a_line() {
        let mut existing = marker(10_000, 0, "Lion", "roars");
        existing.color = MarkerColor::Other(12_345);
        let result = comment_to_markers("0:10 — Lion", &[existing.clone()], None);
        assert!(result.updated.is_empty(), "{:?}", result.updated);
        let renamed = comment_to_markers("0:10 — Zebra", &[existing], None);
        assert_eq!(renamed.updated[0].name, "Zebra");
        assert_eq!(renamed.updated[0].comment, "roars");
        assert_eq!(renamed.updated[0].color, MarkerColor::Other(12_345));
    }

    #[test]
    fn a_marker_with_a_multi_line_comment_is_not_flattened_by_its_own_line() {
        let existing = [marker(10_000, 0, "Lion", "roars\nloudly")];
        let (line, _) = markers_to_comment("", &existing);
        assert_eq!(line, "0:10 — Lion — roars loudly");
        let result = comment_to_markers(&line, &existing, None);
        assert!(result.updated.is_empty(), "{:?}", result.updated);
        assert_eq!(result.comment, "");
    }

    #[test]
    fn a_green_line_does_not_recolor_an_unknown_color_even_when_it_renames() {
        let mut existing = marker(10_000, 0, "Lion", "");
        existing.color = MarkerColor::Other(7);
        let result = comment_to_markers("0:10 — Zebra", &[existing], None);
        assert_eq!(result.updated[0].color, MarkerColor::Other(7));
    }
}
