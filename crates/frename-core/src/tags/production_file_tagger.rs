//! Production FileTagger: renames files on disk.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use super::file_snapshot::FileSnapshot;
use super::file_tagger_backend::{FileTaggerBackend, Saved};
use super::screenshot::Screenshot;
use super::FolderInfo;
use crate::markers::Marker;
use crate::metadata::{
    self, CommentStorage, InOutStorage, MarkersError, MetadataMove, MetadataStorage, Rotation,
    RotationError, XmpSource,
};

pub struct ProductionFileTagger;

/// Parsing with XMP storage for both reads both homes: the text file and the in/out line
/// first, XMP where they are empty.
const BOTH_HOMES: MetadataStorage = MetadataStorage {
    comment: CommentStorage::InVideo,
    in_out: InOutStorage::InVideo,
};

// ---------------------------------------------------------------------------
// Sidecar path helpers (private)
// ---------------------------------------------------------------------------

pub(crate) fn screenshot_path(file_path: &Path, position_ms: u64) -> PathBuf {
    let file_name = file_path.file_name().and_then(|n| n.to_str()).unwrap_or("");
    let time_str = Screenshot::new(position_ms).format_time();
    let sidecar_name = format!("{}.snap.{}.jpg", file_name, time_str);
    file_path
        .parent()
        .unwrap_or(Path::new("."))
        .join(sidecar_name)
}

/// Positions (ms) of the screenshots saved for the clip at `file_path`: the files named
/// `<clip file name>.snap.<time>.jpg` next to it (in any case on Windows and macOS, see
/// [`strip_prefix_as_the_file_system`]). A longer clip name that merely starts with this one
/// (`foo.mp4.bak.snap.…`) is not matched.
pub(crate) fn screenshot_positions(file_path: &Path) -> Vec<u64> {
    let Some(name) = file_path.file_name().and_then(|n| n.to_str()) else {
        return Vec::new();
    };
    let prefix = format!("{name}.snap.");
    let dir = file_path.parent().unwrap_or(Path::new("."));
    let dir = if dir.as_os_str().is_empty() {
        Path::new(".")
    } else {
        dir
    };
    let mut positions: Vec<u64> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let entry_name = entry.file_name();
            let time = strip_prefix_as_the_file_system(entry_name.to_str()?, &prefix)?
                .strip_suffix(".jpg")?
                .to_owned();
            Screenshot::parse_time(&time)
        })
        .collect();
    positions.sort_unstable();
    positions.dedup();
    positions
}

/// `name` without `prefix`, which is matched in any case where the file system ignores it
/// (Windows and macOS): a screenshot `A001.MOV.snap.….jpg` belongs to the clip `A001.mov` there,
/// and opening or renaming it by that name reaches it (#463).
fn strip_prefix_as_the_file_system<'a>(name: &'a str, prefix: &str) -> Option<&'a str> {
    if let Some(rest) = name.strip_prefix(prefix) {
        return Some(rest);
    }
    if !super::folder_info::FILE_SYSTEM_IGNORES_CASE {
        return None;
    }
    let head = name.get(..prefix.len())?;
    (head.to_lowercase() == prefix.to_lowercase()).then(|| &name[prefix.len()..])
}

/// Move the screenshots of `old_path` to the names of `new_path`, keeping their times. Never
/// overwrites; a move the system refuses is recorded in `moves` (#622).
pub(crate) fn rename_screenshots(
    old_path: &Path,
    new_path: &Path,
    moves: &mut super::file_tagger::SidecarMove,
) {
    for position_ms in screenshot_positions(old_path) {
        let (old, new) = (
            screenshot_path(old_path, position_ms),
            screenshot_path(new_path, position_ms),
        );
        if old == new {
            continue;
        }
        if new.exists() {
            log::warn!("screenshot: not renaming {old:?}: {new:?} already exists");
            continue;
        }
        moves.rename("screenshot", &old, &new);
    }
}

pub(super) fn is_screenshot_sidecar(name: &str) -> bool {
    if let Some(idx) = name.find(".snap.") {
        let rest = &name[idx + 6..];
        if let Some(time_str) = rest.strip_suffix(".jpg") {
            return Screenshot::parse_time(time_str).is_some();
        }
    }
    false
}

// ---------------------------------------------------------------------------
// FileTaggerBackend impl
// ---------------------------------------------------------------------------

impl ProductionFileTagger {
    /// [`FileTaggerBackend::parse`] with the comment and in/out storage given explicitly.
    fn parse_with(
        &self,
        path: &Path,
        folder_info: &FolderInfo,
        storage: MetadataStorage,
    ) -> FileSnapshot {
        let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
        let mut snapshot = FileSnapshot::parse(name);
        // Fallback for non-directory parsing paths (e.g. save_and_reparse):
        // if folder_info is empty, collect names once from the parent directory.
        let owned_info;
        let effective_info = if folder_info.file_names().is_empty() {
            let parent = path.parent().unwrap_or(Path::new("."));
            let file_names = std::fs::read_dir(parent)
                .into_iter()
                .flatten()
                .flatten()
                .filter_map(|entry| entry.file_name().to_str().map(|s| s.to_string()))
                .collect();
            owned_info = FolderInfo::new(file_names);
            &owned_info
        } else {
            folder_info
        };
        // Look for the comment sidecar in the listing. Probing the disk instead cost a failed
        // file open per file, which a folder scan pays for every file it finds.
        // In any case where the file system ignores it: a comment file left in other case is
        // the one a read or a save reaches (#459).
        let has_text_file = effective_info.has_entry(&format!("{name}.comment.txt"));
        // A folder scan does not open files: XMP comes from the tag file's file list or waits.
        // An online-only file is not read either: its line knows what it holds (#806).
        let online_only = (!folder_info.defers_comment_loading())
            .then(|| metadata::cache::line_of_online_only(path))
            .flatten();
        let source = match (
            folder_info.defers_comment_loading(),
            folder_info.cached_file(name).or(online_only.as_ref()),
        ) {
            (false, None) => XmpSource::Read,
            (false, Some(line)) => XmpSource::Cached(line),
            (true, Some(cached)) => XmpSource::Cached(cached),
            (true, None) => XmpSource::Deferred,
        };
        metadata::load(path, has_text_file, &mut snapshot, storage, source);
        snapshot
    }

    /// [`FileTaggerBackend::save`] with the comment and in/out storage given explicitly.
    fn save_with(&self, snapshot: &FileSnapshot, path: &Path, storage: MetadataStorage) -> PathBuf {
        self.save_reporting_with(snapshot, path, storage).path
    }

    /// [`FileTaggerBackend::save_reporting`] with the comment and in/out storage given
    /// explicitly.
    fn save_reporting_with(
        &self,
        snapshot: &FileSnapshot,
        path: &Path,
        storage: MetadataStorage,
    ) -> Saved {
        // Points typed as an `In/Out:` line stay in the comment wherever the setting keeps them.
        // A pending snapshot knows neither its comment nor its points, and writes no points.
        let (_, typed) = metadata::split_in_out_line(snapshot.comment());
        let typed = !snapshot.comment_loading() && (typed.start.is_some() || typed.end.is_some());
        // Nothing was written: whatever was wanted is compared.
        let not_saved = || Saved {
            path: path.to_path_buf(),
            points_in_comment: true,
            gone: false,
            name_too_long: false,
        };
        // The clip was renamed, moved or deleted outside frename while it was open: its comment
        // text file would be left for a clip that is not there, and win over the comment of the
        // clip that comes in under that name later (#520). Nothing is written, and the caller
        // is told.
        if self.is_gone(path) {
            log::error!(
                "ProductionFileTagger: not saving {:?}: it is no longer there",
                path
            );
            return Saved {
                gone: true,
                ..not_saved()
            };
        }
        let new_file_name = snapshot.file_name_to_save();
        let new_path = path
            .parent()
            .map(|p| p.join(&new_file_name))
            .unwrap_or_else(|| PathBuf::from(&new_file_name));

        // Checked before any write: a rename onto an existing file (or its comment, subtitle or
        // transcript sidecar) would silently replace it — e.g. two clips that end up with the
        // same tags and base name (duplicated subclips, `clip.mp4` and `clip (1).mp4` renamed
        // alike). See `target_name_taken` for what "taken" excludes (a same-file case change).
        if new_path != path && super::file_tagger::target_name_taken(path, &new_path) {
            log::error!(
                "ProductionFileTagger: not saving {:?}: {:?} (or a sidecar) already exists",
                path,
                new_path
            );
            return not_saved();
        }
        // A sidecar whose new name would be too long could not follow the clip and would be
        // lost to it under the old name (#526): the clip keeps its name, as when the rename
        // fails (Premiere holds it), so its comment and points are still written; the caller
        // is told why.
        let too_long = super::file_tagger::sidecar_name_too_long(path, &new_path);
        if let Some(sidecar) = &too_long {
            log::error!(
                "ProductionFileTagger: not renaming {:?}: the name of {:?} would be too long",
                path,
                sidecar
            );
        }
        let name_too_long = too_long.is_some();

        let full = metadata::completed_from_video(path, snapshot, storage);
        let snapshot = full.as_ref().unwrap_or(snapshot);
        // XMP goes in before the rename: the metadata then travels with the file.
        let saved = metadata::save_to_xmp(path, snapshot, storage);
        // What the video did not take went into the comment, as its in/out line (#442).
        let mut points_in_comment = !snapshot.comment_loading() && (!saved.in_out || typed);
        // A pending snapshot does not know an XMP comment, so it has no text file to write.
        let writes_text_file =
            !(snapshot.comment_loading() && storage.comment == CommentStorage::InVideo);

        // Where the clip is after the save: the new name, or the old one when it could not be
        // renamed (Premiere holds it). Its comment text file and file list line follow it.
        let mut new_path = new_path;
        if name_too_long {
            new_path = path.to_path_buf();
        } else if new_path != path {
            // The video first: when it cannot be renamed, its comment and subtitle files must
            // stay with it rather than wait under the new name.
            // Its sidecars follow; a crash in between is finished at the next start (#377).
            if let Err(e) =
                crate::recovery::rename_clip(path, &new_path, writes_text_file && saved.comment)
            {
                log::error!(
                    "ProductionFileTagger: rename {:?} → {:?} failed: {}",
                    path,
                    new_path,
                    e
                );
                new_path = path.to_path_buf();
            } else {
                log::info!("Renamed on disk: {:?} → {:?}", path, new_path);
            }
        }
        // In/out points the video did not take are the text's in/out line. Written after a
        // failed rename too: a text file left from before comments were kept in the video would
        // otherwise win over the comment the video just took (#509).
        if writes_text_file {
            let text = metadata::stored_comment(snapshot, saved.in_out);
            // A text file that could not be rewritten or removed keeps the `In/Out:` line it had,
            // and its line wins over the video's points when read back (#442).
            if !metadata::save_comment_text_file(&new_path, &text, saved.comment) {
                let (_, line) =
                    metadata::split_in_out_line(&crate::comment::load_comment(&new_path));
                points_in_comment |= line.start.is_some() || line.end.is_some();
            }
        }
        // The video may have taken new XMP and kept its size and time: its file list line must
        // follow, or the next scan shows the old comment and a save writes it back (#502).
        metadata::cache::refresh_after_save(path, &new_path);
        // A pending snapshot does not know its points, nor does one that could not be read.
        if !snapshot.comment_loading() && !snapshot.points_unknown() {
            crate::description::in_out_saved(&new_path, snapshot.segment());
        }
        Saved {
            path: new_path,
            points_in_comment,
            gone: false,
            name_too_long,
        }
    }
}

impl FileTaggerBackend for ProductionFileTagger {
    fn parse(&self, path: &Path, folder_info: &FolderInfo) -> FileSnapshot {
        self.parse_with(path, folder_info, metadata::metadata_storage())
    }

    fn save(&self, snapshot: &FileSnapshot, path: &Path) -> PathBuf {
        self.save_with(snapshot, path, metadata::metadata_storage())
    }

    fn save_reporting(&self, snapshot: &FileSnapshot, path: &Path) -> Saved {
        self.save_reporting_with(snapshot, path, metadata::metadata_storage())
    }

    fn load_comments(&self, items: &[(PathBuf, FileSnapshot)]) -> Vec<FileSnapshot> {
        metadata::cache::resolve_batch(items, metadata::metadata_storage())
    }

    fn metadata_move_needed(&self, path: &Path, what: MetadataMove) -> bool {
        metadata::Inspection::of(path).moved_by(what).is_needed()
    }

    fn completed_from_video(&self, path: &Path, snapshot: &FileSnapshot) -> Option<FileSnapshot> {
        metadata::completed_from_video(path, snapshot, metadata::metadata_storage())
    }

    fn move_metadata(&self, path: &Path, what: MetadataMove) -> PathBuf {
        let inspection = metadata::Inspection::of(path);
        let moved = inspection.moved_by(what);
        if !moved.is_needed() {
            return path.to_path_buf();
        }
        let storage = inspection.storage_after(what);
        let snapshot = self.parse_with(path, &FolderInfo::default(), BOTH_HOMES);
        let new_path = self.save_with(&snapshot, path, storage);
        metadata::clear_moved_xmp(&new_path, moved, storage);
        log::info!(
            "metadata: moved {:?} → {:?} ({:?}: {:?})",
            path,
            new_path,
            what,
            moved
        );
        new_path
    }

    fn reload_metadata(&self, path: &Path) -> bool {
        metadata::cache::reload_line(path)
    }

    /// The markers as they read, with the ids given to markers that had none written into the
    /// file (#388).
    fn load_markers(&self, path: &Path) -> Option<Vec<Marker>> {
        metadata::load_markers(path)
    }

    fn save_markers(
        &self,
        path: &Path,
        markers: &[Marker],
        known: &HashSet<String>,
    ) -> Result<(), MarkersError> {
        metadata::save_markers(path, markers, known)
    }

    fn rotate_video(&self, path: &Path, quarter_turns: i32) -> Result<Rotation, RotationError> {
        let rotated = metadata::rotation::rotate(path, quarter_turns);
        match &rotated {
            Ok(rotation) => log::info!(
                "rotation: {path:?} turned {quarter_turns:+} → {}°",
                rotation.degrees()
            ),
            Err(e) => log::warn!("rotation: {path:?} not turned: {e}"),
        }
        rotated
    }

    fn save_screenshot(
        &self,
        file_path: &Path,
        position_ms: u64,
        image_data: &[u8],
    ) -> std::io::Result<()> {
        let path = screenshot_path(file_path, position_ms);
        log::info!(
            "save_screenshot: writing {} bytes to {:?}",
            image_data.len(),
            path
        );
        // Written aside and renamed over: a write that fails part-way leaves no cut-off frame, and
        // an earlier frame at the same moment stays whole (#594).
        crate::write_atomically(&path, image_data)
            .inspect(|()| log::info!("save_screenshot: ok"))
            .inspect_err(|e| log::error!("save_screenshot: failed {:?}: {}", path, e))
    }

    #[allow(dead_code)]
    fn load_screenshot_image(&self, file_path: &Path, position_ms: u64) -> Option<Vec<u8>> {
        std::fs::read(screenshot_path(file_path, position_ms)).ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ADOBE: MetadataStorage = MetadataStorage {
        comment: CommentStorage::InVideo,
        in_out: InOutStorage::InVideo,
    };
    const TEXT: MetadataStorage = MetadataStorage {
        comment: CommentStorage::TextFile,
        in_out: InOutStorage::Comment,
    };

    /// A fresh copy of the tiny QuickTime fixture named `name`, in its own temp folder.
    fn clip_named(test: &str, name: &str) -> PathBuf {
        let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/tiny.mov");
        let dir = crate::test_support::fresh_dir(&format!("tagger-{test}"));
        let file = dir.join(name);
        std::fs::copy(fixture, &file).expect("copy fixture");
        file
    }

    fn file_name(path: &Path) -> &str {
        path.file_name()
            .and_then(|n| n.to_str())
            .expect("file name")
    }

    fn points(snapshot: &FileSnapshot) -> (Option<f32>, Option<f32>) {
        (snapshot.segment_start(), snapshot.segment_end())
    }

    /// #642: saving a clip nobody changed keeps its name on disk, whatever spacing or stray
    /// dots it has; a real change renames it to the name built now; a typed name that only
    /// respells it is written as typed.
    #[test]
    fn a_clip_nobody_changed_keeps_its_name() {
        let tagger = ProductionFileTagger;
        for (test, name) in [
            ("unchanged-spaced", "Food. Goat. clip.mov"),
            ("unchanged-dots", "Foo.  Bar..bbb.mov"),
        ] {
            let path = clip_named(test, name);
            let snapshot = tagger.parse_with(&path, &FolderInfo::default(), TEXT);
            let saved = tagger.save_with(&snapshot, &path, TEXT);
            assert_eq!(saved, path, "{name} keeps its name");
            assert!(path.exists(), "{name} is still there");
        }
        let path = clip_named("changed-spaced", "Food. Goat. clip.mov");
        let mut snapshot = tagger.parse_with(&path, &FolderInfo::default(), TEXT);
        snapshot.set_tags(["Food"]);
        let saved = tagger.save_with(&snapshot, &path, TEXT);
        assert_eq!(file_name(&saved), snapshot.file_name(), "a change renames");
        assert!(saved.exists());

        // A name typed in the name box that only changes the spacing is written as typed.
        let path = clip_named("typed-spacing", "Food. Goat. clip.mov");
        let typed = FileSnapshot::parse("Food.Goat.clip.mov");
        let saved = tagger.save_with(&typed, &path, TEXT);
        assert_eq!(file_name(&saved), "Food.Goat.clip.mov", "as typed");
        assert!(saved.exists());
    }

    #[test]
    fn in_out_names_of_older_versions_are_kept_as_they_are() {
        let tagger = ProductionFileTagger;
        let path = clip_named("old-name", "goat.in_00_00_01.out_00_00_02.mov");
        let snapshot = tagger.parse_with(&path, &FolderInfo::default(), ADOBE);
        assert_eq!(points(&snapshot), (None, None));
        let new_path = tagger.save_with(&snapshot, &path, ADOBE);
        assert_eq!(file_name(&new_path), "goat.in_00_00_01.out_00_00_02.mov");
    }

    #[test]
    fn adobe_storage_keeps_in_out_in_the_video_and_out_of_the_name() {
        let tagger = ProductionFileTagger;
        let path = clip_named("adobe", "goat.mov");
        let mut snapshot = tagger.parse_with(&path, &FolderInfo::default(), ADOBE);
        snapshot.set_segment_start(Some(0.05));
        snapshot.set_segment_end(Some(0.1));
        let path = tagger.save_with(&snapshot, &path, ADOBE);
        assert_eq!(file_name(&path), "goat.mov");
        assert_eq!(
            points(&tagger.parse_with(&path, &FolderInfo::default(), ADOBE)),
            (Some(0.05), Some(0.1))
        );
        assert_eq!(crate::metadata::xmp_comment(&path), "", "no line");
    }

    #[test]
    fn comment_storage_keeps_in_out_as_a_line_of_the_text_file() {
        let tagger = ProductionFileTagger;
        let path = clip_named("text-line", "goat.mov");
        let mut snapshot = tagger.parse_with(&path, &FolderInfo::default(), TEXT);
        snapshot.set_comment("note".to_string());
        snapshot.set_segment_end(Some(0.1));
        let path = tagger.save_with(&snapshot, &path, TEXT);
        assert_eq!(file_name(&path), "goat.mov");
        assert_eq!(
            crate::comment::load_comment(&path),
            "note\nIn/Out: start – 00:00:00.100"
        );
        let back = tagger.parse_with(&path, &FolderInfo::default(), TEXT);
        assert_eq!(back.comment(), "note");
        assert_eq!(points(&back), (None, Some(0.1)));

        // In/out alone still makes a text file, and clearing them removes it.
        let mut only = back.clone();
        only.set_comment(String::new());
        let path = tagger.save_with(&only, &path, TEXT);
        assert_eq!(
            crate::comment::load_comment(&path),
            "In/Out: start – 00:00:00.100"
        );
        only.set_segment_end(None);
        let path = tagger.save_with(&only, &path, TEXT);
        assert!(!crate::comment::comment_path(&path).exists());
    }

    #[test]
    fn in_out_a_marker_cannot_express_goes_into_the_comment() {
        // The fixture is 0.2 s long, so an in at 1 s with no out is an empty range.
        let tagger = ProductionFileTagger;
        let path = clip_named("past-end", "goat.mov");
        let mut snapshot = tagger.parse_with(&path, &FolderInfo::default(), ADOBE);
        snapshot.set_segment_start(Some(1.0));
        let path = tagger.save_with(&snapshot, &path, ADOBE);
        assert_eq!(file_name(&path), "goat.mov");
        assert_eq!(
            points(&tagger.parse_with(&path, &FolderInfo::default(), ADOBE)),
            (Some(1.0), None)
        );
    }

    #[test]
    fn in_out_goes_into_the_text_file_when_the_file_cannot_hold_xmp() {
        let tagger = ProductionFileTagger;
        let path = clip_named("unsupported", "notes.zip");
        std::fs::write(&path, b"not really a zip").expect("write");
        let mut snapshot = tagger.parse_with(&path, &FolderInfo::default(), ADOBE);
        snapshot.set_segment_start(Some(1.0));
        let new_path = tagger.save_with(&snapshot, &path, ADOBE);
        assert_eq!(file_name(&new_path), "notes.zip");
        assert_eq!(
            crate::comment::load_comment(&new_path),
            "In/Out: 00:00:01.000 – end"
        );
        assert_eq!(
            points(&tagger.parse_with(&new_path, &FolderInfo::default(), ADOBE)),
            (Some(1.0), None)
        );
    }

    #[test]
    fn comment_storage_setting_picks_the_home_of_the_comment() {
        let tagger = ProductionFileTagger;
        let path = clip_named("comment-setting", "goat.mov");
        let mut snapshot = tagger.parse_with(&path, &FolderInfo::default(), TEXT);
        snapshot.set_comment("in a text file".to_string());
        let path = tagger.save_with(&snapshot, &path, TEXT);
        assert!(crate::comment::comment_path(&path).exists());

        // Switching to XMP moves the comment into the file and drops the text file.
        let snapshot = tagger.parse_with(&path, &FolderInfo::default(), ADOBE);
        assert_eq!(snapshot.comment(), "in a text file");
        let path = tagger.save_with(&snapshot, &path, ADOBE);
        assert!(!crate::comment::comment_path(&path).exists());
        assert_eq!(
            tagger
                .parse_with(&path, &FolderInfo::default(), ADOBE)
                .comment(),
            "in a text file"
        );
    }

    /// A clip whose text file holds `comment` with an in/out line for an in at 0.05 s.
    fn clip_with_line(test: &str, comment: &str) -> PathBuf {
        let path = clip_named(test, "goat.mov");
        crate::comment::save_comment(&path, &format!("In/Out: 00:00:00.050 – end\n{comment}"));
        path
    }

    /// A video cut short by a copy that did not finish can be read but not written, so its
    /// comment stays in the text file.
    #[test]
    fn nothing_is_written_into_a_video_cut_short() {
        let tagger = ProductionFileTagger;
        let whole = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../tests/folder/file_example_MP4_480_1_5MG.mp4");
        let whole = std::fs::read(whole).expect("test clip");
        let path = crate::test_support::fresh_dir("move-cut-short").join("goat.mp4");
        std::fs::write(&path, &whole[..whole.len() / 2]).expect("clip");
        crate::comment::save_comment(&path, "Good take");
        let into_video = MetadataMove::Comments(CommentStorage::InVideo);

        assert!(tagger.metadata_move_needed(&path, into_video));
        let path = tagger.move_metadata(&path, into_video);

        assert!(tagger.metadata_move_needed(&path, into_video), "not moved");
        assert_eq!(crate::comment::load_comment(&path), "Good take");
        assert_eq!(std::fs::read(&path).expect("clip").len(), whole.len() / 2);
        assert_eq!(
            tagger.save_markers(&path, &[Marker::new(1_000)], &HashSet::new()),
            Err(crate::metadata::MarkersError::Damaged)
        );
    }

    #[test]
    fn comments_move_into_xmp_and_back_taking_their_in_out_line_along() {
        let tagger = ProductionFileTagger;
        let path = clip_with_line("move-comments", "old comment");
        let into_video = MetadataMove::Comments(CommentStorage::InVideo);

        assert!(tagger.metadata_move_needed(&path, into_video));
        let path = tagger.move_metadata(&path, into_video);
        assert_eq!(file_name(&path), "goat.mov");
        assert!(!crate::comment::comment_path(&path).exists());
        assert!(!tagger.metadata_move_needed(&path, into_video));
        assert_eq!(
            crate::metadata::xmp_comment(&path),
            "old comment\nIn/Out: 00:00:00.050 – end",
            "the in/out stays in the comment"
        );
        let snapshot = tagger.parse_with(&path, &FolderInfo::default(), ADOBE);
        assert_eq!(snapshot.comment(), "old comment");
        assert_eq!(points(&snapshot), (Some(0.05), None));

        // And back: the XMP copy is removed, so nothing stale is left for Premiere.
        let into_text = MetadataMove::Comments(CommentStorage::TextFile);
        assert!(tagger.metadata_move_needed(&path, into_text));
        let path = tagger.move_metadata(&path, into_text);
        assert_eq!(
            crate::comment::load_comment(&path),
            "old comment\nIn/Out: 00:00:00.050 – end"
        );
        assert!(!tagger.metadata_move_needed(&path, into_text));
        std::fs::remove_file(crate::comment::comment_path(&path)).expect("remove text file");
        let snapshot = tagger.parse_with(&path, &FolderInfo::default(), ADOBE);
        assert_eq!(snapshot.comment(), "");
        assert_eq!(points(&snapshot), (None, None));
    }

    #[test]
    fn in_out_moves_into_xmp_and_back_leaving_the_text_comment_alone() {
        let tagger = ProductionFileTagger;
        let path = clip_with_line("move-in-out", "note");
        let into_video = MetadataMove::InOut(InOutStorage::InVideo);

        assert!(tagger.metadata_move_needed(&path, into_video));
        let path = tagger.move_metadata(&path, into_video);
        assert_eq!(file_name(&path), "goat.mov");
        assert_eq!(
            crate::comment::load_comment(&path),
            "note",
            "the line left the text file"
        );
        assert_eq!(
            points(&tagger.parse_with(&path, &FolderInfo::default(), ADOBE)),
            (Some(0.05), None)
        );
        assert!(!tagger.metadata_move_needed(&path, into_video));

        let into_comment = MetadataMove::InOut(InOutStorage::Comment);
        assert!(tagger.metadata_move_needed(&path, into_comment));
        let path = tagger.move_metadata(&path, into_comment);
        assert_eq!(
            crate::comment::load_comment(&path),
            "note\nIn/Out: 00:00:00.050 – end"
        );
        assert!(!tagger.metadata_move_needed(&path, into_comment));
        // The marker in the video went: without the line nothing is left to move back.
        crate::comment::save_comment(&path, "note");
        assert!(!tagger.metadata_move_needed(&path, into_comment));
        assert_eq!(
            points(&tagger.parse_with(&path, &FolderInfo::default(), ADOBE)),
            (None, None)
        );
    }

    #[test]
    fn moving_comments_to_text_keeps_an_xmp_comment_that_a_text_file_would_hide() {
        let tagger = ProductionFileTagger;
        let path = clip_named("no-loss", "goat.mov");
        let mut snapshot = tagger.parse_with(&path, &FolderInfo::default(), ADOBE);
        snapshot.set_comment("in xmp".to_string());
        let path = tagger.save_with(&snapshot, &path, ADOBE);
        crate::comment::save_comment(&path, "in text");

        // The text file wins, so there is nothing to move, and the XMP text is not removed.
        let into_text = MetadataMove::Comments(CommentStorage::TextFile);
        assert!(!tagger.metadata_move_needed(&path, into_text));
        let path = tagger.move_metadata(&path, into_text);
        std::fs::remove_file(crate::comment::comment_path(&path)).expect("remove text file");
        assert_eq!(
            tagger
                .parse_with(&path, &FolderInfo::default(), ADOBE)
                .comment(),
            "in xmp"
        );
    }

    #[test]
    fn files_already_in_the_destination_have_nothing_to_move() {
        let tagger = ProductionFileTagger;
        let path = clip_with_line("nothing", "text");
        let into_text = MetadataMove::Comments(CommentStorage::TextFile);
        let into_comment = MetadataMove::InOut(InOutStorage::Comment);
        assert!(!tagger.metadata_move_needed(&path, into_text));
        assert!(!tagger.metadata_move_needed(&path, into_comment));
        assert_eq!(tagger.move_metadata(&path, into_text), path);
    }

    #[test]
    fn nothing_moves_into_a_file_that_cannot_hold_xmp() {
        let tagger = ProductionFileTagger;
        let path = clip_named("move-unsupported", "notes.zip");
        std::fs::write(&path, b"not really a zip").expect("write");
        crate::comment::save_comment(&path, "In/Out: 00:00:01 – end\ntext");
        assert!(
            !tagger.metadata_move_needed(&path, MetadataMove::Comments(CommentStorage::InVideo))
        );
        assert!(!tagger.metadata_move_needed(&path, MetadataMove::InOut(InOutStorage::InVideo)));
    }

    #[test]
    fn a_save_that_renames_moves_the_same_sidecars_as_undo_does() {
        let tagger = ProductionFileTagger;
        let path = clip_named("rename-sidecars", "goat.mov");
        let journal = path.with_file_name("recovery");
        crate::recovery::use_dir_on_this_thread(journal.clone());
        crate::comment::save_comment(&path, "note");
        let mut old_sidecars = crate::subtitles::subtitle_candidates(&path);
        old_sidecars.push(crate::subtitles::transcript_path(&path));
        old_sidecars.push(crate::subtitles::capt_path(&path));
        old_sidecars.push(crate::description::path(&path));
        old_sidecars.push(crate::comment::comment_path(&path));
        old_sidecars.push(screenshot_path(&path, 10_936));
        old_sidecars.push(screenshot_path(&path, 0));
        for p in &old_sidecars {
            std::fs::write(p, "x").expect("sidecar");
        }
        let bak = path.with_file_name("goat.mov.bak.snap.00-00-01-000.jpg");
        std::fs::write(&bak, "other").expect("other clip's screenshot");
        let mut snapshot = tagger.parse_with(&path, &FolderInfo::default(), TEXT);
        snapshot.set_tags(["Food"]);
        let new_path = tagger.save_with(&snapshot, &path, TEXT);
        assert_ne!(new_path, path);

        let mut expected = crate::subtitles::subtitle_candidates(&new_path);
        expected.push(crate::subtitles::transcript_path(&new_path));
        expected.push(crate::subtitles::capt_path(&new_path));
        expected.push(crate::description::path(&new_path));
        expected.push(crate::comment::comment_path(&new_path));
        expected.push(screenshot_path(&new_path, 10_936));
        expected.push(screenshot_path(&new_path, 0));
        for p in &expected {
            assert!(p.exists(), "{p:?} should have moved with the clip");
        }
        for p in &old_sidecars {
            assert!(!p.exists(), "{p:?} should have left the old name");
        }
        assert!(bak.exists());
        // The rename went through the journaled one (#377), which left no intent behind.
        let intents = std::fs::read_dir(journal.join("renames")).expect("journaled");
        assert_eq!(intents.count(), 0);
    }

    /// #441: a NUL in a comment kept in the video no longer cuts the comment there: it reads back
    /// as a space, like the other control characters.
    #[test]
    fn a_nul_in_a_comment_in_the_video_is_kept_as_a_space() {
        let tagger = ProductionFileTagger;
        let path = clip_named("nul-comment", "clip.mov");
        let mut wanted = tagger.parse_with(&path, &FolderInfo::default(), ADOBE);
        wanted.set_comment("Вода\0в кадре".to_string());
        let saved_path = tagger.save_with(&wanted, &path, ADOBE);
        let saved = tagger.parse_with(&saved_path, &FolderInfo::default(), ADOBE);
        assert_eq!(saved.comment(), "Вода в кадре");
        assert!(crate::recovery::saved_what_was_wanted(
            &wanted, &saved, true
        ));

        // At an end it goes with the trim, as the file reads it back.
        let mut trailing = saved.clone();
        trailing.set_comment("Вода\0".to_string());
        let saved_path = tagger.save_with(&trailing, &saved_path, ADOBE);
        let saved = tagger.parse_with(&saved_path, &FolderInfo::default(), ADOBE);
        assert_eq!(saved.comment(), "Вода");
        assert!(crate::recovery::saved_what_was_wanted(
            &trailing, &saved, true
        ));
    }

    /// #416: a clip whose name leaves no room for `<name>.comment.txt` (122 Cyrillic letters are
    /// 248 bytes with `.mov`; the comment file would be 260, over the 255-byte limit of ext4 and
    /// APFS) cannot keep a comment in a text file. The save cannot say so itself; the clip read
    /// back has no comment, and `comment_not_saved` tells the caller.
    #[cfg(unix)]
    #[test]
    fn a_comment_that_cannot_be_written_is_told_from_one_that_was() {
        let tagger = ProductionFileTagger;
        let path = clip_named("long-name-comment", &format!("{}.mov", "я".repeat(122)));
        let mut wanted = tagger.parse_with(&path, &FolderInfo::default(), TEXT);
        wanted.set_comment("Вода в кадре, перемонтировать".to_string());

        let new_path = tagger.save_with(&wanted, &path, TEXT);
        let saved = tagger.parse_with(&new_path, &FolderInfo::default(), TEXT);

        assert!(crate::recovery::comment_not_saved(
            &wanted, &saved, &new_path
        ));
        // A short name keeps it, and nothing is reported.
        let short = clip_named("short-name-comment", "clip.mov");
        let mut wanted = tagger.parse_with(&short, &FolderInfo::default(), TEXT);
        wanted.set_comment("Вода в кадре".to_string());
        let saved_path = tagger.save_with(&wanted, &short, TEXT);
        let saved = tagger.parse_with(&saved_path, &FolderInfo::default(), TEXT);
        assert!(!crate::recovery::comment_not_saved(
            &wanted,
            &saved,
            &saved_path
        ));
    }

    /// #442: a `.comment.txt` that is there but reads back empty is held by another program,
    /// not one that could not be written: #416's reason is not given for it, #425's is.
    #[test]
    fn a_comment_file_that_reads_back_empty_is_not_told_as_unwritable() {
        let tagger = ProductionFileTagger;
        let path = clip_named("held-comment", "clip.mov");
        let mut wanted = tagger.parse_with(&path, &FolderInfo::default(), TEXT);
        wanted.set_comment("New note".to_string());
        let saved_path = tagger.save_with(&wanted, &path, TEXT);
        // As another program holding the file without sharing it makes it read.
        let mut saved = tagger.parse_with(&saved_path, &FolderInfo::default(), TEXT);
        saved.set_comment(String::new());
        assert!(!crate::recovery::comment_not_saved(
            &wanted,
            &saved,
            &saved_path
        ));
        assert!(crate::recovery::comment_or_points_not_saved(
            &wanted, &saved, false
        ));
    }

    /// #425: a save that took reads back as wanted, so no "not saved" note shows: a comment with
    /// a marker line, an AI block after extra blank lines and in/out points, kept in the text
    /// file or in the video, with points inside the clip and at its edges (0 s and its end,
    /// which the video reads back as no point).
    #[test]
    fn a_comment_and_points_that_were_saved_are_not_told_as_lost() {
        let tagger = ProductionFileTagger;
        let points = [(0.05, 0.15), (0.0, 0.15), (0.05, 0.2)];
        // Every pair of homes for the comment and the points (#440).
        let mixed_text = MetadataStorage {
            comment: CommentStorage::TextFile,
            in_out: InOutStorage::InVideo,
        };
        let mixed_video = MetadataStorage {
            comment: CommentStorage::InVideo,
            in_out: InOutStorage::Comment,
        };
        let storages = [
            ("text", TEXT),
            ("adobe", ADOBE),
            ("text-points-in-video", mixed_text),
            ("video-points-in-comment", mixed_video),
        ];
        for (name, storage) in storages {
            for (i, (start, end)) in points.into_iter().enumerate() {
                let path = clip_named(&format!("saved-comment-{name}-{i}"), "clip.mov");
                let mut wanted = tagger.parse_with(&path, &FolderInfo::default(), storage);
                let mut marker = crate::Marker::new(5_000);
                marker.name = "Lion".to_string();
                wanted.set_comment(crate::markers_into_comment(
                    "Вода в кадре  \r\nвторая строка\r\n\r\n\r\nAI: A walk.",
                    &[marker],
                ));
                wanted.set_segment_start(Some(start));
                wanted.set_segment_end(Some(end));
                let report = tagger.save_reporting_with(&wanted, &path, storage);
                let saved = tagger.parse_with(&report.path, &FolderInfo::default(), storage);
                assert!(saved.comment().contains("вторая строка"), "{name}: written");
                assert_eq!(
                    report.points_in_comment,
                    storage.in_out == InOutStorage::Comment,
                    "{name}: the points went where the setting keeps them"
                );
                assert!(
                    !crate::recovery::comment_or_points_not_saved(
                        &wanted,
                        &saved,
                        report.points_in_comment
                    ),
                    "{name} {start}-{end}: {:?} / {:?}",
                    saved.comment(),
                    (saved.segment_start(), saved.segment_end())
                );
                // The journal agrees, edge points kept in the video included (#448).
                assert!(
                    crate::recovery::saved_what_was_wanted(
                        &wanted,
                        &saved,
                        report.points_in_comment
                    ),
                    "{name} {start}-{end}: the journal counts it as saved"
                );
            }
        }
    }

    /// Files made read-only for a test, made writable again when it ends, also when it fails
    /// (a temp folder with a read-only file in it cannot be cleaned on Windows).
    struct ReadOnly(Vec<PathBuf>);

    impl ReadOnly {
        /// `None` where read-only files are writable anyway (running as root): nothing to check
        /// there. CI runs as a normal user, so there that is a broken setup.
        fn set(paths: &[&Path]) -> Option<Self> {
            let guard = Self::flag(paths);
            let writable = guard
                .0
                .iter()
                .any(|p| std::fs::OpenOptions::new().write(true).open(p).is_ok());
            if writable {
                assert!(
                    std::env::var_os("CI").is_none(),
                    "read-only files are writable in CI"
                );
                eprintln!("read-only files are writable here (root?): nothing to check");
                return None;
            }
            Some(guard)
        }

        /// Only sets the read-only flag, even where the files stay writable (root): for checks
        /// that go by the flag, as the refusal of a read-only comment file does (#601).
        fn flag(paths: &[&Path]) -> Self {
            let guard = Self(paths.iter().map(|p| p.to_path_buf()).collect());
            for path in &guard.0 {
                let mut permissions = std::fs::metadata(path).expect("file").permissions();
                permissions.set_readonly(true);
                std::fs::set_permissions(path, permissions).expect("read-only");
            }
            guard
        }
    }

    impl Drop for ReadOnly {
        fn drop(&mut self) {
            for path in &self.0 {
                if let Ok(metadata) = std::fs::metadata(path) {
                    let mut permissions = metadata.permissions();
                    #[allow(clippy::permissions_set_readonly_false)]
                    permissions.set_readonly(false);
                    let _ = std::fs::set_permissions(path, permissions);
                }
            }
        }
    }

    /// A clip saved with `comment` and in/out points under `storage`, with the path after.
    fn saved_clip(
        test: &str,
        storage: MetadataStorage,
        comment: &str,
        points: (Option<f32>, Option<f32>),
    ) -> PathBuf {
        let tagger = ProductionFileTagger;
        let path = clip_named(test, "clip.mov");
        let mut old = tagger.parse_with(&path, &FolderInfo::default(), storage);
        old.set_comment(comment.to_string());
        old.set_segment_start(points.0);
        old.set_segment_end(points.1);
        tagger.save_with(&old, &path, storage)
    }

    /// #425: a read-only `.comment.txt` keeps its old comment and in/out points through a save,
    /// and that is told (not as #416's lost comment).
    #[test]
    fn a_read_only_comment_file_is_told_as_not_saved() {
        let tagger = ProductionFileTagger;
        let path = saved_clip(
            "read-only-comment",
            TEXT,
            "Old note",
            (Some(0.05), Some(0.1)),
        );
        let comment_file = crate::comment::comment_path(&path);
        let Some(_read_only) = ReadOnly::set(&[&comment_file]) else {
            return;
        };
        let mut wanted = tagger.parse_with(&path, &FolderInfo::default(), TEXT);
        wanted.set_comment("New note".to_string());
        wanted.set_segment_start(Some(0.1));
        wanted.set_segment_end(Some(0.15));
        let report = tagger.save_reporting_with(&wanted, &path, TEXT);
        let saved = tagger.parse_with(&report.path, &FolderInfo::default(), TEXT);

        assert_eq!(saved.comment(), "Old note");
        assert!(report.points_in_comment);
        assert!(crate::recovery::comment_or_points_not_saved(
            &wanted, &saved, true
        ));
        assert!(!crate::recovery::comment_not_saved(
            &wanted,
            &saved,
            &report.path
        ));
        let mut points_only = saved.clone();
        points_only.set_segment_start(Some(0.1));
        points_only.set_segment_end(Some(0.15));
        assert!(
            crate::recovery::comment_or_points_not_saved(&points_only, &saved, true),
            "points kept in the comment file that did not change are told too"
        );
    }

    /// #601: clearing the comment of a read-only comment file is refused like writing a new one,
    /// not done by deleting the file (macOS and Linux let a folder's owner delete a read-only
    /// file). Checked by the read-only flag, so it holds when running as root too.
    #[test]
    fn clearing_a_read_only_comment_file_keeps_it_and_is_told() {
        let tagger = ProductionFileTagger;
        let path = saved_clip("read-only-clear", TEXT, "Keep", (None, None));
        let comment_file = crate::comment::comment_path(&path);
        assert!(comment_file.exists());
        let _read_only = ReadOnly::flag(&[&comment_file]);

        let mut wanted = tagger.parse_with(&path, &FolderInfo::default(), TEXT);
        wanted.set_comment(String::new());
        let report = tagger.save_reporting_with(&wanted, &path, TEXT);
        let saved = tagger.parse_with(&report.path, &FolderInfo::default(), TEXT);

        assert!(comment_file.exists(), "the read-only comment file is kept");
        assert_eq!(saved.comment(), "Keep");
        assert!(crate::recovery::comment_or_points_not_saved(
            &wanted,
            &saved,
            report.points_in_comment
        ));
    }

    /// #724: an `In/Out:` line typed into the comment is taken out of its text and read back as
    /// the points: the save did what was wanted, so the recovery journal lets the entry go. A
    /// line that did not take (a read-only comment file) keeps it.
    #[test]
    fn a_typed_in_out_line_that_was_saved_leaves_the_journal() {
        let tagger = ProductionFileTagger;
        for (name, storage) in [("typed-line-text", TEXT), ("typed-line-video", ADOBE)] {
            let path = clip_named(name, "clip.mov");
            let mut wanted = tagger.parse_with(&path, &FolderInfo::default(), storage);
            wanted.set_comment("Note\nIn/Out: 00:00:00.050 – 00:00:00.100".to_string());
            let report = tagger.save_reporting_with(&wanted, &path, storage);
            let saved = tagger.parse_with(&report.path, &FolderInfo::default(), storage);
            assert_eq!(points(&saved), (Some(0.05), Some(0.1)), "{name}: setup");
            assert!(
                crate::recovery::saved_what_was_wanted(&wanted, &saved, report.points_in_comment),
                "{name}: the comment and the points are on disk"
            );
        }
        let path = saved_clip("typed-line-held", TEXT, "Note", (Some(0.1), None));
        let comment_file = crate::comment::comment_path(&path);
        let _read_only = ReadOnly::flag(&[&comment_file]);
        let mut wanted = tagger.parse_with(&path, &FolderInfo::default(), TEXT);
        wanted.set_comment("Note\nIn/Out: 00:00:00.050 – 00:00:00.100".to_string());
        let report = tagger.save_reporting_with(&wanted, &path, TEXT);
        let saved = tagger.parse_with(&report.path, &FolderInfo::default(), TEXT);
        assert!(
            !crate::recovery::saved_what_was_wanted(&wanted, &saved, report.points_in_comment),
            "a line the comment file refused is kept"
        );
    }

    /// #734: an `In/Out:` line typed below an AI block of the old form (closed by its
    /// `— model, date —` line) replaces the points that were set, like one typed above it.
    #[test]
    fn a_line_typed_below_an_old_ai_block_replaces_the_set_points() {
        let tagger = ProductionFileTagger;
        let old_block = "Mine\n\nAI: A walk.\n— Haiku, 2026-01-02 —";
        for (name, storage) in [("line-below-text", TEXT), ("line-below-video", ADOBE)] {
            let path = saved_clip(name, storage, old_block, (Some(0.1), None));
            let mut wanted = tagger.parse_with(&path, &FolderInfo::default(), storage);
            assert_eq!(points(&wanted), (Some(0.1), None), "{name}: setup");
            wanted.set_comment(format!("{old_block}\nIn/Out: 00:00:00.050 – 00:00:00.150"));
            let report = tagger.save_reporting_with(&wanted, &path, storage);
            let saved = tagger.parse_with(&report.path, &FolderInfo::default(), storage);
            assert_eq!(points(&saved), (Some(0.05), Some(0.15)), "{name}");
            assert_eq!(saved.comment(), old_block, "{name}: the line is taken out");
            assert!(
                crate::recovery::saved_what_was_wanted(&wanted, &saved, report.points_in_comment),
                "{name}: nothing to tell"
            );
        }
    }

    /// #776: white space before an AI block does not make its `In/Out:` line a typed one, so the
    /// points that were set stay.
    #[test]
    fn white_space_before_an_ai_block_keeps_the_set_points() {
        let tagger = ProductionFileTagger;
        let block = "AI: A walk.\nIn/Out: 00:00:00.050 – 00:00:00.150";
        for (name, storage) in [("space-ai-text", TEXT), ("space-ai-video", ADOBE)] {
            let path = saved_clip(name, storage, "Mine", (Some(0.1), None));
            let mut wanted = tagger.parse_with(&path, &FolderInfo::default(), storage);
            wanted.set_comment(format!(" {block}"));
            let report = tagger.save_reporting_with(&wanted, &path, storage);
            let saved = tagger.parse_with(&report.path, &FolderInfo::default(), storage);
            assert_eq!(points(&saved), (Some(0.1), None), "{name}");
            assert_eq!(saved.comment(), block, "{name}");
            assert!(
                crate::recovery::saved_what_was_wanted(&wanted, &saved, report.points_in_comment),
                "{name}: nothing to tell"
            );
        }
    }

    /// #601: with comments in the video, a read-only comment file left over from the text-file
    /// storage still goes once the comment is in the video: kept, its old text would win over
    /// the video's when the clip is read back.
    #[test]
    fn a_read_only_leftover_comment_file_goes_once_the_comment_is_in_the_video() {
        let tagger = ProductionFileTagger;
        let path = clip_named("read-only-leftover", "clip.mov");
        let comment_file = crate::comment::comment_path(&path);
        std::fs::write(&comment_file, "old leftover").unwrap();
        let _read_only = ReadOnly::flag(&[&comment_file]);

        let mut wanted = tagger.parse_with(&path, &FolderInfo::default(), BOTH_HOMES);
        wanted.set_comment("new typed".to_string());
        let report = tagger.save_reporting_with(&wanted, &path, BOTH_HOMES);
        let saved = tagger.parse_with(&report.path, &FolderInfo::default(), BOTH_HOMES);

        assert_eq!(saved.comment(), "new typed");
        assert!(!comment_file.exists(), "the leftover is gone");
    }

    /// #425: with the default storage, a video that refuses the XMP (read-only here) has its
    /// comment and points kept in the comment file; a read-only one keeps the old points, and
    /// that is told too.
    #[test]
    fn a_read_only_video_and_comment_file_keep_the_old_points_and_are_told() {
        let tagger = ProductionFileTagger;
        let path = clip_named("read-only-comment-video", "clip.mov");
        let Some(_video) = ReadOnly::set(&[&path]) else {
            return;
        };
        let mut old = tagger.parse_with(&path, &FolderInfo::default(), ADOBE);
        old.set_comment("Note".to_string());
        old.set_segment_start(Some(0.05));
        old.set_segment_end(Some(0.1));
        let report = tagger.save_reporting_with(&old, &path, ADOBE);
        assert!(report.points_in_comment, "kept in the text");
        let path = report.path;
        let comment_file = crate::comment::comment_path(&path);
        let Some(_comment) = ReadOnly::set(&[&comment_file]) else {
            return;
        };
        let mut wanted = tagger.parse_with(&path, &FolderInfo::default(), ADOBE);
        wanted.set_segment_start(Some(0.1));
        wanted.set_segment_end(Some(0.15));
        let report = tagger.save_reporting_with(&wanted, &path, ADOBE);
        let saved = tagger.parse_with(&report.path, &FolderInfo::default(), ADOBE);
        assert!(crate::recovery::comment_or_points_not_saved(
            &wanted,
            &saved,
            report.points_in_comment
        ));
    }

    /// #425: a comment file that has no points yet, and a read-only video that cannot take the
    /// new ones: the comment file cannot either, and that is told too.
    #[test]
    fn points_refused_by_a_read_only_video_and_comment_file_are_told() {
        let tagger = ProductionFileTagger;
        let path = saved_clip("read-only-comment-no-points", TEXT, "Note", (None, None));
        let comment_file = crate::comment::comment_path(&path);
        let Some(_read_only) = ReadOnly::set(&[&path, &comment_file]) else {
            return;
        };
        let mut wanted = tagger.parse_with(&path, &FolderInfo::default(), ADOBE);
        wanted.set_segment_start(Some(0.05));
        wanted.set_segment_end(Some(0.15));
        let report = tagger.save_reporting_with(&wanted, &path, ADOBE);
        let saved = tagger.parse_with(&report.path, &FolderInfo::default(), ADOBE);
        assert!(
            crate::recovery::comment_or_points_not_saved(&wanted, &saved, report.points_in_comment),
            "points only, into a read-only video and comment file"
        );
    }

    /// #442: points kept in the video, the comment in a read-only `.comment.txt` without an
    /// `In/Out:` line, and an in point past the clip's end, which no marker can hold: the save
    /// sends the points to the text file, which refuses them. The save says where it sent them,
    /// so that is told and the journal keeps the edit (a writable video once hid it).
    #[test]
    fn points_a_marker_cannot_hold_and_a_read_only_comment_file_refuses_are_told() {
        let storage = MetadataStorage {
            comment: CommentStorage::TextFile,
            in_out: InOutStorage::InVideo,
        };
        let tagger = ProductionFileTagger;
        let path = saved_clip("past-end-read-only-comment", storage, "Note", (None, None));
        let comment_file = crate::comment::comment_path(&path);
        let Some(_read_only) = ReadOnly::set(&[&comment_file]) else {
            return;
        };
        let mut wanted = tagger.parse_with(&path, &FolderInfo::default(), storage);
        // The fixture is 0.2 s long.
        wanted.set_segment_start(Some(5.0));
        let report = tagger.save_reporting_with(&wanted, &path, storage);
        let saved = tagger.parse_with(&report.path, &FolderInfo::default(), storage);
        assert!(report.points_in_comment, "the marker could not hold them");
        assert!(crate::recovery::comment_or_points_not_saved(
            &wanted,
            &saved,
            report.points_in_comment
        ));
        assert!(!crate::recovery::saved_what_was_wanted(
            &wanted,
            &saved,
            report.points_in_comment
        ));
    }

    /// #442: points typed as an `In/Out:` line are compared even when the video took the points:
    /// the line is what reads back.
    #[test]
    fn a_typed_in_out_line_is_compared_when_the_video_took_the_points() {
        let storage = MetadataStorage {
            comment: CommentStorage::TextFile,
            in_out: InOutStorage::InVideo,
        };
        let tagger = ProductionFileTagger;
        let path = clip_named("typed-line-in-video", "clip.mov");
        let mut wanted = tagger.parse_with(&path, &FolderInfo::default(), storage);
        wanted.set_comment("Note\nIn/Out: 00:00:00.050 – end".to_string());
        let report = tagger.save_reporting_with(&wanted, &path, storage);
        assert!(report.points_in_comment);
        let mut plain = tagger.parse_with(&report.path, &FolderInfo::default(), storage);
        plain.set_comment("Note".to_string());
        plain.set_segment_start(Some(0.05));
        let report = tagger.save_reporting_with(&plain, &report.path, storage);
        assert!(!report.points_in_comment, "the video took them");
    }

    /// #442: a read-only `.comment.txt` with an `In/Out:` line left from before, while the
    /// points are kept in the video: the video takes the new points, the line keeps the old
    /// ones and wins when read back. The save says so, and it is told.
    #[test]
    fn an_old_in_out_line_a_read_only_comment_file_keeps_is_told() {
        let storage = MetadataStorage {
            comment: CommentStorage::TextFile,
            in_out: InOutStorage::InVideo,
        };
        let tagger = ProductionFileTagger;
        let path = saved_clip("old-line-read-only", TEXT, "Note", (Some(0.05), None));
        let comment_file = crate::comment::comment_path(&path);
        let Some(_read_only) = ReadOnly::set(&[&comment_file]) else {
            return;
        };
        let mut wanted = tagger.parse_with(&path, &FolderInfo::default(), storage);
        wanted.set_segment_start(Some(0.1));
        let report = tagger.save_reporting_with(&wanted, &path, storage);
        let saved = tagger.parse_with(&report.path, &FolderInfo::default(), storage);
        assert!(report.points_in_comment, "the old line is what reads back");
        assert!(crate::recovery::comment_or_points_not_saved(
            &wanted,
            &saved,
            report.points_in_comment
        ));
    }

    /// #442: a snapshot whose comment was not read yet writes no points, and they are not
    /// compared: the tags it was saved for count as saved.
    #[test]
    fn a_pending_snapshot_does_not_compare_points() {
        let tagger = ProductionFileTagger;
        let path = saved_clip("pending-points", ADOBE, "Note", (Some(0.05), Some(0.1)));
        let mut wanted = FileSnapshot::parse("clip.mov");
        wanted.set_comment_loading(true);
        wanted.set_tags(["Food"]);
        let report = tagger.save_reporting_with(&wanted, &path, ADOBE);
        assert!(!report.points_in_comment);
        let saved = tagger.parse_with(&report.path, &FolderInfo::default(), ADOBE);
        assert!(crate::recovery::saved_what_was_wanted(
            &wanted,
            &saved,
            report.points_in_comment
        ));
    }

    /// #424: a frame of a clip whose name leaves no room for `<name>.snap.HH-MM-SS-mmm.jpg` (a
    /// 248-byte name; the frame's would be 270, over the 255-byte limit of ext4 and APFS) says it
    /// was not written; a short name's is written.
    #[cfg(unix)]
    #[test]
    fn a_frame_that_cannot_be_written_says_so() {
        let tagger = ProductionFileTagger;
        let long = clip_named("long-name-frame", &format!("{}.mov", "я".repeat(122)));
        assert!(tagger.save_screenshot(&long, 10_936, b"jpeg").is_err());
        let short = clip_named("short-name-frame", "clip.mov");
        assert!(tagger.save_screenshot(&short, 10_936, b"jpeg").is_ok());
        assert!(screenshot_path(&short, 10_936).exists());
    }

    /// #594: a frame saved again at the same moment replaces the old file instead of writing into
    /// it, so a write that fails part-way cannot cut off the frame saved before. A second name
    /// (hard link) of the old file still reads the old bytes: an in-place write would change it.
    #[test]
    fn a_frame_saved_again_replaces_the_old_file_instead_of_writing_into_it() {
        let tagger = ProductionFileTagger;
        let path = clip_named("frame-again", "clip.mov");
        tagger.save_screenshot(&path, 5_000, b"good").unwrap();
        let frame = screenshot_path(&path, 5_000);
        let witness = path.with_file_name("witness.bin");
        std::fs::hard_link(&frame, &witness).unwrap();

        tagger.save_screenshot(&path, 5_000, b"newer").unwrap();

        assert_eq!(std::fs::read(&frame).unwrap(), b"newer");
        assert_eq!(
            std::fs::read(&witness).unwrap(),
            b"good",
            "the old file was written into"
        );
        let leftovers: Vec<_> = std::fs::read_dir(path.parent().unwrap())
            .unwrap()
            .filter_map(|e| e.ok())
            .filter(|e| e.file_name().to_string_lossy().ends_with(".tmp"))
            .collect();
        assert!(leftovers.is_empty(), "no scratch file left");
    }

    /// #526: a tag that leaves the clip's own name short enough (235 bytes) but would make its
    /// frame's name too long for ext4 (257 bytes) keeps the clip's name, and says so; its comment
    /// is still written. Before, the clip was renamed and the frame stayed under the old name, no
    /// longer shown for it.
    #[cfg(unix)]
    #[test]
    fn a_rename_that_would_leave_a_frame_behind_is_refused() {
        let tagger = ProductionFileTagger;
        let path = clip_named(
            "long-name-frame-rename",
            &format!("{}.mov", "Б".repeat(113)),
        );
        tagger
            .save_screenshot(&path, 5_000, b"jpeg")
            .expect("the frame fits the old name");
        let mut wanted = tagger.parse_with(&path, &FolderInfo::default(), TEXT);
        wanted.set_tags(["pick"]);
        wanted.set_comment("Вода в кадре".to_string());
        assert!(wanted.file_name().len() <= 255, "the clip's new name fits");

        let report = tagger.save_reporting_with(&wanted, &path, TEXT);

        assert!(report.name_too_long);
        assert_eq!(report.path, path, "not renamed");
        assert!(path.exists());
        assert_eq!(
            screenshot_positions(&path),
            vec![5_000],
            "the frame stays with it"
        );
        // The rest of the save is written, as when a rename fails.
        let saved = tagger.parse_with(&path, &FolderInfo::default(), TEXT);
        assert_eq!(saved.comment(), "Вода в кадре");
    }

    /// #622: a side file another program holds open cannot follow the clip, so the clip is not
    /// renamed and the files that did move go back: the frame, the comment text file and the
    /// subtitles all stay under the old name, and the rest of the save is written. Before, the
    /// clip was renamed and the held subtitles stayed behind, said nowhere.
    #[test]
    fn a_held_side_file_keeps_the_clip_and_all_its_files_under_the_old_name() {
        let tagger = ProductionFileTagger;
        let path = clip_named("held-sidecar", "clip.mov");
        crate::recovery::use_dir_on_this_thread(path.with_file_name("recovery"));
        tagger
            .save_screenshot(&path, 5_000, b"jpeg")
            .expect("a frame");
        crate::comment::save_comment(&path, "old note");
        let srt = crate::subtitles::SubtitleFormat::Srt.path(&path);
        std::fs::write(&srt, "1\n00:00:00,000 --> 00:00:01,000\nHi\n").unwrap();
        crate::tags::hold_on_this_thread(&srt);
        let mut wanted = tagger.parse_with(&path, &FolderInfo::default(), TEXT);
        wanted.set_tags(["pick"]);
        wanted.set_comment("new note".to_string());

        let report = tagger.save_reporting_with(&wanted, &path, TEXT);

        assert_eq!(report.path, path, "not renamed");
        assert!(path.exists());
        assert!(!path.with_file_name("pick.clip.mov").exists());
        assert!(srt.exists(), "the held subtitles stay with it");
        assert_eq!(
            screenshot_positions(&path),
            vec![5_000],
            "the frame came back"
        );
        let dir = path.parent().unwrap();
        let mut names: Vec<String> = std::fs::read_dir(dir)
            .unwrap()
            .filter_map(|e| e.ok()?.file_name().into_string().ok())
            .filter(|n| n.starts_with("pick."))
            .collect();
        names.sort();
        assert!(
            names.is_empty(),
            "nothing waits under the new name: {names:?}"
        );
        let saved = tagger.parse_with(&path, &FolderInfo::default(), TEXT);
        assert_eq!(
            saved.comment(),
            "new note",
            "the rest of the save is written"
        );
        let intents = path.with_file_name("recovery").join("renames");
        assert!(
            std::fs::read_dir(intents).map_or(true, |mut d| d.next().is_none()),
            "no rename is left for the next start"
        );
    }

    /// #526: the same for the saved transcript (and the subtitle files next to it): a rename
    /// that would leave `.soniox.json` behind is refused, so the clip is not transcribed and
    /// paid for again. A name with room for it is renamed, and the transcript goes along.
    #[test]
    fn a_rename_that_would_leave_the_transcript_behind_is_refused() {
        let tagger = ProductionFileTagger;
        let path = clip_named("long-name-transcript", &format!("{}.mov", "A".repeat(240)));
        let transcript = crate::subtitles::transcript_path(&path);
        std::fs::write(&transcript, "{}").expect("transcript");
        let mut wanted = tagger.parse_with(&path, &FolderInfo::default(), TEXT);
        wanted.set_tags(["pick"]);

        let report = tagger.save_reporting_with(&wanted, &path, TEXT);
        assert!(report.name_too_long);
        assert_eq!(report.path, path, "not renamed");
        assert!(transcript.exists(), "kept with the clip");

        let short = clip_named("short-name-transcript", "clip.mov");
        std::fs::write(crate::subtitles::transcript_path(&short), "{}").expect("transcript");
        let mut wanted = tagger.parse_with(&short, &FolderInfo::default(), TEXT);
        wanted.set_tags(["pick"]);
        let report = tagger.save_reporting_with(&wanted, &short, TEXT);
        assert!(!report.name_too_long);
        assert_ne!(report.path, short, "renamed");
        assert!(
            crate::subtitles::transcript_path(&report.path).exists(),
            "went along"
        );
    }

    /// #459, on Windows and macOS: a clip renamed in Explorer only in case (`A001.MOV` →
    /// `A001.mov`) keeps its comment file under the old case. It is read, and a tag change
    /// keeps it instead of deleting it.
    #[cfg(any(windows, target_os = "macos"))]
    #[test]
    fn a_comment_file_in_other_case_is_read_and_kept() {
        let tagger = ProductionFileTagger;
        let path = clip_named("comment-other-case", "A001.mov");
        std::fs::write(path.with_file_name("A001.MOV.comment.txt"), "Note").expect("write");
        let mut snapshot = tagger.parse_with(&path, &FolderInfo::default(), TEXT);
        assert_eq!(snapshot.comment(), "Note", "read");
        snapshot.set_tags(["pick"]);
        let new_path = tagger.save_with(&snapshot, &path, TEXT);
        assert_ne!(new_path, path, "renamed");
        let saved = tagger.parse_with(&new_path, &FolderInfo::default(), TEXT);
        assert_eq!(saved.comment(), "Note", "kept");
    }

    /// #458: a comment file Notepad saved as "ANSI" is read, and a tag change keeps it (as
    /// UTF-8 now) instead of deleting it, with the comment in the text file or in the video.
    #[test]
    fn a_tag_change_keeps_an_ansi_comment() {
        let tagger = ProductionFileTagger;
        // "ANSI" as this system reads it: its code page on Windows, detected elsewhere.
        let Some((text, encoding)) = crate::text_encoding::ansi_sample() else {
            return;
        };
        for (name, storage) in [("text", TEXT), ("adobe", ADOBE)] {
            let path = clip_named(&format!("ansi-comment-{name}"), "goat.mov");
            let (ansi, _, _) = encoding.encode(text);
            std::fs::write(crate::comment::comment_path(&path), &*ansi).expect("write");
            let mut snapshot = tagger.parse_with(&path, &FolderInfo::default(), storage);
            assert_eq!(snapshot.comment(), text, "{name}: read");
            snapshot.set_tags(["pick"]);
            let new_path = tagger.save_with(&snapshot, &path, storage);
            assert_ne!(new_path, path, "{name}: renamed");
            let saved = tagger.parse_with(&new_path, &FolderInfo::default(), storage);
            assert_eq!(saved.comment(), text, "{name}: kept");
        }
    }

    /// #463: a screenshot's prefix is matched exactly, and in other case only where the file
    /// system ignores case.
    #[test]
    fn a_screenshot_prefix_matches_in_other_case_where_the_file_system_ignores_it() {
        let prefix = "A001.mov.snap.";
        assert_eq!(
            strip_prefix_as_the_file_system("A001.mov.snap.00-00-10-936.jpg", prefix),
            Some("00-00-10-936.jpg")
        );
        let other_case = strip_prefix_as_the_file_system("A001.MOV.snap.00-00-10-936.jpg", prefix);
        if super::super::folder_info::FILE_SYSTEM_IGNORES_CASE {
            assert_eq!(other_case, Some("00-00-10-936.jpg"));
        } else {
            assert_eq!(other_case, None);
        }
        assert_eq!(
            strip_prefix_as_the_file_system("B.mov.snap.x.jpg", prefix),
            None
        );
        assert_eq!(strip_prefix_as_the_file_system("A001", prefix), None);
    }

    /// #463, on Windows and macOS: a clip renamed outside frename only in case keeps its
    /// screenshots and subtitles: they are found, and a tag change takes them along.
    #[cfg(any(windows, target_os = "macos"))]
    #[test]
    fn sidecars_in_other_case_are_found_and_kept() {
        let tagger = ProductionFileTagger;
        let path = clip_named("sidecars-other-case", "A001.mov");
        std::fs::write(
            path.with_file_name("A001.MOV.snap.00-00-01-000.jpg"),
            b"jpeg",
        )
        .expect("write");
        std::fs::write(
            path.with_file_name("A001.SRT"),
            "1\n00:00:00,000 --> 00:00:01,000\nHi\n",
        )
        .expect("write");
        assert_eq!(screenshot_positions(&path), vec![1_000]);
        let names: Vec<String> = std::fs::read_dir(path.parent().expect("folder"))
            .expect("list")
            .filter_map(|e| e.ok()?.file_name().into_string().ok())
            .collect();
        let file = crate::File::from_path_with_folder_info(
            &path,
            std::time::SystemTime::now(),
            &FolderInfo::new(names),
        );
        assert!(file.has_subtitles(), "subtitles found");
        let mut snapshot = tagger.parse_with(&path, &FolderInfo::default(), TEXT);
        snapshot.set_tags(["pick"]);
        let new_path = tagger.save_with(&snapshot, &path, TEXT);
        assert_ne!(new_path, path, "renamed");
        assert_eq!(
            screenshot_positions(&new_path),
            vec![1_000],
            "screenshot kept"
        );
        assert!(
            crate::subtitles::existing_subtitle_path(&new_path).is_some(),
            "subtitles kept"
        );
    }

    #[test]
    fn a_failed_rename_keeps_the_comment_with_the_video() {
        let tagger = ProductionFileTagger;
        let path = clip_named("rename-fails", "goat.mov");
        crate::comment::save_comment(&path, "note");
        // A folder under the new name makes the rename fail, as a clip Premiere holds would.
        std::fs::create_dir(path.with_file_name("Food.goat.mov")).expect("folder");
        let mut snapshot = tagger.parse_with(&path, &FolderInfo::default(), TEXT);
        snapshot.set_tags(["Food"]);
        assert_eq!(tagger.save_with(&snapshot, &path, TEXT), path);
        assert_eq!(crate::comment::load_comment(&path), "note");
        assert!(!path.with_file_name("Food.goat.mov.comment.txt").exists());
    }

    #[test]
    fn a_text_file_with_only_the_in_out_line_never_replaces_the_videos_comment() {
        // The Premiere description is in the video; comments are then kept in text files and
        // an in point is set, which writes a text file holding only the line.
        let tagger = ProductionFileTagger;
        let path = clip_named("line-only-text", "goat.mov");
        let mut snapshot = tagger.parse_with(&path, &FolderInfo::default(), ADOBE);
        snapshot.set_comment("Premiere note".to_string());
        let path = tagger.save_with(&snapshot, &path, ADOBE);
        let mut snapshot = tagger.parse_with(&path, &FolderInfo::default(), TEXT);
        snapshot.set_segment_start(Some(0.05));
        let path = tagger.save_with(&snapshot, &path, TEXT);
        assert_eq!(
            crate::comment::load_comment(&path),
            "In/Out: 00:00:00.050 – end"
        );

        // Read with comments in the video, the video's comment is still the comment.
        let in_video = MetadataStorage {
            comment: CommentStorage::InVideo,
            in_out: InOutStorage::Comment,
        };
        let back = tagger.parse_with(&path, &FolderInfo::default(), in_video);
        assert_eq!(back.comment(), "Premiere note");
        assert_eq!(points(&back), (Some(0.05), None));

        // Moving comments into the video merges the line in; the description stays.
        let into_video = MetadataMove::Comments(CommentStorage::InVideo);
        assert!(tagger.metadata_move_needed(&path, into_video));
        let path = tagger.move_metadata(&path, into_video);
        assert_eq!(
            crate::metadata::xmp_comment(&path),
            "Premiere note\nIn/Out: 00:00:00.050 – end"
        );
        assert!(!crate::comment::comment_path(&path).exists());
    }

    #[test]
    fn moving_comments_to_text_files_takes_the_videos_comment_past_a_line_only_text_file() {
        let tagger = ProductionFileTagger;
        let path = clip_named("line-only-text-out", "goat.mov");
        let mut snapshot = tagger.parse_with(&path, &FolderInfo::default(), ADOBE);
        snapshot.set_comment("Premiere note".to_string());
        let path = tagger.save_with(&snapshot, &path, ADOBE);
        crate::comment::save_comment(&path, "In/Out: 00:00:00.050 – end");

        let into_text = MetadataMove::Comments(CommentStorage::TextFile);
        assert!(tagger.metadata_move_needed(&path, into_text));
        let path = tagger.move_metadata(&path, into_text);
        assert_eq!(
            crate::comment::load_comment(&path),
            "Premiere note\nIn/Out: 00:00:00.050 – end"
        );
        assert_eq!(crate::metadata::xmp_comment(&path), "");
    }

    /// Issue #84: a tag change that renames a clip onto a name another clip (or its comment
    /// sidecar) already has must not silently replace it. This is the main save path
    /// (`save_with`, reached on every tag change), not the "move in/out out of name" action.
    #[test]
    fn saving_a_name_another_clip_has_does_not_overwrite_it_or_its_comment() {
        let tagger = ProductionFileTagger;
        let path = clip_named("save-name-taken", "old.mov");
        crate::comment::save_comment(&path, "mine");

        let mut snapshot = tagger.parse_with(&path, &FolderInfo::default(), ADOBE);
        snapshot.set_tags(["Goat"]);
        let target_name = snapshot.file_name();
        let other = path.with_file_name(&target_name);
        std::fs::write(&other, b"another clip").expect("write");
        crate::comment::save_comment(&other, "not mine");

        let result = tagger.save_with(&snapshot, &path, ADOBE);

        assert_eq!(result, path, "refused: the clip is left where it was");
        assert!(path.exists(), "the clip itself is not lost");
        assert_eq!(
            crate::comment::load_comment(&path),
            "mine",
            "nor its comment"
        );
        assert_eq!(
            std::fs::read(&other).expect("read"),
            b"another clip",
            "the other clip is untouched"
        );
        assert_eq!(crate::comment::load_comment(&other), "not mine");
    }

    /// Folder info as a scan builds it: the listing's sizes and times, and the tag file's list.
    fn scan_info(folder: &Path) -> FolderInfo {
        let mut names = Vec::new();
        let mut stats = std::collections::HashMap::new();
        for entry in std::fs::read_dir(folder).expect("folder").flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            let metadata = entry.metadata().expect("metadata");
            if metadata.is_file() {
                let modified =
                    crate::metadata::cache::modified_ms(metadata.modified().expect("time"));
                stats.insert(name.clone(), (metadata.len(), modified));
            }
            names.push(name);
        }
        FolderInfo::for_scan(names, stats, crate::FolderTagStore::read_file_cache(folder))
    }

    /// A clip whose XMP holds `comment`, written as the app would.
    fn commented_clip(test: &str, comment: &str) -> PathBuf {
        let tagger = ProductionFileTagger;
        let path = clip_named(test, "goat.mov");
        let mut snapshot = tagger.parse_with(&path, &FolderInfo::default(), ADOBE);
        snapshot.set_comment(comment.to_string());
        tagger.save_with(&snapshot, &path, ADOBE)
    }

    #[test]
    fn a_scan_takes_xmp_from_the_file_list_and_defers_the_rest() {
        let tagger = ProductionFileTagger;
        let path = commented_clip("scan-cache", "goat");
        let folder = path.parent().expect("folder").to_path_buf();

        // Saving recorded the file in the list, so the scan knows its comment unopened.
        let hit = tagger.parse_with(&path, &scan_info(&folder), ADOBE);
        assert!(!hit.comment_loading());
        assert_eq!(hit.comment(), "goat");

        // Without a line for it, the scan leaves the file for later rather than opening it.
        crate::FolderTagStore::update_file_cache(
            &folder,
            &[file_name(&path).to_string()],
            Vec::new(),
        );
        let miss = tagger.parse_with(&path, &scan_info(&folder), ADOBE);
        assert!(miss.comment_loading());
        assert_eq!(miss.comment(), "");

        // Reading it later gives the comment, and records it for the next scan.
        let items = [(path.clone(), miss)];
        let resolved = tagger.load_comments(&items);
        assert_eq!(resolved[0].comment(), "goat");
        assert!(!resolved[0].comment_loading());
        assert_eq!(
            tagger
                .parse_with(&path, &scan_info(&folder), ADOBE)
                .comment(),
            "goat"
        );
    }

    #[test]
    fn a_failed_rename_still_records_the_comment_the_video_took() {
        let tagger = ProductionFileTagger;
        let path = clip_named("rename-fails-cache", &format!("{}.mov", "a".repeat(200)));
        let folder = path.parent().expect("folder").to_path_buf();
        // Saved twice: the second save finds an XMP packet and keeps the file's size.
        for comment in ["first", "C1"] {
            let mut snapshot = tagger.parse_with(&path, &FolderInfo::default(), ADOBE);
            snapshot.set_comment(comment.to_string());
            assert_eq!(tagger.save_with(&snapshot, &path, ADOBE), path);
        }

        // A name past the file system's limit makes the rename fail after the video took the
        // comment, as a clip Premiere holds does.
        let mut snapshot = tagger.parse_with(&path, &FolderInfo::default(), ADOBE);
        snapshot.set_comment("C2".to_string());
        snapshot.set_tags(["b".repeat(60)]);
        assert_eq!(tagger.save_with(&snapshot, &path, ADOBE), path);
        assert_eq!(
            crate::metadata::xmp_comment(&path),
            "C2",
            "the video took it"
        );

        // The next scan shows what the video holds, and saving it keeps it there (#502).
        let scanned = tagger.parse_with(&path, &scan_info(&folder), ADOBE);
        assert_eq!(scanned.comment(), "C2");
        let path = tagger.save_with(&scanned, &path, ADOBE);
        assert_eq!(crate::metadata::xmp_comment(&path), "C2");
    }

    /// #820: a `.frename` that cannot be written keeps its old line for the clip, and the save
    /// keeps the clip's size and time. The next scan must not take the old values from the line.
    #[test]
    fn a_tag_file_that_cannot_be_written_does_not_bring_the_old_comment_back() {
        let (path, folder) = clip_listed_with("stale-line", "C1");
        // A folder where the scratch file goes refuses every write of `.frename`.
        std::fs::create_dir(folder.join(".frename.tmp")).expect("in the way");
        let modified = || {
            std::fs::metadata(&path)
                .expect("clip")
                .modified()
                .expect("time")
        };
        let listed = modified();

        save_comment_and_in_point(&path, "C1", Some(0.05));
        let moved = modified();
        assert_read_from_the_video(&path);
        assert!(moved > listed);
        assert!(moved < listed + std::time::Duration::from_secs(3));

        save_comment_and_in_point(&path, "C2", Some(0.05));
        assert_read_from_the_video(&path);
        assert_eq!(modified(), moved, "moved once: the line no longer matches");
        assert_eq!(crate::metadata::xmp_comment(&path), "C2");
    }

    /// #819: a read-only `.frename` keeps its lines too, on every system now.
    #[test]
    fn a_read_only_tag_file_does_not_bring_the_old_comment_back() {
        let (path, folder) = clip_listed_with("locked-line", "C1");
        let tag_file = folder.join(".frename");
        let mut permissions = std::fs::metadata(&tag_file).expect("meta").permissions();
        permissions.set_readonly(true);
        std::fs::set_permissions(&tag_file, permissions.clone()).expect("lock");

        save_comment_and_in_point(&path, "C2", None);

        let lines = crate::FolderTagStore::read_file_cache(&folder);
        assert_eq!(lines[0].comment, "C1", "the file is not replaced");
        assert_read_from_the_video(&path);
        assert_eq!(crate::metadata::xmp_comment(&path), "C2");
        #[allow(clippy::permissions_set_readonly_false)]
        permissions.set_readonly(false);
        std::fs::set_permissions(&tag_file, permissions).expect("unlock");
    }

    /// #820: a typo in a hand edit hides the old line until it is corrected (as a program that
    /// holds the file does until it lets go).
    #[test]
    fn a_tag_file_that_cannot_be_read_does_not_bring_the_old_comment_back() {
        let (path, folder) = clip_listed_with("hidden-line", "C1");
        let tag_file = folder.join(".frename");
        let contents = std::fs::read(&tag_file).expect("tag file");
        std::fs::write(&tag_file, "tags = [ oops").expect("typo");

        save_comment_and_in_point(&path, "C2", None);

        std::fs::write(&tag_file, contents).expect("corrected");
        assert_read_from_the_video(&path);
        assert_eq!(crate::metadata::xmp_comment(&path), "C2");
    }

    /// #820: the same for a link to a shared tag file on a drive that is away for now.
    #[cfg(unix)]
    #[test]
    fn a_tag_file_on_a_drive_that_is_away_does_not_bring_the_old_comment_back() {
        let (path, folder) = clip_listed_with("line-away", "C1");
        let (tag_file, away) = (folder.join(".frename"), folder.join("away"));
        std::fs::rename(&tag_file, &away).expect("shared");
        std::os::unix::fs::symlink(folder.join("shared"), &tag_file).expect("link");

        save_comment_and_in_point(&path, "C2", None);

        std::fs::rename(&away, folder.join("shared")).expect("the drive is back");
        assert_read_from_the_video(&path);
        assert_eq!(crate::metadata::xmp_comment(&path), "C2");
    }

    /// #820: leaving a clip saves it, so a save that changes nothing in the video must not change
    /// its date, nor must "Reset cache and reload".
    #[test]
    fn a_tag_file_that_cannot_be_read_does_not_change_the_date_of_an_unchanged_clip() {
        let (path, folder) = clip_listed_with("hidden-line-unchanged", "C1");
        let modified = || {
            std::fs::metadata(&path)
                .expect("clip")
                .modified()
                .expect("time")
        };
        let before = modified();
        std::fs::write(folder.join(".frename"), "tags = [ oops").expect("typo");

        save_comment_and_in_point(&path, "C1", None);
        crate::metadata::cache::reload_line(&path);

        assert_eq!(modified(), before);
    }

    /// A clip with `comment` in the video and in its file list line. Saved twice: the second save
    /// finds an XMP packet, so it and the later ones keep the file's size.
    fn clip_listed_with(dir: &str, comment: &str) -> (PathBuf, PathBuf) {
        let path = clip_named(dir, "clip.mov");
        save_comment_and_in_point(&path, "first", None);
        save_comment_and_in_point(&path, comment, None);
        let folder = path.parent().expect("folder").to_path_buf();
        let lines = crate::FolderTagStore::read_file_cache(&folder);
        assert_eq!(lines[0].comment, comment);
        (path, folder)
    }

    fn save_comment_and_in_point(path: &Path, comment: &str, start: Option<f32>) {
        let tagger = ProductionFileTagger;
        let mut snapshot = tagger.parse_with(path, &FolderInfo::default(), ADOBE);
        snapshot.set_comment(comment.to_string());
        snapshot.set_segment_start(start);
        assert_eq!(tagger.save_with(&snapshot, path, ADOBE), path);
    }

    /// The next scan takes nothing from the clip's file list line.
    fn assert_read_from_the_video(path: &Path) {
        let folder = path.parent().expect("folder");
        let scanned = ProductionFileTagger.parse_with(path, &scan_info(folder), ADOBE);
        assert!(
            scanned.comment_loading(),
            "from the line: {:?}",
            scanned.comment()
        );
    }

    #[test]
    fn a_failed_rename_does_not_let_an_old_text_file_win_over_the_new_comment() {
        let tagger = ProductionFileTagger;
        let path = clip_named("rename-fails-text", &format!("{}.mov", "a".repeat(200)));
        // A text file left from before comments were kept in the video: it wins when read.
        crate::comment::save_comment(&path, "C1");
        let mut snapshot = tagger.parse_with(&path, &FolderInfo::default(), ADOBE);
        assert_eq!(snapshot.comment(), "C1");

        // A name past the file system's limit makes the rename fail, as Premiere holding it does.
        snapshot.set_comment("C2".to_string());
        snapshot.set_tags(["b".repeat(60)]);
        assert_eq!(tagger.save_with(&snapshot, &path, ADOBE), path);
        let back = tagger.parse_with(&path, &FolderInfo::default(), ADOBE);
        assert_eq!(back.comment(), "C2", "the old text file came back (#509)");
    }

    /// #520: a clip renamed outside frename while open gets nothing written under its old
    /// name: no comment text file, which would win over the comment of a clip that later comes
    /// in under that name. The save says the clip is gone.
    #[test]
    fn a_clip_renamed_outside_while_open_gets_no_text_file_under_its_old_name() {
        for storage in [ADOBE, TEXT] {
            let tagger = ProductionFileTagger;
            let path = clip_named("gone-while-open", "a.mov");
            let mut snapshot = tagger.parse_with(&path, &FolderInfo::default(), storage);
            std::fs::rename(&path, path.with_file_name("b.mov")).expect("renamed outside");

            snapshot.set_comment("old note".to_string());
            snapshot.set_tags(["pick"]);
            let saved = tagger.save_reporting_with(&snapshot, &path, storage);
            assert_eq!(saved.path, path, "{storage:?}");
            assert!(saved.gone, "{storage:?}");
            assert!(
                !crate::comment::comment_path(&path).exists(),
                "a text file for a clip that is not there ({storage:?})"
            );
            assert!(!path.with_file_name("pick.a.mov").exists(), "{storage:?}");
        }
    }

    #[test]
    fn a_line_that_no_longer_matches_the_file_is_not_trusted() {
        let tagger = ProductionFileTagger;
        let path = commented_clip("scan-stale", "goat");
        let folder = path.parent().expect("folder").to_path_buf();
        let mut line = crate::FolderTagStore::read_file_cache(&folder)
            .pop()
            .expect("line");
        line.size += 1;
        line.comment = "stale".into();
        crate::FolderTagStore::update_file_cache(&folder, &[], vec![line]);

        let snapshot = tagger.parse_with(&path, &scan_info(&folder), ADOBE);
        assert!(snapshot.comment_loading(), "a changed file is read again");
    }

    /// #806: tagging an online-only clip leaves its marker count, in the row and in the list.
    #[test]
    fn a_tagged_online_only_clip_keeps_its_marker_count() {
        let tagger = ProductionFileTagger;
        let path = clip_named("online-only-tag", "goat.mov");
        let folder = path.parent().expect("folder").to_path_buf();
        let known = Default::default();
        crate::metadata::save_markers(&path, &[crate::Marker::new(100)], &known).expect("marker");
        crate::metadata::make_online_only_on_this_thread(&path);
        let mut snapshot = tagger.parse_with(&path, &scan_info(&folder), TEXT);
        assert_eq!(snapshot.marker_count(), 1);
        snapshot.set_tags(["pick"]);
        crate::metadata::make_online_only_on_this_thread(&path.with_file_name("pick.goat.mov"));

        let saved = tagger.save_with(&snapshot, &path, TEXT);

        assert_eq!(file_name(&saved), "pick.goat.mov");
        let row = tagger.parse_with(&saved, &FolderInfo::default(), TEXT);
        assert_eq!(row.marker_count(), 1);
        let scanned = tagger.parse_with(&saved, &scan_info(&folder), TEXT);
        assert!(!scanned.comment_loading());
        assert_eq!(scanned.marker_count(), 1);
    }

    /// A clip with a comment and points in its video, online-only and not in the file list, as a
    /// folder load leaves it.
    fn unread_clip(test: &str) -> (PathBuf, FileSnapshot) {
        let tagger = ProductionFileTagger;
        let path = clip_named(test, "goat.mov");
        let mut held = tagger.parse_with(&path, &FolderInfo::default(), ADOBE);
        held.set_comment("In the video".to_string());
        held.set_segment_start(Some(0.05));
        held.set_segment_end(Some(0.1));
        tagger.save_with(&held, &path, ADOBE);
        let folder = path.parent().expect("folder");
        crate::FolderTagStore::update_file_cache(folder, &["goat.mov".to_string()], vec![]);
        crate::metadata::make_online_only_on_this_thread(&path);
        crate::metadata::make_online_only_on_this_thread(&path.with_file_name("pick.goat.mov"));
        let deferred = tagger.parse_with(&path, &scan_info(folder), ADOBE);
        let items = [(path.clone(), deferred)];
        let snapshot = crate::metadata::cache::resolve_batch(&items, ADOBE).remove(0);
        assert_eq!(snapshot.comment(), "");
        (path, snapshot)
    }

    /// The clip as it reads once it is downloaded: the mark is on the test's own thread only.
    fn downloaded(path: &Path) -> FileSnapshot {
        let path = path.to_path_buf();
        std::thread::spawn(move || {
            ProductionFileTagger.parse_with(&path, &FolderInfo::default(), ADOBE)
        })
        .join()
        .expect("read")
    }

    /// #811: the empty comment of a clip that could not be read is not written over the one in
    /// the video, whether the snapshot went through the tag panel, the recovery file or neither.
    #[test]
    fn tagging_an_unread_clip_leaves_the_comment_and_points_in_the_video() {
        let tagger = ProductionFileTagger;
        for test in ["unread-plain", "unread-tag-panel", "unread-recovery"] {
            let (path, mut snapshot) = unread_clip(test);
            snapshot.set_tags(["pick"]);
            let wanted = match test {
                "unread-tag-panel" => {
                    let store = crate::FolderTagStore::for_folder(path.parent().expect("folder"));
                    crate::tags::TagList::new(store, snapshot).file_snapshot()
                }
                "unread-recovery" => crate::recovery::Entry::new(&path, &snapshot)
                    .expect("entry")
                    .snapshot(),
                _ => snapshot,
            };

            let report = tagger.save_reporting_with(&wanted, &path, ADOBE);

            assert_eq!(file_name(&report.path), "pick.goat.mov", "{test}");
            let read_back = downloaded(&report.path);
            assert_eq!(read_back.comment(), "In the video", "{test}");
            assert!(!read_back.segment().is_empty(), "{test}");
            assert!(
                crate::recovery::saved_what_was_wanted(
                    &wanted,
                    &read_back,
                    report.points_in_comment
                ),
                "{test}: not told as lost"
            );
        }
    }

    /// What the editor types into the empty box goes below the comment they could not see, and
    /// both are still there after the next save.
    #[test]
    fn a_comment_typed_on_an_unread_clip_joins_the_one_in_the_video() {
        let tagger = ProductionFileTagger;
        let (path, mut wanted) = unread_clip("unread-typed");
        wanted.set_comment("Typed".to_string());

        let report = tagger.save_reporting_with(&wanted, &path, ADOBE);

        let mut read_back = downloaded(&report.path);
        assert_eq!(read_back.comment(), "In the video\n\nTyped");
        assert!(!read_back.segment().is_empty());
        assert!(!crate::comment::comment_path(&path).exists());

        // The same edits again, from the recovery file: the text is not added twice.
        tagger.save_with(&wanted, &path, ADOBE);
        assert_eq!(downloaded(&path).comment(), "In the video\n\nTyped");

        read_back.set_tags(["pick"]);
        let tagged = tagger.save_with(&read_back, &path, ADOBE);
        assert_eq!(downloaded(&tagged).comment(), "In the video\n\nTyped");
    }

    /// Typed while the video could not be opened, the comment waits in the text file. The save that
    /// moves it into the video, here one that only adds a tag, keeps the comment there.
    #[test]
    fn a_comment_in_the_text_file_of_an_unread_clip_joins_the_one_in_the_video() {
        let tagger = ProductionFileTagger;
        let (path, _) = unread_clip("unread-offline");
        crate::comment::save_comment(&path, "Typed");
        let mut snapshot = tagger.parse_with(&path, &FolderInfo::default(), ADOBE);
        assert_eq!(snapshot.comment(), "Typed");
        snapshot.set_tags(["pick"]);

        let tagged = tagger.save_with(&snapshot, &path, ADOBE);

        let read_back = downloaded(&tagged);
        assert_eq!(read_back.comment(), "In the video\n\nTyped");
        assert!(!read_back.segment().is_empty());
    }

    /// An AI description of a clip that was not read yet keeps the editor's comment.
    #[test]
    fn an_ai_block_on_an_unread_clip_keeps_the_comment_in_the_video() {
        let (path, mut wanted) = unread_clip("unread-described");
        wanted.set_comment("AI: A goat.".to_string());

        let report = ProductionFileTagger.save_reporting_with(&wanted, &path, ADOBE);

        let read_back = downloaded(&report.path);
        assert_eq!(read_back.comment(), "In the video\n\nAI: A goat.");
    }

    /// Points set on an unread clip win over an `In/Out:` line in its comment, which stays.
    #[test]
    fn points_set_on_an_unread_clip_replace_the_line_in_its_comment() {
        let tagger = ProductionFileTagger;
        let (path, mut wanted) = unread_clip("unread-line");
        let clip = path.clone();
        std::thread::spawn(move || {
            crate::metadata::set_xmp_comment(&clip, "Note\nIn/Out: 00:00:00.050 – 00:00:00.100")
        })
        .join()
        .expect("line");
        wanted.set_segment_start(Some(0.02));
        wanted.set_segment_end(Some(0.15));

        tagger.save_with(&wanted, &path, ADOBE);

        let read_back = downloaded(&path);
        assert_eq!(read_back.comment(), "Note");
        assert_eq!(read_back.segment_start(), Some(0.02));

        // Known now: taking the points away again removes them.
        let mut cleared =
            crate::metadata::completed_from_video(&path, &wanted, ADOBE).expect("completed");
        cleared.set_segment(Default::default());
        tagger.save_with(&cleared, &path, ADOBE);
        assert!(downloaded(&path).segment().is_empty());
    }

    /// The points of an unread clip known from its text file, which holds nothing else, win over an
    /// old line in the video's comment, and that comment stays.
    #[test]
    fn a_points_only_text_file_of_an_unread_clip_wins_over_the_line_in_the_video() {
        let tagger = ProductionFileTagger;
        let (path, _) = unread_clip("unread-text-line");
        let clip = path.clone();
        std::thread::spawn(move || {
            crate::metadata::set_xmp_comment(&clip, "Note\nIn/Out: 00:00:00.050 – 00:00:00.100")
        })
        .join()
        .expect("line");
        crate::comment::save_comment(&path, "In/Out: 00:00:00.030 – 00:00:00.150");
        let mut snapshot = tagger.parse_with(&path, &FolderInfo::default(), ADOBE);
        snapshot.set_tags(["pick"]);

        let tagged = tagger.save_with(&snapshot, &path, ADOBE);

        let read_back = downloaded(&tagged);
        assert_eq!(read_back.comment(), "Note");
        assert_eq!(read_back.segment_start(), Some(0.03));
    }

    /// A marker in the video that a clip with points kept in the comment does not show is not
    /// brought up by a comment typed on it.
    #[test]
    fn a_comment_typed_on_an_unread_clip_does_not_bring_up_a_hidden_marker() {
        let (path, _) = unread_clip("unread-hidden-marker");
        let storage = MetadataStorage {
            comment: CommentStorage::InVideo,
            in_out: InOutStorage::Comment,
        };
        let tagger = ProductionFileTagger;
        let mut wanted = tagger.parse_with(&path, &FolderInfo::default(), storage);
        wanted.set_comment("Typed".to_string());

        tagger.save_with(&wanted, &path, storage);

        let in_video = std::thread::spawn(move || crate::metadata::xmp_comment(&path));
        assert_eq!(in_video.join().expect("read"), "In the video\n\nTyped");
    }

    /// Points kept in the comment, set on an unread clip, do not replace the comment.
    #[test]
    fn points_set_on_an_unread_clip_keep_its_comment() {
        let (path, _) = unread_clip("unread-points");
        let storage = MetadataStorage {
            comment: CommentStorage::InVideo,
            in_out: InOutStorage::Comment,
        };
        let tagger = ProductionFileTagger;
        let mut wanted = tagger.parse_with(&path, &FolderInfo::default(), storage);
        wanted.set_segment_start(Some(3.0));

        tagger.save_with(&wanted, &path, storage);

        let read_back = downloaded(&path);
        assert_eq!(read_back.comment(), "In the video");
        assert_eq!(read_back.segment_start(), Some(3.0));
    }

    #[test]
    fn reloading_replaces_a_stale_line_and_leaves_a_good_one() {
        let tagger = ProductionFileTagger;
        let path = commented_clip("reload", "goat");
        let folder = path.parent().expect("folder").to_path_buf();
        assert!(
            !tagger.reload_metadata(&path),
            "saving wrote a matching line"
        );

        let mut line = crate::FolderTagStore::read_file_cache(&folder)
            .pop()
            .expect("line");
        line.comment = "stale".into();
        crate::FolderTagStore::update_file_cache(&folder, &[], vec![line]);
        assert!(tagger.reload_metadata(&path));
        let line = crate::FolderTagStore::read_file_cache(&folder)
            .pop()
            .expect("line");
        assert_eq!(line.comment, "goat", "read again from the video");
    }

    #[test]
    fn a_comment_edited_in_the_file_list_is_shown_and_saved_into_the_video() {
        let tagger = ProductionFileTagger;
        let path = commented_clip("scan-ai-edit", "goat");
        let folder = path.parent().expect("folder").to_path_buf();
        let mut line = crate::FolderTagStore::read_file_cache(&folder)
            .pop()
            .expect("line");
        line.comment = "edited by hand".into();
        crate::FolderTagStore::update_file_cache(&folder, &[], vec![line]);

        let snapshot = tagger.parse_with(&path, &scan_info(&folder), ADOBE);
        assert_eq!(snapshot.comment(), "edited by hand");
        let path = tagger.save_with(&snapshot, &path, ADOBE);
        assert_eq!(
            tagger
                .parse_with(&path, &FolderInfo::default(), ADOBE)
                .comment(),
            "edited by hand"
        );
    }

    #[test]
    fn saving_a_file_whose_xmp_was_not_read_keeps_its_comment_and_tag() {
        let tagger = ProductionFileTagger;
        let path = commented_clip("scan-pending-save", "goat");
        let path = {
            let mut snapshot = tagger.parse_with(&path, &FolderInfo::default(), ADOBE);
            snapshot.set_tags(["Commented"]);
            tagger.save_with(&snapshot, &path, ADOBE)
        };
        let folder = path.parent().expect("folder").to_path_buf();
        crate::FolderTagStore::update_file_cache(
            &folder,
            &[file_name(&path).to_string()],
            Vec::new(),
        );

        let pending = tagger.parse_with(&path, &scan_info(&folder), ADOBE);
        assert!(pending.comment_loading());
        let path = tagger.save_with(&pending, &path, ADOBE);
        assert_eq!(file_name(&path), "Commented.goat.mov", "tag kept");
        assert_eq!(
            tagger
                .parse_with(&path, &FolderInfo::default(), ADOBE)
                .comment(),
            "goat",
            "comment kept"
        );
    }

    /// Issue #125 asked whether a cleared comment is really gone from the video, the text file
    /// and the file list. It is: a guard for that path (scan, edit, save, scan again), not a
    /// reproduction of the bug, which was in the workspace (see the folder workspace tests).
    #[test]
    fn a_cleared_comment_stays_cleared_in_the_video_and_the_file_list() {
        let tagger = ProductionFileTagger;
        let cases = ["tiny.mov", "wide.mov", "wide.mp4"]
            .into_iter()
            .flat_map(|clip| {
                [(ADOBE, false), (TEXT, false), (ADOBE, true), (TEXT, true)]
                    .map(|(storage, tag)| (clip, storage, tag))
            });
        for (clip, storage, tag) in cases {
            let fixture = Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("tests/fixtures")
                .join(clip);
            let path = clip_named("cleared", &format!("goat.{}", &clip[clip.len() - 3..]));
            std::fs::copy(fixture, &path).expect("copy fixture");
            let mut snapshot = tagger.parse_with(&path, &FolderInfo::default(), storage);
            snapshot.set_comment("goat".to_string());
            if tag {
                snapshot.set_tags(["Commented"]);
            }
            let path = tagger.save_with(&snapshot, &path, storage);
            let folder = path.parent().expect("folder").to_path_buf();

            // The user opens it from a scan's list, clears the comment and leaves.
            let mut open = tagger.parse_with(&path, &scan_info(&folder), storage);
            assert_eq!(open.comment(), "goat");
            open.set_comment(String::new());
            if tag {
                // Clearing the comment unchecks the commented tag, which renames the clip.
                open.set_tags(Vec::<String>::new());
            }
            let path = tagger.save_with(&open, &path, storage);

            let folder = path.parent().expect("folder").to_path_buf();
            assert_eq!(
                tagger
                    .parse_with(&path, &scan_info(&folder), storage)
                    .comment(),
                "",
                "{clip} {storage:?} {tag}: the next scan reads it empty"
            );
            assert_eq!(
                tagger
                    .parse_with(&path, &FolderInfo::default(), storage)
                    .comment(),
                "",
                "{clip} {storage:?} {tag}: the file itself is empty"
            );
            assert!(
                !crate::comment::comment_path(&path).exists(),
                "{clip} {storage:?} {tag}"
            );
            if storage.comment == CommentStorage::InVideo {
                assert_eq!(metadata::xmp_comment(&path), "");
            }
        }
    }
}
