//! The recovery journal: what the editor did to the open clip and has not saved yet, kept on
//! disk so a crash, a kill or a power cut does not lose it.
//!
//! Most edits of the open clip reach the file only when the clip is left (Windows locks a
//! playing video, and the rename waits for it to unload). The app writes the pending state of
//! the open clip here, a second after it changes, and deletes the entry once the edits are
//! really applied. Entries still there at the next start mean an abnormal exit: [`restore_all`]
//! applies them through the normal save path when the clip is still the one they were made on,
//! and keeps them aside (never overwriting) when it is not.
//!
//! One JSON file per clip, in `recovery/` of [`crate::app_data_dir`]. Writes are atomic (a
//! temporary file, flushed, then renamed over the entry), so the journal itself survives a
//! power cut; a truncated or unknown file is set aside with a note, never a crash.
//!
//! It also keeps the clip renames in progress ([`rename_clip`], `recovery/renames/`): the video
//! is renamed before its comment, subtitle and screenshot files, and a run stopped in between
//! is finished at the next start, before the entries are restored (#377).

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use serde::{Deserialize, Serialize};

use crate::markers::{Marker, MarkerColor};
use crate::tags::{FileSnapshot, FileTagger, FolderInfo, SaveAndReparse, Unread};

/// The entry layout; a file of another version is set aside, not read.
const VERSION: u32 = 1;

/// A marker as the journal stores it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct StoredMarker {
    guid: Option<String>,
    /// Absent in entries written before markers had ids.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    id: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    ai: bool,
    start_ms: u64,
    duration_ms: u64,
    name: String,
    comment: String,
    color: Option<u32>,
}

impl StoredMarker {
    fn new(marker: &Marker) -> Self {
        Self {
            guid: marker.guid.clone(),
            id: marker.id.clone(),
            ai: marker.ai,
            start_ms: marker.start_ms,
            duration_ms: marker.duration_ms,
            name: marker.name.clone(),
            comment: marker.comment.clone(),
            color: marker.color.value(),
        }
    }

    /// Whether `marker` is the one stored.
    fn is(&self, marker: &Marker) -> bool {
        self.guid == marker.guid
            && self.id == marker.id
            && self.ai == marker.ai
            && self.start_ms == marker.start_ms
            && self.duration_ms == marker.duration_ms
            && self.name == marker.name
            && self.comment == marker.comment
            && self.color == marker.color.value()
    }

    fn marker(&self) -> Marker {
        Marker {
            guid: self.guid.clone(),
            id: self.id.clone(),
            ai: self.ai,
            start_ms: self.start_ms,
            duration_ms: self.duration_ms,
            name: self.name.clone(),
            comment: self.comment.clone(),
            color: MarkerColor::from_value(self.color),
        }
    }
}

/// The unsaved state of one clip.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Entry {
    version: u32,
    /// Where the clip was on disk when this was written.
    pub path: PathBuf,
    /// The clip's size and modification time then: the edits are applied only to this clip.
    size: u64,
    modified_ms: u64,
    tags: Vec<String>,
    name: String,
    extension: String,
    comment: String,
    segment_start: Option<f32>,
    segment_end: Option<f32>,
    markers: Option<Vec<StoredMarker>>,
    /// The name the edits spell when it is not the clip's name on disk: a typed name that only
    /// changes the spacing after the tags and has not taken yet (#656). Empty otherwise, and in
    /// entries written before it existed.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    spelling: String,
    /// What of the clip could not be read, so applying the entry leaves it alone (#811).
    #[serde(default, skip_serializing_if = "Unread::is_nothing")]
    unread: Unread,
}

/// The name `snapshot` spells when it is not the name of `path` on disk, else empty: what an
/// [`Entry`] keeps as its `spelling`.
fn spelling_of(path: &Path, snapshot: &FileSnapshot) -> String {
    let on_disk = path.file_name().map(|n| n.to_string_lossy());
    let spelled = snapshot.initial_file_name();
    if spelled.is_empty() || on_disk.as_deref() == Some(spelled) {
        String::new()
    } else {
        spelled.to_string()
    }
}

impl Entry {
    /// The entry for the clip at `path` with the state `snapshot` holds, or `None` when the
    /// clip cannot be read (it is gone).
    pub fn new(path: &Path, snapshot: &FileSnapshot) -> Option<Self> {
        let (size, modified_ms) = fingerprint(path)?;
        Some(Self::from_parts(path, snapshot, size, modified_ms))
    }

    fn from_parts(path: &Path, snapshot: &FileSnapshot, size: u64, modified_ms: u64) -> Self {
        Self {
            version: VERSION,
            path: path.to_path_buf(),
            size,
            modified_ms,
            tags: snapshot.tags().to_vec(),
            name: snapshot.name_without_extension().to_string(),
            extension: snapshot.extension().to_string(),
            comment: snapshot.comment().to_string(),
            segment_start: snapshot.segment_start(),
            segment_end: snapshot.segment_end(),
            markers: snapshot
                .markers()
                .map(|markers| markers.iter().map(StoredMarker::new).collect()),
            spelling: spelling_of(path, snapshot),
            unread: snapshot.unread(),
        }
    }

    /// Whether `snapshot` holds the edits the entry holds. Unlike [`Entry::new`] it does not
    /// look at the file, so the clip's path, size and time are not compared (the entry's `path`
    /// is public for that): the interface asks on every frame. It builds no entry, so it
    /// copies nothing.
    pub fn same_state_as(&self, snapshot: &FileSnapshot) -> bool {
        self.tags == snapshot.tags()
            && self.name == snapshot.name_without_extension()
            && self.extension == snapshot.extension()
            && self.comment == snapshot.comment()
            && self.segment_start == snapshot.segment_start()
            && self.segment_end == snapshot.segment_end()
            && match (&self.markers, snapshot.markers()) {
                (None, None) => true,
                (Some(stored), Some(markers)) => {
                    stored.len() == markers.len()
                        && stored.iter().zip(markers).all(|(s, m)| s.is(m))
                }
                _ => false,
            }
            && self.spelling == spelling_of(&self.path, snapshot)
    }

    /// The state the entry holds, as a snapshot of the clip it was made on, spelled as the
    /// edits spell it (#656).
    pub(crate) fn snapshot(&self) -> FileSnapshot {
        let initial = if self.spelling.is_empty() {
            self.path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default()
        } else {
            self.spelling.clone()
        };
        let mut snapshot = FileSnapshot::new(
            self.tags.clone(),
            self.name.clone(),
            self.extension.clone(),
            initial,
        );
        snapshot.set_comment(self.comment.clone());
        snapshot.set_segment_start(self.segment_start);
        snapshot.set_segment_end(self.segment_end);
        snapshot.set_unread(self.unread);
        snapshot.set_markers(
            self.markers
                .as_ref()
                .map(|markers| markers.iter().map(StoredMarker::marker).collect()),
        );
        snapshot
    }

    /// Whether `other` holds the same edits (the clip's size and time left out).
    pub fn same_state(&self, other: &Entry) -> bool {
        self.tags == other.tags
            && self.name == other.name
            && self.extension == other.extension
            && self.comment == other.comment
            && self.segment_start == other.segment_start
            && self.segment_end == other.segment_end
            && self.markers == other.markers
            && self.spelling == other.spelling
    }

    /// Whether the clip is still the one the entry was made on: same size and modification
    /// time. A clip changed since (by Premiere, by a rotation) must not be overwritten.
    fn clip_unchanged(&self) -> bool {
        fingerprint(&self.path) == Some((self.size, self.modified_ms))
    }

    /// How much the entry holds, for the message.
    pub fn summary(&self) -> Summary {
        Summary {
            tags: self.tags.len(),
            markers: self.markers.as_ref().map_or(0, Vec::len),
            comment: !self.comment.trim().is_empty(),
            in_out: self.segment_start.is_some() || self.segment_end.is_some(),
        }
    }

    /// The entry as text a person can read and retype from, for the copy kept beside it.
    pub fn readable(&self) -> String {
        let mut text = format!(
            "frename could not apply these unsaved edits to the clip:\n{}\n\nTags: {}\nName: {}.{}\n",
            self.path.display(),
            self.tags.join(", "),
            self.name,
            self.extension
        );
        if self.segment_start.is_some() || self.segment_end.is_some() {
            text.push_str(&format!(
                "In/out: {} - {} (seconds)\n",
                self.segment_start
                    .map_or("-".to_string(), |s| s.to_string()),
                self.segment_end.map_or("-".to_string(), |s| s.to_string())
            ));
        }
        if let Some(markers) = &self.markers {
            text.push_str("\nMarkers:\n");
            for marker in markers.iter().map(StoredMarker::marker) {
                text.push_str(&crate::format_marker_line(&marker));
                text.push('\n');
            }
        }
        if !self.comment.trim().is_empty() {
            text.push_str("\nComment:\n");
            text.push_str(&self.comment);
            text.push('\n');
        }
        text
    }
}

/// What an entry holds, as counts; the app words it in the editor's language.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Summary {
    pub tags: usize,
    pub markers: usize,
    pub comment: bool,
    pub in_out: bool,
}

/// The size and modification time (ms) of the file at `path`.
fn fingerprint(path: &Path) -> Option<(u64, u64)> {
    let metadata = std::fs::metadata(path).ok()?;
    let modified = metadata
        .modified()
        .ok()?
        .duration_since(std::time::UNIX_EPOCH)
        .ok()?;
    Some((metadata.len(), modified.as_millis() as u64))
}

std::thread_local! {
    /// A journal folder for the current thread only, which tests use so that they neither share
    /// nor disturb the real one.
    static THIS_THREAD_DIR: std::cell::RefCell<Option<PathBuf>> =
        const { std::cell::RefCell::new(None) };
}

/// Keep the journal in `dir` on the current thread only. For tests; the app never calls it.
#[doc(hidden)]
pub fn use_dir_on_this_thread(dir: PathBuf) {
    THIS_THREAD_DIR.with(|cell| *cell.borrow_mut() = Some(dir));
}

/// The journal folder.
pub fn journal_dir() -> PathBuf {
    THIS_THREAD_DIR
        .with(|cell| cell.borrow().clone())
        .unwrap_or_else(|| crate::app_data_dir().join("recovery"))
}

/// Where a clip's entry is kept in `dir`: one file per clip path.
fn entry_file(dir: &Path, clip: &Path) -> PathBuf {
    // FNV-1a of the path: stable across runs and Rust versions, unlike `DefaultHasher`.
    let hash = clip
        .to_string_lossy()
        .bytes()
        .fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| {
            (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
        });
    let name: String = clip
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
        .chars()
        .map(|c| if c.is_alphanumeric() { c } else { '_' })
        .take(40)
        .collect();
    dir.join(format!("{hash:016x}-{name}.json"))
}

/// An entry [`restore_all`] left in the journal because it could not be read or moved.
struct LeftEntry {
    file: PathBuf,
    /// What its clip held on disk when it was first opened in this run. `None` until then.
    clip_held: Option<Entry>,
}

/// The entries left: work of an earlier run that the start-up message says is kept, so this run
/// never replaces or deletes them.
static LEFT_ENTRIES: Mutex<Vec<LeftEntry>> = Mutex::new(Vec::new());

/// What the clip at `path` holds on disk now, in the form of an entry. `None` when it or its
/// comment file cannot be read: a comment that is only held would look like none.
fn clip_holds(path: &Path) -> Option<Entry> {
    std::fs::File::open(path).ok()?;
    match crate::read(&crate::comment::comment_path(path)) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => return None,
        _ => {}
    }
    let mut snapshot = FileTagger::parse(path, &FolderInfo::default());
    let mut markers = FileTagger::load_markers(path);
    // A marker of Premiere's gets a new id at each read while the video cannot be written.
    markers.iter_mut().flatten().for_each(|m| m.id = None);
    snapshot.set_markers(markers);
    Entry::new(path, &snapshot)
}

/// The clip at `clip` was opened, or a batch action is about to work on it. When an entry of an earlier run was left for it, what the clip
/// holds is noted, so that [`clip_written`] can tell a save that changed it from one that did not:
/// the size and the time of a video do not show it (#849).
pub fn clip_opened(clip: &Path) {
    clip_opened_in(&journal_dir(), clip);
}

fn clip_opened_in(dir: &Path, clip: &Path) {
    let file = entry_file(dir, clip);
    let mut left = LEFT_ENTRIES.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(entry) = left.iter_mut().find(|entry| entry.file == file) {
        if entry.clip_held.is_none() {
            entry.clip_held = clip_holds(clip);
        }
    }
}

/// The clip at `before` was saved and is at `after` now. An entry an earlier run left for it is
/// older than what the clip holds now, so it goes aside, or gets its mark while it cannot be
/// moved. It stays when the clip kept its name and holds what it did when it was opened: one that
/// was only looked at is saved too. This run's own entry is not touched.
pub fn clip_written(before: &Path, after: &Path) {
    clip_written_in(&journal_dir(), before, after);
}

fn clip_written_in(dir: &Path, before: &Path, after: &Path) {
    let file = entry_file(dir, before);
    let mut left = LEFT_ENTRIES.lock().unwrap_or_else(PoisonError::into_inner);
    let Some(entry) = left.iter().find(|entry| entry.file == file) else {
        return;
    };
    // The names are compared as well: where capitals do not count, the old one still opens.
    let unchanged = before == after
        && entry
            .clip_held
            .as_ref()
            .is_some_and(|held| clip_holds(after).is_some_and(|now| now.same_state(held)));
    if unchanged {
        return;
    }
    if let Err(e) = set_left_aside(&mut left, dir, &file) {
        log::warn!("recovery: {file:?} of an earlier run stays: {e}");
        mark_outdated(&file);
    }
}

/// The mark beside the entry at `file` that its clip was saved after it, when the entry could not
/// be moved or deleted then: the next start sets it aside instead of applying it (#849).
fn outdated_mark(file: &Path) -> PathBuf {
    file.with_extension("outdated")
}

fn mark_outdated(file: &Path) {
    if let Err(e) = std::fs::write(outdated_mark(file), b"") {
        log::warn!("recovery: {file:?} could not be marked as outdated: {e}");
    }
}

/// Move the entry at `file` out of the way when it is one of [`LEFT_ENTRIES`], before this run
/// writes or deletes the entry of the same clip. An error means that it is still held and stays.
/// The list stays locked meanwhile: a journal write and a save can come here at one time.
fn set_left_aside(left: &mut Vec<LeftEntry>, dir: &Path, file: &Path) -> std::io::Result<()> {
    let Some(index) = left.iter().position(|entry| entry.file == file) else {
        return Ok(());
    };
    let kept = set_aside(dir, file, None);
    if kept != file {
        // One that cannot be read even now is kept without its readable copy.
        if let Some(entry) = crate::read(&kept).ok().and_then(|b| parse_entry(&b)) {
            write_readable(&kept, &entry);
        }
    } else if file.exists() {
        return Err(std::io::Error::other(
            "the entry an earlier run left cannot be set aside",
        ));
    }
    left.swap_remove(index);
    Ok(())
}

/// The entry `bytes` hold; `None` when they are damaged or of another version.
fn parse_entry(bytes: &[u8]) -> Option<Entry> {
    serde_json::from_slice::<Entry>(bytes)
        .ok()
        .filter(|entry| entry.version == VERSION)
}

/// Write `entry` into the journal, replacing the clip's earlier one, atomically.
pub fn write(entry: &Entry) -> std::io::Result<()> {
    write_in(&journal_dir(), entry)
}

fn write_in(dir: &Path, entry: &Entry) -> std::io::Result<()> {
    let file = entry_file(dir, &entry.path);
    {
        let mut left = LEFT_ENTRIES.lock().unwrap_or_else(PoisonError::into_inner);
        set_left_aside(&mut left, dir, &file)?;
    }
    write_json(dir, &file, entry, true)?;
    // A mark spoke for the entry just replaced.
    let _ = std::fs::remove_file(outdated_mark(&file));
    Ok(())
}

/// Write `value` as JSON to `target` in `dir` through a temporary file renamed over it, so a
/// crash leaves the old file or the new one whole. `sync` flushes it to disk first, so a power
/// cut does too.
fn write_json(
    dir: &Path,
    target: &Path,
    value: &impl Serialize,
    sync: bool,
) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    let temporary = target.with_extension("json.tmp");
    let json = serde_json::to_vec(value).map_err(std::io::Error::other)?;
    let mut file = std::fs::File::create(&temporary)?;
    file.write_all(&json)?;
    if sync {
        file.sync_all()?;
    }
    drop(file);
    crate::rename(&temporary, target)
}

/// Delete the clip's entry: its edits are applied or undone. One that an earlier run left is not
/// this run's to delete (see [`clip_written`]).
pub fn remove(clip: &Path) {
    remove_in(&journal_dir(), clip);
}

fn remove_in(dir: &Path, clip: &Path) {
    let file = entry_file(dir, clip);
    let left = LEFT_ENTRIES.lock().unwrap_or_else(PoisonError::into_inner);
    if left.iter().any(|entry| entry.file == file) {
        return;
    }
    drop(left);
    if let Err(e) = crate::remove_file(&file) {
        if e.kind() != std::io::ErrorKind::NotFound {
            log::warn!("recovery: could not remove {file:?}: {e}");
            mark_outdated(&file);
        }
    }
}

/// Proof that this is the only frename using the journal: only then are the entries in it
/// leftovers of a crash and not another running instance's live edits. Held for the life of
/// the process (the lock goes with it, even when it is killed).
pub struct InstanceLock {
    _file: std::fs::File,
}

impl InstanceLock {
    /// Take the lock, or `None` when another instance holds it.
    pub fn acquire() -> Option<Self> {
        Self::acquire_in(&journal_dir())
    }

    // `File::try_lock` is stable since Rust 1.89; the workspace's `rust-version` says 1.75 but
    // `rust-toolchain.toml` pins a newer one, which is what builds and CI use.
    #[allow(clippy::incompatible_msrv)]
    fn acquire_in(dir: &Path) -> Option<Self> {
        std::fs::create_dir_all(dir).ok()?;
        let file = std::fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(dir.join("instance.lock"))
            .ok()?;
        match file.try_lock() {
            Ok(()) => Some(Self { _file: file }),
            // Another frename holds it.
            Err(std::fs::TryLockError::WouldBlock) => None,
            Err(std::fs::TryLockError::Error(e)) => {
                log::warn!("recovery: the journal lock could not be taken: {e}");
                None
            }
        }
    }
}

/// Why an entry was not applied.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeptWhy {
    /// The clip is gone or was renamed.
    ClipGone,
    /// The clip changed after the edits were made (Premiere, a rotation, a later save, another
    /// program).
    ClipChanged,
    /// The save did not take: a file with that name exists, or the clip is read-only or in use.
    NotWritten,
}

/// What [`restore_all`] did with one entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Restored {
    /// The edits were applied to the clip, now at `path`: `summary` says what they were.
    Applied { path: PathBuf, summary: Summary },
    /// The edits were not applied and are kept at `kept` (with a readable `.txt` beside it).
    Kept {
        clip: PathBuf,
        kept: PathBuf,
        why: KeptWhy,
        summary: Summary,
    },
    /// A file in the journal could not be read. A damaged one is set aside at `kept`; one that
    /// could not be opened stays where it is for the next start, or until its clip is edited,
    /// which moves it to `recovery/kept/` (#847).
    Ignored { kept: PathBuf },
}

/// Apply every entry left from an earlier run, once, before any clip is open (so nothing
/// locks the clips). Entries that cannot be applied safely are moved to `recovery/kept/`.
/// The lock proves no other frename is running and owns live entries.
pub fn restore_all(_alone: &InstanceLock) -> Vec<Restored> {
    restore_all_in(&journal_dir())
}

fn restore_all_in(dir: &Path) -> Vec<Restored> {
    // First the renames a crash cut in two, so an entry made on the old name finds its clip.
    let renamed = finish_renames_in(dir);
    let Ok(read) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let all: Vec<PathBuf> = read.filter_map(Result::ok).map(|e| e.path()).collect();
    // A write the crash cut short leaves its temporary file: it holds nothing whole.
    for temporary in all
        .iter()
        .filter(|p| p.to_string_lossy().ends_with(".json.tmp"))
    {
        let _ = std::fs::remove_file(temporary);
    }
    // A mark whose entry is gone would speak for a later entry of the clip.
    for mark in all
        .iter()
        .filter(|p| p.extension().is_some_and(|e| e == "outdated"))
        .filter(|p| !all.contains(&p.with_extension("json")))
    {
        let _ = std::fs::remove_file(mark);
    }
    let mut files: Vec<PathBuf> = all
        .into_iter()
        .filter(|p| p.extension().is_some_and(|e| e == "json"))
        .collect();
    files.sort();
    let mut reports = Vec::new();
    for file in files {
        let bytes = match crate::read(&file) {
            Ok(bytes) => bytes,
            Err(e) => {
                // Held or refused, not damaged: it stays, and the next start tries it again,
                // unless its clip is edited before (`set_left_aside`).
                log::warn!("recovery: could not read {file:?}: {e}");
                reports.push(Restored::Ignored { kept: file });
                continue;
            }
        };
        let Some(mut entry) = parse_entry(&bytes) else {
            reports.push(Restored::Ignored {
                kept: set_aside(dir, &file, None),
            });
            continue;
        };
        // The entry was made on the old name. Its own size and time stay: when the save that
        // renamed the clip had written newer edits into it, the clip changed since the entry
        // and the entry is kept aside, as after a crash without a rename. So is an entry that
        // wants another name than the save gave: the save held newer edits than the entry.
        if let Some(rename) = renamed.iter().find(|r| r.from == entry.path) {
            entry.path = rename.to.clone();
            let wanted = entry.snapshot().file_name_to_save();
            if rename.to.file_name() != Some(std::ffi::OsStr::new(&wanted)) {
                reports.push(Restored::Kept {
                    clip: entry.path.clone(),
                    kept: set_aside(dir, &file, Some(&entry)),
                    why: KeptWhy::ClipChanged,
                    summary: entry.summary(),
                });
                continue;
            }
        }
        reports.push(restore_one(dir, &file, &entry));
    }
    let still_here = reports.iter().filter_map(|report| match report {
        Restored::Kept { kept, .. } | Restored::Ignored { kept } => (kept.parent() == Some(dir))
            .then(|| LeftEntry {
                file: kept.clone(),
                clip_held: None,
            }),
        Restored::Applied { .. } => None,
    });
    LEFT_ENTRIES
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .extend(still_here);
    reports
}

fn restore_one(dir: &Path, file: &Path, entry: &Entry) -> Restored {
    let keep = |why: KeptWhy| Restored::Kept {
        clip: entry.path.clone(),
        kept: set_aside(dir, file, Some(entry)),
        why,
        summary: entry.summary(),
    };
    if !entry.path.exists() {
        return keep(KeptWhy::ClipGone);
    }
    if !entry.clip_unchanged() || outdated_mark(file).exists() {
        return keep(KeptWhy::ClipChanged);
    }
    match apply(entry) {
        Some(path) => {
            // One that stays is older than what the clip gets from now on.
            if let Err(e) = crate::remove_file(file) {
                log::warn!("recovery: could not remove the applied {file:?}: {e}");
                mark_outdated(file);
            }
            Restored::Applied {
                path,
                summary: entry.summary(),
            }
        }
        None => keep(KeptWhy::NotWritten),
    }
}

/// Whether two segment points are the same time: the file keeps them in milliseconds.
fn same_point(wanted: Option<f32>, saved: Option<f32>) -> bool {
    match (wanted, saved) {
        (None, None) => true,
        (Some(a), Some(b)) => (a - b).abs() < 0.002,
        _ => false,
    }
}

/// Whether a save lost the comment: `wanted` had one, and the clip read back after the save has
/// none. That is a comment text file that could not be written (#416): the clip's name is too
/// close to the 255-character limit for `<name>.comment.txt`, or the folder refuses it. A
/// snapshot whose comment was not read stays out, and so does a comment of only an `In/Out:`
/// line (it reads back as the in/out points). Narrower than [`saved_what_was_wanted`], which
/// keeps the journal entry for any difference a save would not have tidied: this one only says
/// when to tell the editor.
///
/// `path` is the clip after the save. A `.comment.txt` that is there but read back empty is held
/// by another program, not one that could not be written: that is
/// [`comment_or_points_not_saved`]'s case, with its own reason (#442).
pub fn comment_not_saved(wanted: &FileSnapshot, saved: &FileSnapshot, path: &Path) -> bool {
    // An `In/Out:` line is read back as the in/out points, not as comment text: a comment of
    // only that line is saved when it reads back empty.
    let (text, _) = crate::metadata::split_in_out_line(wanted.comment());
    // Tidied as a save leaves it: a comment of only control characters is stored empty (#440).
    !wanted.comment_loading()
        && !saved.comment_loading()
        && !tidy_comment(&text).is_empty()
        && tidy_comment(saved.comment()).is_empty()
        && !crate::comment::comment_path(&FileTagger::disk_path(path)).exists()
}

/// Whether a save left the comment or the in/out points other than `wanted` asked, though the
/// clip's name took (#425): the comment text file, or the video when the comment lives inside
/// it, is read-only or locked by another program, so the clip still reads back with what it had
/// before. Broader than [`comment_not_saved`] (a comment that reads back empty, #416), which the
/// caller checks first. A snapshot whose comment was not read stays out.
///
/// The comment is compared without an `In/Out:` line (it reads back as the points: the line's own
/// when one was typed), and without what a save may tidy ([`tidy_comment`]).
/// `points_in_comment` says the save put the in/out points into the comment as its `In/Out:`
/// line ([`crate::Saved::points_in_comment`]); only then are they compared. Points that went
/// into the video read back other than set even when saved (an in point at 0 s, an out point at
/// the clip's end).
pub fn comment_or_points_not_saved(
    wanted: &FileSnapshot,
    saved: &FileSnapshot,
    points_in_comment: bool,
) -> bool {
    if wanted.comment_loading() || saved.comment_loading() {
        return false;
    }
    let (wanted_text, line) = crate::metadata::split_in_out_line(wanted.comment());
    // A line typed into the comment is what reads back, whatever points were set.
    let points = if line.is_empty() {
        wanted.segment()
    } else {
        line
    };
    let points_kept = same_point(points.start, saved.segment_start())
        && same_point(points.end, saved.segment_end());
    // What could not be read is left alone by the save, and may read back now.
    let comment_kept =
        wanted.comment_unknown() || tidy_comment(&wanted_text) == tidy_comment(saved.comment());
    !comment_kept || (points_in_comment && !points_kept && !wanted.points_unknown())
}

/// `comment` as a save may leave it: `\n` line endings, control characters as the spaces the
/// video stores them as, no spaces at line ends, a single blank line where there were more,
/// nothing around the whole.
fn tidy_comment(comment: &str) -> String {
    let comment: String = comment
        .chars()
        .map(|c| {
            if c.is_control() && !matches!(c, '\n' | '\r' | '\t') {
                ' '
            } else {
                c
            }
        })
        .collect();
    let mut lines: Vec<&str> = Vec::new();
    for line in comment.lines().map(str::trim_end) {
        if line.is_empty() && lines.last().is_some_and(|last| last.is_empty()) {
            continue;
        }
        lines.push(line);
    }
    lines.join("\n").trim().to_string()
}

/// Whether `saved` was read back under the name a save of `wanted` writes
/// ([`FileSnapshot::file_name_to_save`]): a rename that only changes the spelling (the spacing
/// after the tags, a stray dot) and did not happen shows only here (#647). ASCII case aside, as
/// the extension is compared elsewhere; a snapshot read without a name counts as saved.
pub fn saved_under_wanted_name(wanted: &FileSnapshot, saved: &FileSnapshot) -> bool {
    let read = saved.initial_file_name();
    read.is_empty() || read.eq_ignore_ascii_case(&wanted.file_name_to_save())
}

/// Whether a save did what the snapshot `wanted` asked: the tags and name, under the name the
/// save writes ([`saved_under_wanted_name`]), the comment, and the in/out points read back from
/// the file. A save that failed silently (a read-only clip, a name taken) differs in at least one
/// of them. A snapshot whose comment was not read stays out. The points are compared only when
/// `points_in_comment` (see [`crate::Saved::points_in_comment`]): points kept in the video read
/// back other than set even when saved.
pub fn saved_what_was_wanted(
    wanted: &FileSnapshot,
    saved: &FileSnapshot,
    points_in_comment: bool,
) -> bool {
    // Compared as the #425 note does, so the note and the journal agree (#440, #448, #724). The
    // comment is compared as a save leaves it ([`tidy_comment`]), so an edit of only spacing or
    // invisible characters counts as saved even when the write failed.
    wanted.tags() == saved.tags()
        && wanted.name_without_extension() == saved.name_without_extension()
        && wanted.extension().eq_ignore_ascii_case(saved.extension())
        && saved_under_wanted_name(wanted, saved)
        && !comment_or_points_not_saved(wanted, saved, points_in_comment)
}

/// Save the entry's state to its clip, the way leaving the clip would (keep the marker handling
/// in step with `FolderWorkspace::apply_file_updated`, the live save): markers first (while the
/// file still has its name), then the name, tags and comment. `Some(path)` of the clip after,
/// when what was wanted is really on disk; `None` when the save did not take.
fn apply(entry: &Entry) -> Option<PathBuf> {
    let mut snapshot = entry.snapshot();
    let path = &entry.path;
    // Markers the video holds and the entry still has as they were are not touched.
    let held = FileTagger::load_markers(path).unwrap_or_default();
    let mut clear_from_video = Vec::new();
    let mut markers_in_comment = Vec::new();
    if let Some(markers) = snapshot.markers().map(<[Marker]>::to_vec) {
        if markers != held {
            match crate::marker_storage() {
                crate::MarkerStorage::Comment => {
                    let comment = crate::markers_into_comment(snapshot.comment(), &markers);
                    snapshot.set_comment(comment);
                    // Markers that could not be read were never shown: they stay (#813).
                    if !snapshot.unread().markers {
                        clear_from_video = held.iter().filter_map(|m| m.guid.clone()).collect();
                    }
                    markers_in_comment = markers;
                }
                crate::MarkerStorage::InVideo => {
                    let known = held
                        .iter()
                        .chain(markers.iter())
                        .filter_map(|m| m.guid.clone())
                        .collect();
                    match FileTagger::save_markers(path, &markers, &known) {
                        Ok(()) => {}
                        // The clip holds none (its format, a damaged file): the other edits
                        // still go in, as when leaving the clip.
                        Err(
                            crate::MarkersError::CannotHoldMarkers | crate::MarkersError::Damaged,
                        ) => {}
                        Err(e) => {
                            log::warn!("recovery: markers of {path:?} not written: {e}");
                            return None;
                        }
                    }
                }
            }
        }
    }
    // The clip's own comment, when it could not be read before the crash (#811).
    if let Some(full) = FileTagger::completed_from_video(path, &snapshot) {
        snapshot = full;
    }
    let wanted = snapshot.clone();
    let (report, saved) = snapshot.save_and_reparse(path);
    let new_path = report.path;
    if !saved_what_was_wanted(&wanted, &saved, report.points_in_comment) {
        return None;
    }
    // The markers are in the comment now: the video's own go, so the two never disagree. Only
    // when the comment holds them as they are: markers the line format would merge or cut (close
    // unnamed ones, one with a comment next to an AI block) stay in the video, where they are
    // kept whole, as when leaving the clip.
    if !clear_from_video.is_empty()
        && crate::comment_holds_markers(saved.comment(), &markers_in_comment)
    {
        let known = clear_from_video.into_iter().collect();
        if let Err(e) = FileTagger::save_markers(&new_path, &[], &known) {
            log::warn!("recovery: markers of {new_path:?} not taken out of the video: {e}");
        }
    }
    Some(new_path)
}

/// Write the readable copy of `entry` beside its file `kept`.
fn write_readable(kept: &Path, entry: &Entry) {
    let _ = std::fs::write(kept.with_extension("txt"), entry.readable());
}

/// Move a journal file out of the way into `recovery/kept/` (never deleting or overwriting
/// another), with a readable copy beside it when it is an entry.
fn set_aside(dir: &Path, file: &Path, entry: Option<&Entry>) -> PathBuf {
    let kept_dir = dir.join("kept");
    let name = file
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "entry.json".to_string());
    let stem = name.trim_end_matches(".json").to_string();
    let _ = std::fs::create_dir_all(&kept_dir);
    // A clip kept twice keeps both.
    let mut target = kept_dir.join(&name);
    for n in 1.. {
        if !target.exists() {
            break;
        }
        target = kept_dir.join(format!("{stem}-{n}.json"));
    }
    match crate::rename(file, &target) {
        Ok(()) => {
            let _ = std::fs::remove_file(outdated_mark(file));
            if let Some(entry) = entry {
                write_readable(&target, entry);
            }
            target
        }
        Err(e) => {
            log::warn!("recovery: could not set {file:?} aside: {e}");
            file.to_path_buf()
        }
    }
}

// ---------------------------------------------------------------------------
// Clip renames that a crash cut in two (#377)
// ---------------------------------------------------------------------------

/// A clip rename in progress: written before the video is renamed, removed once its sidecars
/// have followed it. One left at the next start means the run stopped between the two.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct RenameIntent {
    version: u32,
    from: PathBuf,
    to: PathBuf,
    /// The video's size and modification time right before the rename (after the save wrote its
    /// metadata into it); a rename keeps them. Only that video gets the sidecars.
    size: u64,
    modified_ms: u64,
    /// The save had put the comment into the video, and would have deleted the comment text
    /// file after the rename: finishing deletes it rather than show it over the newer comment.
    #[serde(default)]
    comment_in_video: bool,
}

/// Where rename intents are kept: a folder of the journal, so only the one frename that holds
/// the [`InstanceLock`] finishes them.
fn renames_dir(journal: &Path) -> PathBuf {
    journal.join("renames")
}

/// Rename the clip `from` to `to`, then its comment, subtitle, transcript and screenshot files.
/// An intent is written first, so a crash or a kill between the two steps is finished at the
/// next start ([`restore_all`]) instead of leaving the sidecars under the old name for good.
/// The caller has checked that `to` and its sidecars are free. An error means the video was not
/// renamed, and nothing else was: a side file that cannot follow (another program holds it,
/// #622) sends the video and the files that had moved back; the comment text file deleted for
/// `comment_in_video` stays deleted (the video holds that comment). When the video cannot go
/// back either, the clip stays under `to` with the files that followed, `Ok` is returned and the
/// intent stays for the next start. `comment_in_video`: the save has just written the comment into
/// the video, so its text file is to go (see [`RenameIntent::comment_in_video`]).
pub(crate) fn rename_clip(from: &Path, to: &Path, comment_in_video: bool) -> std::io::Result<()> {
    rename_clip_in(&journal_dir(), from, to, comment_in_video)
}

fn rename_clip_in(
    journal: &Path,
    from: &Path,
    to: &Path,
    comment_in_video: bool,
) -> std::io::Result<()> {
    let intent = write_intent(journal, from, to, comment_in_video);
    if let Err(e) = crate::rename(from, to) {
        remove_intent(intent.as_deref());
        return Err(e);
    }
    // The comment is in the video now and its text file goes: deleted before the sidecars move,
    // so a crash can never leave it under the new name, where it would win over the video's
    // newer comment (#415). The save deletes it there anyway.
    if comment_in_video {
        crate::comment::remove_comment_file(from);
    }
    // A side file another program holds open cannot follow (#622): everything goes back, so the
    // clip keeps its old name with all its files, and the save says it was not renamed. The
    // comment text file removed above is not needed back: the video holds that comment.
    if let Err((moved, e)) = crate::tags::rename_sidecars(from, to).into_result() {
        // The video first: if it cannot go back, the files that followed stay with it, and only
        // the held one waits under the old name for the next start (the intent stays).
        if let Err(back) = crate::tags::rename_file(to, from) {
            log::error!("recovery: {to:?} could not go back to {from:?}: {back}");
            return Ok(());
        }
        if !crate::tags::move_back(moved) {
            // A file that went with it would be left under the new name: the video goes forward
            // again to join it, the others follow as they can, and the intent stays.
            if crate::tags::rename_file(from, to).is_ok() {
                let _ = crate::tags::rename_sidecars(from, to);
                return Ok(());
            }
            log::error!("recovery: {from:?} is back, but a side file stays under {to:?}");
        }
        remove_intent(intent.as_deref());
        return Err(e);
    }
    remove_intent(intent.as_deref());
    Ok(())
}

/// Write the intent of renaming `from` to `to`. `None` when it cannot be written: the rename
/// still goes on, as it did before intents existed.
///
/// Not flushed to disk: the rename runs on the interface's thread, where an `fsync` can wait
/// seconds behind other writes to the disk. A crash or a kill keeps it; a power cut may not.
fn write_intent(journal: &Path, from: &Path, to: &Path, comment_in_video: bool) -> Option<PathBuf> {
    let (size, modified_ms) = fingerprint(from)?;
    let intent = RenameIntent {
        version: VERSION,
        from: from.to_path_buf(),
        to: to.to_path_buf(),
        size,
        modified_ms,
        comment_in_video,
    };
    let dir = renames_dir(journal);
    let file = entry_file(&dir, from);
    match write_json(&dir, &file, &intent, false) {
        Ok(()) => Some(file),
        Err(e) => {
            log::warn!("recovery: the rename of {from:?} is not journaled: {e}");
            None
        }
    }
}

fn remove_intent(file: Option<&Path>) {
    if let Some(file) = file {
        if let Err(e) = crate::remove_file(file) {
            log::warn!("recovery: could not remove {file:?}: {e}");
        }
    }
}

/// Finish the clip renames an earlier run started and did not end: when the video is under its
/// new name, is the video that was renamed, and the old name is gone, the sidecars still under
/// the old name are moved after it (never over a file). An intent whose rename never happened
/// (the old name is still there) or whose new name now holds another file is forgotten; one
/// whose folder cannot be reached (a drive not mounted yet), or that cannot be opened, is kept for
/// a later start.
/// Returns the renames it finished.
fn finish_renames_in(journal: &Path) -> Vec<RenameIntent> {
    let dir = renames_dir(journal);
    let Ok(read) = std::fs::read_dir(&dir) else {
        return Vec::new();
    };
    let mut files: Vec<PathBuf> = read.filter_map(Result::ok).map(|e| e.path()).collect();
    files.sort();
    let mut finished = Vec::new();
    for file in files {
        if !file.extension().is_some_and(|e| e == "json") {
            // A temporary file the crash cut short: its rename had not started.
            let _ = std::fs::remove_file(&file);
            continue;
        }
        let bytes = match crate::read(&file) {
            Ok(bytes) => bytes,
            Err(e) => {
                // Held or refused, not damaged: the next start tries it again.
                log::warn!("recovery: could not read the rename intent {file:?}: {e}");
                continue;
            }
        };
        let intent = serde_json::from_slice::<RenameIntent>(&bytes)
            .ok()
            .filter(|intent| intent.version == VERSION);
        let Some(intent) = intent else {
            log::warn!("recovery: an unreadable rename intent {file:?} is dropped");
            let _ = std::fs::remove_file(&file);
            continue;
        };
        if !intent.to.parent().is_some_and(Path::is_dir) {
            log::info!(
                "recovery: the folder of {:?} cannot be reached; its rename waits",
                intent.to
            );
            continue;
        }
        // Another file under the new name is not the renamed video: its sidecars stay.
        let renamed = (!intent.from.exists() || case_change_done(&intent.from, &intent.to))
            && fingerprint(&intent.to) == Some((intent.size, intent.modified_ms));
        if renamed {
            if intent.comment_in_video {
                crate::comment::remove_comment_file(&intent.from);
            }
            // The video is renamed: the journal's entries follow it whether or not every side
            // file did. One still held open waits for the next start, intent and all (#622).
            let done = crate::tags::rename_sidecars(&intent.from, &intent.to)
                .into_result()
                .is_ok();
            log::info!(
                "recovery: finished the rename {:?} → {:?}{}",
                intent.from,
                intent.to,
                if done { "" } else { " (a side file waits)" }
            );
            finished.push(intent);
            if !done {
                continue;
            }
        }
        let _ = std::fs::remove_file(&file);
    }
    finished
}

/// Whether a rename that only changes the case of the name (`Clip.MOV` → `Clip.mov`) happened on
/// a file system where both spellings are one file (Windows, macOS): the folder lists the new
/// spelling and not the old one.
fn case_change_done(from: &Path, to: &Path) -> bool {
    let (Some(old), Some(new)) = (from.file_name(), to.file_name()) else {
        return false;
    };
    if old == new
        || from.parent() != to.parent()
        || !old
            .to_string_lossy()
            .eq_ignore_ascii_case(&new.to_string_lossy())
    {
        return false;
    }
    let Some(Ok(entries)) = to.parent().map(std::fs::read_dir) else {
        return false;
    };
    let names: Vec<_> = entries
        .filter_map(Result::ok)
        .map(|e| e.file_name())
        .collect();
    names.iter().any(|n| n == new) && !names.iter().any(|n| n == old)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A clip with no files: its `.comment.txt` is never there.
    const NO_CLIP: &str = "/nonexistent/frename-recovery/clip.mp4";

    fn temp_dir(name: &str) -> PathBuf {
        crate::test_support::fresh_dir(&format!("recovery-{name}"))
    }

    fn clip(dir: &Path) -> PathBuf {
        let path = dir.join("clip.mp4");
        std::fs::write(&path, b"video").expect("clip");
        path
    }

    fn entry_for(path: &Path) -> Entry {
        let mut snapshot = FileSnapshot::parse("clip.mp4");
        snapshot.set_tags(["pick", "wide"]);
        snapshot.set_comment("A note".to_string());
        let mut marker = Marker::new(5_000);
        marker.name = "Lion".to_string();
        marker.color = MarkerColor::Red;
        snapshot.set_markers(Some(vec![marker]));
        Entry::new(path, &snapshot).expect("entry")
    }

    /// #656: an entry keeps a typed spelling that has not taken (only the spacing differs from
    /// the name on disk), and a restore applies it; an entry without one reads as before.
    #[test]
    fn an_entry_keeps_and_restores_a_typed_spelling() {
        let dir = temp_dir("typed-spelling");
        let path = dir.join("Food. Goat. clip.mp4");
        std::fs::write(&path, b"video").expect("clip");
        let typed = FileSnapshot::parse("Food.Goat.clip.mp4");
        let entry = Entry::new(&path, &typed).expect("entry");
        assert!(entry.same_state_as(&typed));
        assert!(
            !entry.same_state_as(&FileSnapshot::parse("Food. Goat. clip.mp4")),
            "the spelling on disk is another state"
        );
        // Written before the field existed: no spelling, the name on disk.
        let mut json: serde_json::Value = serde_json::to_value(&entry).expect("json");
        assert_eq!(json["spelling"], "Food.Goat.clip.mp4");
        json.as_object_mut().expect("object").remove("spelling");
        let old: Entry = serde_json::from_value(json).expect("an old entry reads");
        assert_eq!(old.snapshot().file_name_to_save(), "Food. Goat. clip.mp4");

        let journal = dir.join("recovery");
        write_in(&journal, &entry).expect("write");
        match restore_all_in(&journal).as_slice() {
            [Restored::Applied { path, .. }] => {
                assert!(path.ends_with("Food.Goat.clip.mp4"), "{path:?}")
            }
            other => panic!("{other:?}"),
        }
    }

    /// #833: an applied entry another program looks into is still removed. One that stayed would
    /// be told again at the next start.
    #[cfg(windows)]
    #[test]
    fn an_applied_entry_held_for_a_moment_is_still_removed() {
        let dir = temp_dir("held-applied");
        let path = clip(&dir);
        let journal = dir.join("recovery");
        write_in(&journal, &entry_for(&path)).expect("write");
        let other_program =
            crate::test_support::hold_for_a_moment(&entry_file(&journal, &path), true);

        let restored = restore_all_in(&journal);

        other_program.join().expect("other program");
        assert!(
            matches!(restored.as_slice(), [Restored::Applied { .. }]),
            "{restored:?}"
        );
        assert!(restore_all_in(&journal).is_empty(), "told again");
    }

    /// #833: an entry that cannot be applied is still set aside, with its readable copy.
    #[cfg(windows)]
    #[test]
    fn a_kept_entry_held_for_a_moment_is_still_set_aside() {
        let dir = temp_dir("held-kept");
        let path = clip(&dir);
        let journal = dir.join("recovery");
        write_in(&journal, &entry_for(&path)).expect("write");
        std::fs::write(&path, b"another video").expect("change");
        let other_program =
            crate::test_support::hold_for_a_moment(&entry_file(&journal, &path), true);

        let restored = restore_all_in(&journal);

        other_program.join().expect("other program");
        let [Restored::Kept { kept, .. }] = restored.as_slice() else {
            panic!("{restored:?}");
        };
        assert!(kept.starts_with(journal.join("kept")), "{kept:?}");
        assert!(kept.with_extension("txt").is_file());
        assert!(restore_all_in(&journal).is_empty(), "told again");
    }

    /// #833: an entry that cannot be read for a moment is a good one, and is applied.
    #[cfg(windows)]
    #[test]
    fn an_entry_that_cannot_be_read_for_a_moment_is_still_applied() {
        let dir = temp_dir("held-unreadable");
        let path = clip(&dir);
        let journal = dir.join("recovery");
        write_in(&journal, &entry_for(&path)).expect("write");
        let other_program =
            crate::test_support::hold_for_a_moment(&entry_file(&journal, &path), false);

        let restored = restore_all_in(&journal);

        other_program.join().expect("other program");
        assert!(
            matches!(restored.as_slice(), [Restored::Applied { .. }]),
            "{restored:?}"
        );
    }

    /// An entry that cannot be opened at all may be a good one: it is told, and stays for the
    /// next start.
    #[test]
    fn an_entry_that_cannot_be_opened_stays_for_the_next_start() {
        let journal = temp_dir("not-opened");
        let entry = journal.join("clip.json");
        // A folder cannot be read as a file on any system.
        std::fs::create_dir(&entry).expect("a folder");

        let restored = restore_all_in(&journal);

        assert_eq!(
            restored,
            [Restored::Ignored {
                kept: entry.clone()
            }]
        );
        assert!(entry.exists());
    }

    /// A journal whose entry for the clip could not be read at the start (a folder stands in its
    /// place) and can be read now.
    fn journal_with_an_unread_entry(dir: &Path, path: &Path) -> PathBuf {
        let journal = dir.join("recovery");
        let file = entry_file(&journal, path);
        std::fs::create_dir_all(&file).expect("a folder");
        assert!(matches!(
            restore_all_in(&journal).as_slice(),
            [Restored::Ignored { .. }]
        ));
        std::fs::remove_dir(&file).expect("remove");
        let json = serde_json::to_vec(&entry_for(path)).expect("json");
        std::fs::write(&file, json).expect("the earlier entry");
        journal
    }

    /// Edits of this run on the same clip.
    fn newer_entry(path: &Path) -> Entry {
        let mut snapshot = FileSnapshot::parse("clip.mp4");
        snapshot.set_comment("Newer".to_string());
        Entry::new(path, &snapshot).expect("entry")
    }

    /// The readable copy of the one entry in `recovery/kept`.
    fn kept_text(journal: &Path) -> String {
        let texts: Vec<PathBuf> = std::fs::read_dir(journal.join("kept"))
            .expect("kept")
            .map(|e| e.expect("entry").path())
            .filter(|p| p.extension().is_some_and(|e| e == "txt"))
            .collect();
        assert_eq!(texts.len(), 1, "{texts:?}");
        std::fs::read_to_string(&texts[0]).expect("text")
    }

    /// #847: the start said that this work is kept, so new edits of the clip do not replace it.
    #[test]
    fn an_unread_entry_is_set_aside_when_the_clip_is_edited_again() {
        let dir = temp_dir("unread-write");
        let path = clip(&dir);
        let journal = journal_with_an_unread_entry(&dir, &path);
        let newer = newer_entry(&path);

        write_in(&journal, &newer).expect("write");
        // The second write replaces this run's own entry, as ever.
        write_in(&journal, &newer).expect("write again");

        assert!(kept_text(&journal).contains("A note"));
        let written = std::fs::read(entry_file(&journal, &path)).expect("read");
        assert_eq!(parse_entry(&written), Some(newer));
    }

    /// #847: a save of the clip deletes its entry, but not the work of an earlier run.
    #[test]
    fn an_unread_entry_is_set_aside_when_the_clip_is_saved() {
        let dir = temp_dir("unread-remove");
        let path = clip(&dir);
        let journal = journal_with_an_unread_entry(&dir, &path);

        clip_written_in(&journal, &path, &path);
        remove_in(&journal, &path);

        assert!(kept_text(&journal).contains("A note"));
        assert!(!entry_file(&journal, &path).exists());
    }

    /// #847: an entry that was read, but could not be moved to `recovery/kept` at the start, is
    /// told as kept too.
    #[test]
    fn an_entry_that_could_not_be_moved_at_the_start_is_set_aside_later() {
        let dir = temp_dir("left-unmoved");
        let path = clip(&dir);
        let journal = dir.join("recovery");
        write_in(&journal, &entry_for(&path)).expect("write");
        std::fs::write(&path, b"another video").expect("change");
        // A file where the folder should be: nothing can be moved there.
        std::fs::write(journal.join("kept"), b"").expect("block");
        let file = entry_file(&journal, &path);
        match restore_all_in(&journal).as_slice() {
            [Restored::Kept { kept, .. }] => assert_eq!(*kept, file),
            other => panic!("{other:?}"),
        }
        std::fs::remove_file(journal.join("kept")).expect("unblock");

        write_in(&journal, &newer_entry(&path)).expect("write");

        assert!(kept_text(&journal).contains("A note"));
    }

    /// #847: while the entry cannot be moved, nothing takes its place.
    #[test]
    fn an_unread_entry_that_cannot_be_set_aside_is_not_replaced_or_deleted() {
        let dir = temp_dir("unread-held");
        let path = clip(&dir);
        let journal = journal_with_an_unread_entry(&dir, &path);
        let file = entry_file(&journal, &path);
        let before = std::fs::read(&file).expect("read");
        // A file where the folder should be: nothing can be moved there.
        std::fs::write(journal.join("kept"), b"").expect("block");
        let newer = newer_entry(&path);

        assert!(write_in(&journal, &newer).is_err());
        clip_written_in(&journal, &path, &path);
        remove_in(&journal, &path);
        assert_eq!(std::fs::read(&file).expect("read"), before);

        // Once it can be moved, the next write goes through.
        std::fs::remove_file(journal.join("kept")).expect("unblock");
        write_in(&journal, &newer).expect("write");
        assert!(kept_text(&journal).contains("A note"));
    }

    /// Save `comment` on the clip, as the app does when the clip is left.
    fn save_comment(path: &Path, comment: &str) {
        let mut snapshot = FileTagger::parse(path, &FolderInfo::default());
        snapshot.set_comment(comment.to_string());
        assert_eq!(snapshot.save_and_reparse(path).0.path, path);
    }

    /// #849: what counts is what the clip held when it was opened first in this run.
    #[test]
    fn a_clip_opened_again_is_compared_with_its_first_opening() {
        let dir = temp_dir("left-opened-again");
        let path = clip(&dir);
        let journal = journal_with_an_unread_entry(&dir, &path);

        clip_opened_in(&journal, &path);
        clip_written_in(&journal, &path, &path);
        assert!(!journal.join("kept").exists(), "only looked at");
        save_comment(&path, "Newer saved");
        clip_opened_in(&journal, &path);
        clip_written_in(&journal, &path, &path);

        assert!(kept_text(&journal).contains("A note"));
    }

    /// #849: a rename that changes only the capitals. Where they do not count (Windows, macOS) the
    /// old name still opens the clip, so the names are compared.
    #[test]
    fn a_rename_that_changes_only_capitals_sets_a_left_entry_aside() {
        let dir = temp_dir("left-capitals");
        let path = clip(&dir);
        let journal = journal_with_an_unread_entry(&dir, &path);
        clip_opened_in(&journal, &path);

        // The clip still opens under its old name here, as it does there.
        clip_written_in(&journal, &path, &path.with_file_name("Clip.mp4"));

        assert!(kept_text(&journal).contains("A note"));
    }

    /// #849: a clip whose comment cannot be read after the save counts as changed, as the comment
    /// would read as none.
    #[test]
    fn a_clip_that_cannot_be_read_after_its_save_counts_as_changed() {
        let dir = temp_dir("left-unreadable");
        let path = clip(&dir);
        let journal = journal_with_an_unread_entry(&dir, &path);
        clip_opened_in(&journal, &path);

        // A folder cannot be read as a file.
        std::fs::create_dir(crate::comment::comment_path(&path)).expect("a folder");
        clip_written_in(&journal, &path, &path);

        assert!(kept_text(&journal).contains("A note"));
    }

    /// #849: an entry that cannot be deleted after the clip was saved is not applied again. New
    /// work on the clip is.
    #[test]
    fn an_entry_that_cannot_be_deleted_is_marked_until_new_work_replaces_it() {
        let dir = temp_dir("not-deleted");
        let path = clip(&dir);
        let journal = dir.join("recovery");
        let file = entry_file(&journal, &path);
        // A folder cannot be deleted as a file.
        std::fs::create_dir_all(&file).expect("a folder");
        remove_in(&journal, &path);
        std::fs::remove_dir(&file).expect("remove");
        let json = serde_json::to_vec(&entry_for(&path)).expect("json");
        std::fs::write(&file, json).expect("the entry that stayed");

        assert!(matches!(
            restore_all_in(&journal).as_slice(),
            [Restored::Kept {
                why: KeptWhy::ClipChanged,
                ..
            }]
        ));

        mark_outdated(&file);
        write_in(&journal, &entry_for(&path)).expect("write");
        assert!(matches!(
            restore_all_in(&journal).as_slice(),
            [Restored::Applied { .. }]
        ));
    }

    /// #849: when the entry of a changed clip cannot be moved, no later start applies it.
    #[test]
    fn an_entry_older_than_a_save_is_not_applied_at_a_later_start() {
        let dir = temp_dir("left-outdated");
        let path = clip(&dir);
        let journal = journal_with_an_unread_entry(&dir, &path);
        let file = entry_file(&journal, &path);
        // A file where the folder should be: nothing can be moved there.
        std::fs::write(journal.join("kept"), b"").expect("block");
        clip_opened_in(&journal, &path);
        save_comment(&path, "Newer saved");
        clip_written_in(&journal, &path, &path);
        remove_in(&journal, &path);

        // Still blocked at the next start, free at the one after it.
        for blocked in [true, false] {
            if !blocked {
                std::fs::remove_file(journal.join("kept")).expect("unblock");
            }
            match restore_all_in(&journal).as_slice() {
                [Restored::Kept { kept, why, .. }] => {
                    assert_eq!((*kept == file, *why), (blocked, KeptWhy::ClipChanged));
                }
                other => panic!("{other:?}"),
            }
        }

        let held = clip_holds(&path).expect("the clip");
        assert_eq!(held.comment, "Newer saved");
        assert!(kept_text(&journal).contains("A note"));
        assert!(!outdated_mark(&file).exists());
    }

    /// #849: a mark goes with its entry, also a damaged one, and one without an entry is removed:
    /// it must not speak for later work on the clip.
    #[test]
    fn an_outdated_mark_does_not_outlive_its_entry() {
        for damaged in [None, Some(&b"{"[..])] {
            let dir = temp_dir(&format!("mark-{}", damaged.is_some()));
            let path = clip(&dir);
            let journal = dir.join("recovery");
            std::fs::create_dir_all(&journal).expect("journal");
            let file = entry_file(&journal, &path);
            if let Some(bytes) = damaged {
                std::fs::write(&file, bytes).expect("entry");
            }
            std::fs::write(outdated_mark(&file), b"").expect("mark");

            restore_all_in(&journal);

            assert!(!outdated_mark(&file).exists());
            write_in(&journal, &entry_for(&path)).expect("write");
            assert!(matches!(
                restore_all_in(&journal).as_slice(),
                [Restored::Applied { .. }]
            ));
        }
    }

    /// #847: an unread entry that is gone by now does not stop the journal of the clip.
    #[test]
    fn an_unread_entry_that_is_gone_is_not_waited_for() {
        let dir = temp_dir("unread-gone");
        let path = clip(&dir);
        let journal = journal_with_an_unread_entry(&dir, &path);
        std::fs::remove_file(entry_file(&journal, &path)).expect("remove");

        write_in(&journal, &entry_for(&path)).expect("write");

        assert!(entry_file(&journal, &path).is_file());
    }

    #[test]
    fn an_entry_compares_with_a_snapshot_without_touching_the_file() {
        let dir = temp_dir("same-state-as");
        let path = clip(&dir);
        let mut snapshot = FileSnapshot::parse("clip.mp4");
        snapshot.set_tags(["pick", "wide"]);
        snapshot.set_comment("A note".to_string());
        let mut marker = Marker::new(5_000);
        marker.name = "Lion".to_string();
        snapshot.set_markers(Some(vec![marker]));
        let entry = Entry::new(&path, &snapshot).expect("entry");
        // The clip is gone: a comparison that looked at it would fail.
        std::fs::remove_file(&path).expect("remove");
        assert!(entry.same_state_as(&snapshot));

        let mut other = snapshot.clone();
        other.set_tags(["pick"]);
        assert!(!entry.same_state_as(&other), "tags");
        let mut other = snapshot.clone();
        other.set_markers(None);
        assert!(!entry.same_state_as(&other), "markers");
        let mut other = snapshot.clone();
        let mut renamed = other.markers().expect("markers").to_vec();
        renamed[0].name = "Tiger".to_string();
        other.set_markers(Some(renamed));
        assert!(!entry.same_state_as(&other), "a marker's name");
    }

    #[test]
    fn an_entry_survives_the_journal_and_says_what_it_holds() {
        let dir = temp_dir("roundtrip");
        let path = clip(&dir);
        let entry = entry_for(&path);
        write_in(&dir.join("recovery"), &entry).expect("write");
        let file = entry_file(&dir.join("recovery"), &path);
        let back: Entry =
            serde_json::from_slice(&std::fs::read(file).expect("read")).expect("json");
        assert_eq!(back, entry);
        assert_eq!(
            entry.summary(),
            Summary {
                tags: 2,
                markers: 1,
                comment: true,
                in_out: false
            }
        );
        let snapshot = back.snapshot();
        assert_eq!(snapshot.tags(), ["pick", "wide"]);
        assert_eq!(snapshot.markers().map(<[Marker]>::len), Some(1));
        assert_eq!(
            snapshot.markers().expect("markers")[0].color,
            MarkerColor::Red
        );
    }

    #[test]
    fn a_second_write_replaces_the_first_and_leaves_no_temporary_file() {
        let dir = temp_dir("replace");
        let path = clip(&dir);
        let journal = dir.join("recovery");
        let mut entry = entry_for(&path);
        write_in(&journal, &entry).expect("write");
        entry.comment = "Newer".to_string();
        write_in(&journal, &entry).expect("write again");
        let files: Vec<_> = std::fs::read_dir(&journal)
            .expect("dir")
            .filter_map(Result::ok)
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(files.len(), 1, "{files:?}");
        assert!(files[0].ends_with(".json"));
        let back: Entry =
            serde_json::from_slice(&std::fs::read(entry_file(&journal, &path)).expect("read"))
                .expect("json");
        assert_eq!(back.comment, "Newer");
        remove_in(&journal, &path);
        assert!(!entry_file(&journal, &path).exists());
    }

    /// #813: edits made on a clip whose comment could not be read, applied after a crash: its
    /// comment and the markers in its video stay, and the typed text is told as applied.
    #[test]
    fn edits_of_an_unread_clip_leave_its_comment_and_markers() {
        use crate::metadata::{CommentStorage, InOutStorage, MetadataStorage};
        let _storage = crate::use_storage_on_this_thread(
            MetadataStorage {
                comment: CommentStorage::InVideo,
                in_out: InOutStorage::InVideo,
            },
            crate::MarkerStorage::Comment,
        );
        let dir = temp_dir("unread");
        for (name, added) in [
            ("none.mp4", Vec::new()),
            ("one.mp4", vec![Marker::new(5_000)]),
        ] {
            let path = dir.join(name);
            std::fs::write(&path, b"video").expect("clip");
            let read = || FileTagger::parse(&path, &crate::FolderInfo::default());
            let mut held = read();
            held.set_comment("Note".to_string());
            FileTagger::save(&held, &path);
            let in_video = [Marker::new(100)];
            FileTagger::save_markers(&path, &in_video, &Default::default()).expect("marker");
            let mut edits = FileSnapshot::parse(name);
            edits.set_unread(Unread {
                comment: true,
                points: true,
                markers: true,
            });
            let lines = crate::markers_into_comment("Typed", &added);
            edits.set_markers(Some(added));
            edits.set_comment("Typed".to_string());
            let journal = dir.join(format!("{name}-recovery"));
            write_in(&journal, &Entry::new(&path, &edits).expect("entry")).expect("write");

            let reports = restore_all_in(&journal);

            assert!(
                matches!(reports.as_slice(), [Restored::Applied { .. }]),
                "{reports:?}"
            );
            assert_eq!(read().comment(), format!("Note\n\n{lines}"));
            let after = FileTagger::load_markers(&path).expect("markers");
            assert_eq!(after.len(), 1, "{name}: the video's own stays");
        }
    }

    #[test]
    fn a_truncated_or_foreign_file_is_set_aside_not_a_crash() {
        let dir = temp_dir("truncated");
        let path = clip(&dir);
        let journal = dir.join("recovery");
        write_in(&journal, &entry_for(&path)).expect("write");
        let file = entry_file(&journal, &path);
        let bytes = std::fs::read(&file).expect("read");
        std::fs::write(&file, &bytes[..bytes.len() / 2]).expect("truncate");
        std::fs::write(journal.join("other.json"), b"{\"version\": 99}").expect("foreign");
        let reports = restore_all_in(&journal);
        assert_eq!(reports.len(), 2);
        assert!(reports
            .iter()
            .all(|r| matches!(r, Restored::Ignored { .. })));
        assert_eq!(
            std::fs::read_dir(journal.join("kept"))
                .expect("kept")
                .count(),
            2
        );
        assert!(restore_all_in(&journal).is_empty(), "nothing left to read");
    }

    #[test]
    fn a_clip_changed_since_is_not_overwritten_and_the_entry_is_kept() {
        let dir = temp_dir("changed");
        let path = clip(&dir);
        let journal = dir.join("recovery");
        write_in(&journal, &entry_for(&path)).expect("write");
        std::fs::write(&path, b"another video entirely").expect("change the clip");
        let reports = restore_all_in(&journal);
        assert_eq!(reports.len(), 1);
        match &reports[0] {
            Restored::Kept { kept, why, .. } => {
                assert!(kept.exists(), "the entry is kept");
                assert!(kept.with_extension("txt").exists(), "with a readable copy");
                assert_eq!(*why, KeptWhy::ClipChanged);
                let text = std::fs::read_to_string(kept.with_extension("txt")).expect("text");
                assert!(
                    text.contains("pick, wide") && text.contains("A note"),
                    "{text}"
                );
            }
            other => panic!("{other:?}"),
        }
        assert_eq!(
            std::fs::read(&path).expect("clip"),
            b"another video entirely"
        );
    }

    #[test]
    fn a_clip_that_is_gone_keeps_its_entry() {
        let dir = temp_dir("gone");
        let path = clip(&dir);
        let journal = dir.join("recovery");
        write_in(&journal, &entry_for(&path)).expect("write");
        std::fs::remove_file(&path).expect("remove");
        assert!(matches!(
            restore_all_in(&journal).as_slice(),
            [Restored::Kept { .. }]
        ));
    }

    #[test]
    fn an_unchanged_clip_gets_its_edits_and_the_entry_goes() {
        let dir = temp_dir("applied");
        let path = clip(&dir);
        let journal = dir.join("recovery");
        write_in(&journal, &entry_for(&path)).expect("write");
        let reports = restore_all_in(&journal);
        match reports.as_slice() {
            [Restored::Applied { summary, .. }] => {
                assert_eq!(summary.tags, 2);
                assert_eq!(summary.markers, 1);
            }
            other => panic!("{other:?}"),
        }
        assert!(
            !entry_file(&journal, &path).exists(),
            "a restored entry is gone"
        );
    }

    /// #377: a run that stopped after the video was renamed and before its sidecars followed
    /// has them moved at the next start, and forgets the intent.
    #[test]
    fn a_rename_cut_in_two_by_a_crash_is_finished_at_the_next_start() {
        let dir = temp_dir("rename-cut");
        let from = clip(&dir);
        let to = dir.join("pick.clip.mp4");
        let journal = dir.join("recovery");
        std::fs::write(crate::comment::comment_path(&from), "A note").expect("comment");
        std::fs::write(dir.join("clip.srt"), "1").expect("srt");
        // The crash: the intent is written and the video renamed, nothing more.
        assert!(write_intent(&journal, &from, &to, false).is_some());
        std::fs::rename(&from, &to).expect("rename");

        assert!(restore_all_in(&journal).is_empty());

        assert_eq!(
            std::fs::read_to_string(crate::comment::comment_path(&to)).expect("comment moved"),
            "A note"
        );
        assert!(dir.join("pick.clip.srt").exists(), "the subtitles follow");
        assert!(!crate::comment::comment_path(&from).exists());
        assert!(!dir.join("clip.srt").exists());
        assert_eq!(
            std::fs::read_dir(renames_dir(&journal))
                .expect("dir")
                .count(),
            0,
            "the intent is gone"
        );
    }

    /// The journal entry made on the old name is applied to the clip under its new one, not
    /// kept aside as "clip gone".
    #[test]
    fn an_entry_made_before_a_cut_rename_finds_its_clip() {
        let dir = temp_dir("rename-cut-entry");
        let from = clip(&dir);
        // The name the entry wants, which the cut save gave the clip.
        let to = dir.join("pick.wide.clip.mp4");
        let journal = dir.join("recovery");
        write_in(&journal, &entry_for(&from)).expect("write");
        assert!(write_intent(&journal, &from, &to, false).is_some());
        std::fs::rename(&from, &to).expect("rename");

        match restore_all_in(&journal).as_slice() {
            // Before #377 it was kept aside as `ClipGone`.
            [Restored::Applied { path, .. }] => assert_eq!(path, &to),
            other => panic!("{other:?}"),
        }
    }

    /// #642: the cut save gave the clip a name spelled another way than it builds now (a typed
    /// `pick. wide. clip.mp4`, saved as typed): it is the name the entry wants, so it applies.
    #[test]
    fn an_entry_made_before_a_cut_rename_to_a_kept_spelling_finds_its_clip() {
        let dir = temp_dir("rename-cut-entry-spelled");
        let from = clip(&dir);
        let to = dir.join("pick. wide. clip.mp4");
        let journal = dir.join("recovery");
        write_in(&journal, &entry_for(&from)).expect("write");
        assert!(write_intent(&journal, &from, &to, false).is_some());
        std::fs::rename(&from, &to).expect("rename");

        match restore_all_in(&journal).as_slice() {
            [Restored::Applied { path, .. }] => assert_eq!(path, &to),
            other => panic!("{other:?}"),
        }
    }

    /// The save renamed the clip after newer edits than the entry holds (a tag added within the
    /// second before leaving it): the entry is kept aside, never renaming the clip back.
    #[test]
    fn an_entry_wanting_another_name_than_the_cut_save_is_kept_aside() {
        let dir = temp_dir("rename-cut-entry-older");
        let from = clip(&dir);
        let to = dir.join("pick.wide.extra.clip.mp4");
        let journal = dir.join("recovery");
        write_in(&journal, &entry_for(&from)).expect("write");
        assert!(write_intent(&journal, &from, &to, false).is_some());
        std::fs::rename(&from, &to).expect("rename");

        match restore_all_in(&journal).as_slice() {
            [Restored::Kept {
                clip,
                why: KeptWhy::ClipChanged,
                ..
            }] => assert_eq!(clip, &to),
            other => panic!("{other:?}"),
        }
        assert!(to.exists());
    }

    /// The cut save had put the comment into the video: an old comment text file left under the
    /// old name is deleted, as the save would have, not moved over the newer comment.
    #[test]
    fn a_comment_file_the_cut_save_replaced_is_not_brought_back() {
        let dir = temp_dir("rename-cut-comment-in-video");
        let from = clip(&dir);
        let to = dir.join("pick.clip.mp4");
        let journal = dir.join("recovery");
        std::fs::write(crate::comment::comment_path(&from), "Old note").expect("comment");
        std::fs::write(dir.join("clip.srt"), "1").expect("srt");
        assert!(write_intent(&journal, &from, &to, true).is_some());
        std::fs::rename(&from, &to).expect("rename");

        restore_all_in(&journal);

        assert!(!crate::comment::comment_path(&to).exists());
        assert!(!crate::comment::comment_path(&from).exists());
        assert!(dir.join("pick.clip.srt").exists(), "the subtitles follow");
    }

    /// An intent whose rename never happened (the video still has its old name) moves nothing.
    #[test]
    fn an_intent_without_its_rename_moves_nothing() {
        let dir = temp_dir("rename-not-started");
        let from = clip(&dir);
        let to = dir.join("pick.clip.mp4");
        let journal = dir.join("recovery");
        std::fs::write(crate::comment::comment_path(&from), "A note").expect("comment");
        assert!(write_intent(&journal, &from, &to, false).is_some());
        std::fs::write(renames_dir(&journal).join("y.json.tmp"), b"half").expect("temporary");

        assert!(restore_all_in(&journal).is_empty());

        assert!(from.exists() && !to.exists());
        assert!(crate::comment::comment_path(&from).exists());
        assert!(!crate::comment::comment_path(&to).exists());
        assert_eq!(
            std::fs::read_dir(renames_dir(&journal))
                .expect("dir")
                .count(),
            0
        );
    }

    /// A comment already under the new name is never replaced by the one left behind.
    #[test]
    fn finishing_a_rename_never_replaces_a_comment() {
        let dir = temp_dir("rename-cut-comment-taken");
        let from = clip(&dir);
        let to = dir.join("pick.clip.mp4");
        let journal = dir.join("recovery");
        std::fs::write(crate::comment::comment_path(&from), "old").expect("comment");
        assert!(write_intent(&journal, &from, &to, false).is_some());
        std::fs::rename(&from, &to).expect("rename");
        std::fs::write(crate::comment::comment_path(&to), "new").expect("comment");
        std::fs::write(dir.join("clip.srt"), "1").expect("srt");

        restore_all_in(&journal);

        assert_eq!(
            std::fs::read_to_string(crate::comment::comment_path(&to)).expect("comment"),
            "new"
        );
        assert!(crate::comment::comment_path(&from).exists());
        assert!(
            dir.join("pick.clip.srt").exists(),
            "the subtitles still follow"
        );
    }

    /// With the comment kept in the video, the save writes it there before the rename, so the
    /// clip changed since the entry was made: the save may hold newer edits than the entry, so
    /// the entry is kept aside (as after a crash without a rename), never applied over them.
    #[test]
    fn an_entry_older_than_what_the_cut_save_wrote_is_kept_aside() {
        let dir = temp_dir("rename-cut-xmp");
        let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/tiny.mov");
        let from = dir.join("clip.mov");
        std::fs::copy(fixture, &from).expect("copy");
        let journal = dir.join("recovery");
        let mut snapshot = FileSnapshot::parse("clip.mov");
        snapshot.set_tags(["pick"]);
        snapshot.set_comment("A note written before the crash".to_string());
        write_in(&journal, &Entry::new(&from, &snapshot).expect("entry")).expect("write");
        // The save: the metadata into the video first, then the rename the crash cut.
        let size_before = std::fs::metadata(&from).expect("clip").len();
        crate::metadata::save_to_xmp(
            &from,
            &snapshot,
            crate::metadata::MetadataStorage::default(),
        );
        assert_ne!(std::fs::metadata(&from).expect("clip").len(), size_before);
        let to = dir.join("pick.clip.mov");
        assert!(write_intent(&journal, &from, &to, false).is_some());
        std::fs::rename(&from, &to).expect("rename");

        let reports = restore_all_in(&journal);
        assert!(
            matches!(
                reports.as_slice(),
                [Restored::Kept {
                    why: KeptWhy::ClipChanged,
                    ..
                }]
            ),
            "{reports:?}"
        );
    }

    /// The clip's folder cannot be reached (a drive not mounted yet): the intent waits for a
    /// start that can reach it. A folder that is there but holds neither name drops it.
    #[test]
    fn a_rename_on_a_drive_not_mounted_waits() {
        let root = temp_dir("rename-unmounted");
        let dir = root.join("drive");
        std::fs::create_dir_all(&dir).expect("drive");
        let from = clip(&dir);
        let to = dir.join("pick.clip.mp4");
        let journal = root.join("recovery");
        std::fs::write(crate::comment::comment_path(&from), "A note").expect("comment");
        assert!(write_intent(&journal, &from, &to, false).is_some());
        std::fs::rename(&from, &to).expect("rename");
        // "Unmount" it.
        let away = root.join("away");
        std::fs::rename(&dir, &away).expect("unmount");

        restore_all_in(&journal);
        let intents = || {
            std::fs::read_dir(renames_dir(&journal))
                .expect("dir")
                .count()
        };
        assert_eq!(intents(), 1, "the intent is kept");

        std::fs::rename(&away, &dir).expect("mount");
        restore_all_in(&journal);
        assert!(crate::comment::comment_path(&to).exists(), "finished later");
        assert_eq!(intents(), 0);

        // The clip deleted after the crash: nothing to wait for.
        assert!(write_intent(&journal, &to, &dir.join("x.mp4"), false).is_some());
        std::fs::remove_file(&to).expect("delete");
        restore_all_in(&journal);
        assert_eq!(intents(), 0);
    }

    /// Another file under the new name (the renamed clip went on to another name meanwhile and
    /// another clip took this one) never gets the old name's sidecars.
    #[test]
    fn a_stale_intent_moves_nothing_onto_another_clip() {
        let dir = temp_dir("rename-stale");
        let from = clip(&dir);
        let to = dir.join("pick.clip.mp4");
        let journal = dir.join("recovery");
        assert!(write_intent(&journal, &from, &to, false).is_some());
        std::fs::remove_file(&from).expect("gone");
        std::fs::write(&to, b"another, longer clip").expect("another clip");
        std::fs::write(dir.join("clip.srt"), "1").expect("srt");

        restore_all_in(&journal);

        assert!(dir.join("clip.srt").exists());
        assert!(!dir.join("pick.clip.srt").exists());
        assert_eq!(
            std::fs::read_dir(renames_dir(&journal))
                .expect("dir")
                .count(),
            0
        );
    }

    /// A rename that only changes the case is done when the folder lists the new spelling and not
    /// the old one; on Windows and macOS the old spelling still "exists" as the same file.
    #[test]
    fn a_case_change_is_done_when_the_folder_lists_only_the_new_spelling() {
        let dir = temp_dir("rename-case");
        let (old, new) = (dir.join("Clip.MOV"), dir.join("Clip.mov"));
        std::fs::write(&new, b"video").expect("clip");
        assert!(case_change_done(&old, &new));
        assert!(!case_change_done(&dir.join("Other.MOV"), &new));
        if std::fs::write(&old, b"another").is_ok()
            && std::fs::read_dir(&dir).expect("dir").count() == 2
        {
            // A case-sensitive file system with both: two clips, not a rename.
            assert!(!case_change_done(&old, &new));
        }
    }

    /// #415: with the comment in the video, an old comment text file never reaches the new name,
    /// even when the run stops right after the sidecars moved (before the save deletes it).
    #[test]
    fn a_comment_file_the_save_replaced_never_follows_the_clip() {
        let dir = temp_dir("rename-comment-in-video");
        let from = clip(&dir);
        let to = dir.join("pick.clip.mp4");
        let journal = dir.join("recovery");
        std::fs::write(crate::comment::comment_path(&from), "Old note").expect("comment");
        std::fs::write(dir.join("clip.srt"), "1").expect("srt");

        rename_clip_in(&journal, &from, &to, true).expect("rename");

        assert!(!crate::comment::comment_path(&to).exists());
        assert!(!crate::comment::comment_path(&from).exists());
        assert!(dir.join("pick.clip.srt").exists(), "the subtitles follow");
    }

    /// #622: a side file another program holds open sends everything back: the video and the
    /// files that had moved are under the old name again, the rename is refused, and no intent
    /// is left.
    #[test]
    fn a_held_side_file_sends_the_rename_back() {
        let dir = temp_dir("rename-held");
        let from = clip(&dir);
        let to = dir.join("pick.clip.mp4");
        let journal = dir.join("recovery");
        std::fs::write(crate::comment::comment_path(&from), "A note").expect("comment");
        std::fs::write(dir.join("clip.srt"), "1").expect("srt");
        crate::tags::hold_on_this_thread(&dir.join("clip.srt"));

        assert!(rename_clip_in(&journal, &from, &to, false).is_err());

        assert!(from.exists() && !to.exists());
        assert!(crate::comment::comment_path(&from).exists(), "moved back");
        assert!(!crate::comment::comment_path(&to).exists());
        assert!(dir.join("clip.srt").exists());
        assert_eq!(
            std::fs::read_dir(renames_dir(&journal)).map_or(0, |d| d.count()),
            0
        );
    }

    /// #622: finishing an earlier rename at start keeps its intent while a side file is still
    /// held, so a later start moves it.
    #[test]
    fn finishing_a_rename_waits_for_a_held_side_file() {
        let dir = temp_dir("finish-held");
        let from = clip(&dir);
        let to = dir.join("pick.clip.mp4");
        let journal = dir.join("recovery");
        std::fs::write(dir.join("clip.srt"), "1").expect("srt");
        let intent = write_intent(&journal, &from, &to, false).expect("intent");
        std::fs::rename(&from, &to).expect("the video moved before a crash");
        crate::tags::hold_on_this_thread(&dir.join("clip.srt"));

        let renamed = finish_renames_in(&journal);
        assert_eq!(renamed.len(), 1, "the journal follows the renamed video");
        assert!(intent.exists(), "kept for the next start");
        assert!(dir.join("clip.srt").exists());
    }

    /// #837: an intent that cannot be read for a moment is a good one, and its rename is finished.
    #[cfg(windows)]
    #[test]
    fn an_intent_that_cannot_be_read_for_a_moment_is_still_finished() {
        let dir = temp_dir("intent-held");
        let from = clip(&dir);
        let to = dir.join("pick.clip.mp4");
        let journal = dir.join("recovery");
        std::fs::write(dir.join("clip.srt"), "1").expect("srt");
        let intent = write_intent(&journal, &from, &to, false).expect("intent");
        std::fs::rename(&from, &to).expect("the video moved before a crash");
        let other_program = crate::test_support::hold_for_a_moment(&intent, false);

        let renamed = finish_renames_in(&journal);

        other_program.join().expect("other program");
        assert_eq!(renamed.len(), 1);
        assert!(dir.join("pick.clip.srt").exists());
    }

    /// #837: an intent that cannot be opened at all may be a good one: it stays for the next start.
    /// A damaged one is dropped.
    #[test]
    fn an_intent_that_cannot_be_opened_stays_for_the_next_start() {
        let journal = temp_dir("intent-not-opened");
        let intents = renames_dir(&journal);
        let (held, damaged) = (intents.join("held.json"), intents.join("damaged.json"));
        // A folder cannot be read as a file on any system.
        std::fs::create_dir_all(&held).expect("a folder");
        std::fs::write(&damaged, "{").expect("damaged");

        assert!(finish_renames_in(&journal).is_empty());

        assert!(held.exists());
        assert!(!damaged.exists());
    }

    /// #622: when the video cannot go back either, the files that followed stay with it under the
    /// new name, only the held one waits under the old name, and the intent stays for the next
    /// start.
    #[test]
    fn a_video_that_cannot_go_back_keeps_the_files_that_followed() {
        let dir = temp_dir("rename-held-both");
        let from = clip(&dir);
        let to = dir.join("pick.clip.mp4");
        let journal = dir.join("recovery");
        std::fs::write(crate::comment::comment_path(&from), "A note").expect("comment");
        std::fs::write(dir.join("clip.srt"), "1").expect("srt");
        crate::tags::hold_on_this_thread(&dir.join("clip.srt"));
        crate::tags::hold_on_this_thread(&to);

        assert!(rename_clip_in(&journal, &from, &to, false).is_ok());

        assert!(to.exists() && !from.exists());
        assert!(crate::comment::comment_path(&to).exists(), "followed it");
        assert!(dir.join("clip.srt").exists(), "the held one waits");
        assert_eq!(
            std::fs::read_dir(renames_dir(&journal)).map_or(0, |d| d.count()),
            1,
            "the intent stays"
        );
    }

    /// #622: a file that went along and cannot come back sends the video forward again to it, so
    /// nothing is left alone under the new name; the intent stays for the held one.
    #[test]
    fn a_file_that_cannot_come_back_takes_the_video_forward_again() {
        let dir = temp_dir("rename-held-back");
        let from = clip(&dir);
        let to = dir.join("pick.clip.mp4");
        let journal = dir.join("recovery");
        std::fs::write(crate::comment::comment_path(&from), "A note").expect("comment");
        std::fs::write(dir.join("clip.srt"), "1").expect("srt");
        crate::tags::hold_on_this_thread(&dir.join("clip.srt"));
        crate::tags::hold_on_this_thread(&crate::comment::comment_path(&to));

        assert!(rename_clip_in(&journal, &from, &to, false).is_ok());

        assert!(to.exists() && !from.exists());
        assert!(crate::comment::comment_path(&to).exists());
        assert!(dir.join("clip.srt").exists(), "the held one waits");
        assert_eq!(
            std::fs::read_dir(renames_dir(&journal)).map_or(0, |d| d.count()),
            1
        );
    }

    /// A whole rename moves the video and its sidecars and leaves no intent behind; a failed
    /// one changes nothing and leaves none either.
    #[test]
    fn a_whole_rename_leaves_no_intent() {
        let dir = temp_dir("rename-whole");
        let from = clip(&dir);
        let to = dir.join("pick.clip.mp4");
        let journal = dir.join("recovery");
        std::fs::write(crate::comment::comment_path(&from), "A note").expect("comment");

        rename_clip_in(&journal, &from, &to, false).expect("rename");
        assert!(to.exists() && crate::comment::comment_path(&to).exists());
        assert!(!from.exists() && !crate::comment::comment_path(&from).exists());

        assert!(rename_clip_in(
            &journal,
            &dir.join("missing.mp4"),
            &dir.join("x.mp4"),
            false
        )
        .is_err());
        assert_eq!(
            std::fs::read_dir(renames_dir(&journal))
                .expect("dir")
                .count(),
            0
        );
    }

    /// #647: a save of a typed name that only changes the spacing after the tags is saved only
    /// when the clip reads back under that name; the old spelling keeps the journal's entry.
    #[test]
    fn a_spacing_only_rename_is_saved_only_under_the_new_spelling() {
        let wanted = FileSnapshot::parse("Food.Goat.clip.mp4");
        let old_name = FileSnapshot::parse("Food. Goat. clip.mp4");
        assert!(!saved_what_was_wanted(&wanted, &old_name, false));
        let renamed = FileSnapshot::parse("Food.Goat.clip.mp4");
        assert!(saved_what_was_wanted(&wanted, &renamed, false));
        // A clip nobody changed is saved under its own spelling.
        let kept = FileSnapshot::parse("Food. Goat. clip.mp4");
        assert!(saved_what_was_wanted(&kept, &old_name, false));
        // A snapshot read without a name is taken as saved under it.
        let mut nameless = FileSnapshot::parse("Food. Goat. clip.mp4");
        nameless.set_initial_file_name("");
        assert!(saved_under_wanted_name(&wanted, &nameless));
    }

    /// #440: the journal and the #425 note agree on what was saved: tidied spacing and control
    /// characters are the comment saved, and a comment of only control characters that reads back
    /// empty is not lost.
    #[test]
    fn a_tidied_comment_is_saved_for_the_journal_and_not_lost() {
        let with = |comment: &str| {
            let mut snapshot = FileSnapshot::parse("clip.mp4");
            snapshot.set_comment(comment.to_string());
            snapshot
        };
        let wanted = with("Note  \r\n\r\n\r\nAI: ctl\u{b}x");
        let saved = with("Note\n\nAI: ctl x");
        assert!(saved_what_was_wanted(&wanted, &saved, true));
        assert!(!comment_or_points_not_saved(&wanted, &saved, false));
        assert!(!comment_not_saved(
            &with("\0 \u{1}"),
            &with(""),
            Path::new(NO_CLIP)
        ));
        assert!(saved_what_was_wanted(&with("\0 \u{1}"), &with(""), true));
        assert!(comment_not_saved(
            &with("Note"),
            &with(""),
            Path::new(NO_CLIP)
        ));
        assert!(!saved_what_was_wanted(&with("Note"), &with("Other"), true));
    }

    /// #448: points kept in the video are not compared for the journal (an in point at 0 s reads
    /// back as none), points kept in the comment are.
    #[test]
    fn edge_points_kept_in_the_video_are_saved_for_the_journal() {
        let mut wanted = FileSnapshot::parse("clip.mp4");
        wanted.set_segment_start(Some(0.0));
        wanted.set_segment_end(Some(5.0));
        let mut read_back = FileSnapshot::parse("clip.mp4");
        read_back.set_segment_end(Some(5.0));
        assert!(saved_what_was_wanted(&wanted, &read_back, false));
        assert!(!saved_what_was_wanted(&wanted, &read_back, true));
    }

    /// #442: a typed `In/Out:` line counts as saved when its points read back, and is told when
    /// they did not (a read-only comment file kept the old ones, also when those were the set
    /// ones).
    #[test]
    fn typed_points_are_told_only_when_they_did_not_read_back() {
        let mut typed_saved = FileSnapshot::parse("clip.mp4");
        typed_saved.set_comment("Note".to_string());
        typed_saved.set_segment_start(Some(1.0));
        let mut typed_wanted = typed_saved.clone();
        typed_wanted.set_comment("Note\nIn/Out: 00:00:01.000 – end".to_string());
        assert!(!comment_or_points_not_saved(
            &typed_wanted,
            &typed_saved,
            true
        ));
        let mut old = FileSnapshot::parse("clip.mp4");
        old.set_comment("Note".to_string());
        assert!(comment_or_points_not_saved(&typed_wanted, &old, true));
        old.set_segment_start(Some(2.0));
        typed_wanted.set_segment_start(Some(2.0));
        assert!(comment_or_points_not_saved(&typed_wanted, &old, true));
    }

    /// #441: a NUL the video stored as a space counts as saved, so the journal entry goes.
    #[test]
    fn a_nul_stored_as_a_space_is_saved() {
        let with = |comment: &str| {
            let mut snapshot = FileSnapshot::parse("clip.mp4");
            snapshot.set_comment(comment.to_string());
            snapshot
        };
        assert!(saved_what_was_wanted(&with("a\0b"), &with("a b"), true));
        assert!(saved_what_was_wanted(&with("abc\0"), &with("abc"), true));
        assert!(!saved_what_was_wanted(&with("a\0b"), &with("ab"), true));
    }

    /// #416: only a comment the editor wrote that reads back empty is lost; one still loading,
    /// only whitespace, or only an `In/Out:` line (read back as the points) is not.
    #[test]
    fn a_lost_comment_is_one_that_had_text_and_reads_back_empty() {
        let with = |comment: &str| {
            let mut snapshot = FileSnapshot::parse("clip.mp4");
            snapshot.set_comment(comment.to_string());
            snapshot
        };
        let empty = with("");
        assert!(comment_not_saved(
            &with("A note"),
            &empty,
            Path::new(NO_CLIP)
        ));
        assert!(!comment_not_saved(
            &with("A note"),
            &with("A note"),
            Path::new(NO_CLIP)
        ));
        assert!(!comment_not_saved(
            &with("  \n "),
            &empty,
            Path::new(NO_CLIP)
        ));
        assert!(!comment_not_saved(
            &with("In/Out: 00:00:00.050 – end"),
            &empty,
            Path::new(NO_CLIP)
        ));
        let mut loading = with("A note");
        loading.set_comment_loading(true);
        assert!(!comment_not_saved(&loading, &empty, Path::new(NO_CLIP)));
        assert!(!comment_not_saved(
            &with("A note"),
            &loading,
            Path::new(NO_CLIP)
        ));
    }

    /// #425: a comment or in/out points that read back other than wanted (the old ones a
    /// read-only `.comment.txt` kept) are told; what a save tidies (line endings, spaces at line
    /// ends, extra blank lines), a comment whose `In/Out:` line read back as the points, points
    /// kept in the video, and a comment not read yet are not.
    #[test]
    fn a_comment_or_points_read_back_other_than_wanted_are_told() {
        let with = |comment: &str| {
            let mut snapshot = FileSnapshot::parse("clip.mp4");
            snapshot.set_comment(comment.to_string());
            snapshot
        };
        assert!(comment_or_points_not_saved(
            &with("New note"),
            &with("Old note"),
            true
        ));
        assert!(comment_or_points_not_saved(
            &with("New note"),
            &with("Old note"),
            false
        ));
        assert!(!comment_or_points_not_saved(
            &with("A note  \r\n\r\n\r\nAI: A walk.\r\n"),
            &with("A note\n\nAI: A walk."),
            true
        ));
        assert!(
            !comment_or_points_not_saved(&with("ctl\u{b}x\u{c}y"), &with("ctl x y"), false),
            "the video stores control characters as spaces"
        );
        let mut points = with("A note");
        points.set_segment_start(Some(1.0));
        points.set_segment_end(Some(4.0));
        assert!(comment_or_points_not_saved(&points, &with("A note"), true));
        assert!(!comment_or_points_not_saved(&points, &points.clone(), true));
        assert!(
            !comment_or_points_not_saved(&points, &with("A note"), false),
            "points kept in the video may read back other than set"
        );
        let mut read_back = with("A note");
        read_back.set_segment_start(Some(0.05));
        assert!(!comment_or_points_not_saved(
            &with("A note\nIn/Out: 00:00:00.050 – end"),
            &read_back,
            true
        ));
        let mut typed_and_set = with("A note\nIn/Out: 00:00:00.050 – end");
        typed_and_set.set_segment_start(Some(2.0));
        assert!(
            !comment_or_points_not_saved(&typed_and_set, &read_back, true),
            "the typed line is what reads back, whatever points were set"
        );
        assert!(
            comment_or_points_not_saved(
                &with("Note\nIn/Out: 00:00:01.000 – end"),
                &with("Note"),
                true
            ),
            "a typed line the read-only file did not take"
        );
        let mut loading = with("New note");
        loading.set_comment_loading(true);
        assert!(!comment_or_points_not_saved(
            &loading,
            &with("Old note"),
            true
        ));
        assert!(!comment_or_points_not_saved(
            &with("Old note"),
            &loading,
            true
        ));
    }

    #[test]
    fn only_one_instance_holds_the_journal() {
        let dir = temp_dir("lock");
        let first = InstanceLock::acquire_in(&dir).expect("the first instance");
        assert!(
            InstanceLock::acquire_in(&dir).is_none(),
            "a second one must not restore"
        );
        drop(first);
        assert!(InstanceLock::acquire_in(&dir).is_some(), "free again");
    }

    #[test]
    fn a_clip_kept_twice_keeps_both_and_stale_temporary_files_go() {
        let dir = temp_dir("kept-twice");
        let path = clip(&dir);
        let journal = dir.join("recovery");
        for _ in 0..2 {
            write_in(&journal, &entry_for(&path)).expect("write");
            std::fs::write(&path, format!("changed {}", rand_suffix())).expect("change");
            std::fs::write(journal.join("x.json.tmp"), b"half").expect("temporary");
            assert!(matches!(
                restore_all_in(&journal).as_slice(),
                [Restored::Kept { .. }]
            ));
            // The next crash is on the changed clip as it is now.
            std::fs::write(&path, b"video").expect("back");
        }
        let kept: Vec<_> = std::fs::read_dir(journal.join("kept"))
            .expect("kept")
            .filter_map(Result::ok)
            .filter(|e| e.path().extension().is_some_and(|x| x == "json"))
            .collect();
        assert_eq!(kept.len(), 2, "the first one is not overwritten");
        assert!(!journal.join("x.json.tmp").exists());
    }

    /// Where the child of the kill test finds its clip and journal folder (set by the parent).
    const KILL_DIR: &str = "FRENAME_RECOVERY_KILL_TEST_DIR";

    /// The child of `a_process_killed_while_editing_loses_nothing_the_journal_held`: it journals
    /// two states of a clip, starts a third write and dies with `abort` in the middle of it, as
    /// a kill or a crash would. Without the variable (a normal test run) it does nothing.
    #[test]
    fn kill_test_child() {
        let Some(dir) = std::env::var_os(KILL_DIR).map(PathBuf::from) else {
            return;
        };
        let path = dir.join("clip.mp4");
        let journal = dir.join("recovery");
        write_in(&journal, &entry_for(&path)).expect("first write");
        let mut snapshot = FileSnapshot::parse("clip.mp4");
        snapshot.set_tags(["pick", "wide", "late"]);
        write_in(&journal, &Entry::new(&path, &snapshot).expect("entry")).expect("second write");
        // The third write is cut short: only its temporary file exists.
        std::fs::write(
            entry_file(&journal, &path).with_extension("json.tmp"),
            b"{\"ver",
        )
        .expect("temporary");
        std::process::abort();
    }

    #[test]
    fn a_process_killed_while_editing_loses_nothing_the_journal_held() {
        let dir = temp_dir("killed");
        let path = clip(&dir);
        let journal = dir.join("recovery");
        let status = std::process::Command::new(std::env::current_exe().expect("test binary"))
            .args([
                "--exact",
                "recovery::tests::kill_test_child",
                "--test-threads=1",
            ])
            .env(KILL_DIR, &dir)
            .status()
            .expect("the child starts");
        assert!(
            !status.success(),
            "the child died instead of ending: {status:?}"
        );
        assert!(
            entry_file(&journal, &path).exists(),
            "the entry written before the kill is on disk"
        );
        match restore_all_in(&journal).as_slice() {
            [Restored::Applied { summary, .. }] => {
                assert_eq!(summary.tags, 3, "the last whole entry, not the first");
            }
            other => panic!("{other:?}"),
        }
        assert!(
            std::fs::read_dir(&journal).expect("journal").all(|e| e
                .expect("entry")
                .path()
                .extension()
                .is_none_or(|x| x != "tmp")),
            "the cut-short write left nothing behind"
        );
    }

    fn rand_suffix() -> u128 {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos())
    }

    #[test]
    fn a_save_that_did_not_take_is_told_from_one_that_did() {
        let mut wanted = FileSnapshot::parse("pick.clip.mp4");
        wanted.set_comment("A note".to_string());
        wanted.set_segment_start(Some(1.5));
        assert!(saved_what_was_wanted(&wanted, &wanted.clone(), true));
        let mut no_comment = wanted.clone();
        no_comment.set_comment(String::new());
        assert!(
            !saved_what_was_wanted(&wanted, &no_comment, true),
            "the comment did not get written"
        );
        let mut no_point = wanted.clone();
        no_point.set_segment_start(None);
        assert!(
            !saved_what_was_wanted(&wanted, &no_point, true),
            "the in point did not get written"
        );
        let mut milliseconds = wanted.clone();
        milliseconds.set_segment_start(Some(1.5004));
        assert!(saved_what_was_wanted(&wanted, &milliseconds, true));
        let other_name = FileSnapshot::parse("clip.mp4");
        assert!(
            !saved_what_was_wanted(&wanted, &other_name, true),
            "the tag did not get written"
        );
    }
}
