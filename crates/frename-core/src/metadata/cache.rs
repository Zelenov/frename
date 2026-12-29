//! Keeping the tag file's file list (see [`FolderTagStore`]) in line with the videos' XMP,
//! so a folder scan can take comments, in/out points and marker counts from it instead of
//! opening every file. Clip markers always live in the video, so the list is kept whatever the
//! comment and in/out storage.

use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use super::{xmp, MetadataStorage, XmpSource};
use crate::tags::{CachedFile, FileSnapshot, FolderTagStore};

/// A modification time as the file list stores it: milliseconds since the Unix epoch.
pub fn modified_ms(time: SystemTime) -> u64 {
    time.duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

/// The file list line for the file at `path`: its size and time now, and the XMP it holds.
/// `None` when the file cannot be read, cannot hold XMP, or is a cloud placeholder: those are
/// not read here (a placeholder may keep the line it had, see [`kept_line`]).
fn line_for(path: &Path) -> Option<(CachedFile, xmp::XmpFields)> {
    let fields = xmp::probe(path)?;
    let metadata = std::fs::metadata(path).ok()?;
    let line = CachedFile {
        name: path.file_name()?.to_str()?.to_string(),
        size: metadata.len(),
        modified_ms: modified_ms(metadata.modified().ok()?),
        comment: fields.comment.clone(),
        start: fields.segment.start,
        end: fields.segment.end,
        markers: Some(fields.markers),
    };
    Some((line, fields))
}

/// The file list line for the online-only file at `path`, which cannot be read without
/// downloading it: the line it had as `old_name`, while that still matches the file (#806). A write
/// into the video drops the line first, or moves the file's time ([`forget_line`]), so what it
/// says is still true.
fn kept_line(path: &Path, old_name: &str) -> Option<CachedFile> {
    if !xmp::is_cloud_placeholder(path) {
        return None;
    }
    let name = path.file_name()?.to_str()?.to_string();
    let metadata = std::fs::metadata(path).ok()?;
    let modified = modified_ms(metadata.modified().ok()?);
    FolderTagStore::read_file_cache(path.parent()?)
        .into_iter()
        .find(|line| line.name == old_name)
        .filter(|line| (line.size, line.modified_ms) == (metadata.len(), modified))
        .map(|line| CachedFile { name, ..line })
}

/// The XMP of the file at `path` is about to change. The write keeps the file's time, and often
/// its size, so its old line would still match it. The save replaces that line afterwards
/// ([`refresh_after_save`]), but not one of an online-only file, which is dropped here. `false`
/// when the line may stay, as the tag file cannot be written, or not even read: the write must
/// move the file's time then (#820).
pub(super) fn forget_line(path: &Path) -> bool {
    let (Some(folder), Some(name)) = (path.parent(), path.file_name().and_then(|n| n.to_str()))
    else {
        return true;
    };
    if xmp::is_cloud_placeholder(path) {
        FolderTagStore::update_file_cache(folder, &[name.to_string()], Vec::new())
    } else {
        !FolderTagStore::is_unreadable(folder)
    }
}

/// What the file list knows about the file at `path`, when it is online-only and its line still
/// matches it.
pub(crate) fn line_of_online_only(path: &Path) -> Option<CachedFile> {
    kept_line(path, path.file_name()?.to_str()?)
}

/// The line for the file at `path`, listed as `old_name` so far: read from the file, or for an
/// online-only one the line it had.
fn new_line(path: &Path, old_name: &str) -> Option<CachedFile> {
    match line_for(path) {
        Some((line, _)) => Some(line),
        None => kept_line(path, old_name),
    }
}

/// After a save turned `old` into `new`: re-read `new`'s XMP and put its line in the file
/// list, dropping `old`'s line when the file was renamed. The save may have changed the XMP
/// (and with it the file's size) or the name, and either would make the old line miss.
pub(crate) fn refresh_after_save(old: &Path, new: &Path) {
    if old == new {
        // Also drops the line of a clip that has none now: an older frename may have listed one
        // that cannot hold XMP, and that line still matches the file (#800).
        reload_line(new);
        return;
    }
    let old_name = old.file_name().and_then(|n| n.to_str());
    let line = new_line(new, old_name.unwrap_or_default());
    let remove: Vec<String> = old_name.map(str::to_string).into_iter().collect();
    replace_line(new, &remove, line);
}

/// Drop the file list's line for the file at `path` and read one from the file again. Returns
/// whether the line changed: it was missing, or no longer matched the file.
pub(crate) fn reload_line(path: &Path) -> bool {
    let (Some(folder), Some(name)) = (path.parent(), path.file_name().and_then(|n| n.to_str()))
    else {
        return false;
    };
    let old = FolderTagStore::read_file_cache(folder)
        .into_iter()
        .find(|line| line.name == name);
    let new = new_line(path, name);
    if old == new {
        return false;
    }
    replace_line(path, &[name.to_string()], new);
    true
}

/// Drop the lines named in `remove` and store `line` for the file at `path`. When the tag file
/// cannot be written, an old line that still matches the file would give the next scan the old
/// comment, and a save would write that into the video (#820): a save keeps the file's size and
/// time. So the file's time moves then, and the next scan reads the file itself. A tag file that
/// cannot even be read is up to the write ([`forget_line`]): here it is not known whether the
/// video changed at all.
fn replace_line(path: &Path, remove: &[String], line: Option<CachedFile>) {
    let Some(folder) = path.parent() else { return };
    if FolderTagStore::update_file_cache(folder, remove, line.iter().cloned().collect()) {
        return;
    }
    let Ok(metadata) = std::fs::metadata(path) else {
        return;
    };
    let size_and_time = (metadata.len(), metadata.modified().map_or(0, modified_ms));
    let name = path.file_name().and_then(|n| n.to_str());
    let stale = FolderTagStore::read_file_cache(folder)
        .into_iter()
        // A line of the name the file had counts too: it may get that name back.
        .filter(|old| Some(old.name.as_str()) == name || remove.contains(&old.name))
        .filter(|old| (old.size, old.modified_ms) == size_and_time)
        .any(|old| {
            let new = line.clone().map(|new| CachedFile {
                name: old.name.clone(),
                ..new
            });
            new != Some(old)
        });
    if stale {
        if let Err(e) = xmp::move_time(path) {
            log::error!(
                "{}: its old file list line still matches: {e}",
                path.display()
            );
        }
    }
}

/// Read the XMP a folder scan deferred for each `(path, snapshot)`, once per file, and record
/// what was read in the file list in one write per folder. Returns the resolved snapshots in
/// the same order.
pub(crate) fn resolve_batch(
    items: &[(PathBuf, FileSnapshot)],
    storage: MetadataStorage,
) -> Vec<FileSnapshot> {
    let mut lines: Vec<(PathBuf, CachedFile)> = Vec::new();
    let resolved = items
        .iter()
        .map(|(path, snapshot)| {
            let mut resolved = snapshot.clone();
            if !snapshot.comment_loading() {
                return resolved;
            }
            resolved.set_comment_loading(false);
            let has_text_file = crate::comment::comment_path(path).is_file();
            match line_for(path) {
                Some((line, _)) => {
                    super::load(
                        path,
                        has_text_file,
                        &mut resolved,
                        storage,
                        XmpSource::Cached(&line),
                    );
                    let folder = path.parent().map(Path::to_path_buf).unwrap_or_default();
                    lines.push((folder, line));
                }
                None => super::load(path, has_text_file, &mut resolved, storage, XmpSource::Read),
            }
            resolved
        })
        .collect();

    let mut folders: Vec<PathBuf> = lines.iter().map(|(folder, _)| folder.clone()).collect();
    folders.dedup();
    for folder in folders {
        let upsert = lines
            .iter()
            .filter(|(f, _)| *f == folder)
            .map(|(_, line)| line.clone())
            .collect();
        FolderTagStore::update_file_cache(&folder, &[], upsert);
    }
    resolved
}

#[cfg(test)]
mod tests {
    use super::*;

    /// #800: the line an older frename wrote for a clip that now counts as unable to hold a
    /// comment goes with the clip's next save.
    #[test]
    fn a_clip_that_cannot_hold_xmp_loses_its_old_line() {
        let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/fragmented.mov");
        let dir = crate::test_support::fresh_dir("cache-old-line");
        let clip = dir.join("clip.mov");
        std::fs::copy(fixture, &clip).expect("copy fixture");
        let metadata = std::fs::metadata(&clip).expect("metadata");
        let old = CachedFile {
            name: "clip.mov".to_string(),
            size: metadata.len(),
            modified_ms: modified_ms(metadata.modified().expect("time")),
            comment: "Existing".to_string(),
            start: None,
            end: None,
            markers: Some(2),
        };
        FolderTagStore::update_file_cache(&dir, &[], vec![old]);
        assert_eq!(FolderTagStore::read_file_cache(&dir).len(), 1);

        refresh_after_save(&clip, &clip);

        assert!(FolderTagStore::read_file_cache(&dir).is_empty());
    }

    /// #820: when `.frename` cannot be written, a line that says something else than the video
    /// does not match the clip after a save, under its name or the one it had.
    #[test]
    fn a_line_that_cannot_be_replaced_does_not_match_the_clip() {
        for renamed_to in ["clip.mov", "pick.clip.mov"] {
            let (clip, line) = listed_clip("cache-refused");
            let folder = clip.parent().expect("dir");
            FolderTagStore::update_file_cache(folder, &[], vec![line.clone()]);
            std::fs::create_dir(folder.join(".frename.tmp")).expect("in the way");
            let renamed = folder.join(renamed_to);
            std::fs::rename(&clip, &renamed).expect("rename");

            refresh_after_save(&clip, &renamed);

            let time = std::fs::metadata(&renamed).expect("metadata").modified();
            assert_ne!(modified_ms(time.expect("time")), line.modified_ms);
        }
    }

    /// #820: the same for the line of a clip that has none now (#800).
    #[test]
    fn a_line_a_clip_should_not_have_does_not_match_it() {
        let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/fragmented.mov");
        let (clip, line) = listed_clip("cache-refused-none");
        let folder = clip.parent().expect("dir");
        std::fs::copy(fixture, &clip).expect("copy fixture");
        let metadata = std::fs::metadata(&clip).expect("metadata");
        let before = modified_ms(metadata.modified().expect("time"));
        let line = CachedFile {
            size: metadata.len(),
            modified_ms: before,
            ..line
        };
        FolderTagStore::update_file_cache(folder, &[], vec![line]);
        std::fs::create_dir(folder.join(".frename.tmp")).expect("in the way");

        refresh_after_save(&clip, &clip);

        let time = std::fs::metadata(&clip).expect("metadata").modified();
        assert_ne!(modified_ms(time.expect("time")), before);
    }

    /// A clip whose file list line says it holds a comment, points and two markers. Nothing is in
    /// the video itself, so a line read from it would differ.
    fn listed_clip(dir: &str) -> (PathBuf, CachedFile) {
        let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/tiny.mov");
        let clip = crate::test_support::fresh_dir(dir).join("clip.mov");
        std::fs::copy(fixture, &clip).expect("copy fixture");
        let metadata = std::fs::metadata(&clip).expect("metadata");
        let line = CachedFile {
            name: "clip.mov".to_string(),
            size: metadata.len(),
            modified_ms: modified_ms(metadata.modified().expect("time")),
            comment: "In the video".to_string(),
            start: Some(1.0),
            end: Some(2.0),
            markers: Some(2),
        };
        FolderTagStore::update_file_cache(clip.parent().expect("dir"), &[], vec![line.clone()]);
        (clip, line)
    }

    /// #806: a save of an online-only clip keeps what the list knows about it, under its new
    /// name after a rename.
    #[test]
    fn an_online_only_clip_keeps_its_line() {
        let (clip, line) = listed_clip("cache-online-only");
        let folder = clip.parent().expect("dir");
        xmp::make_online_only_on_this_thread(&clip);

        refresh_after_save(&clip, &clip);
        assert_eq!(
            FolderTagStore::read_file_cache(folder),
            std::slice::from_ref(&line)
        );

        let renamed = folder.join("beach.clip.mov");
        std::fs::rename(&clip, &renamed).expect("rename");
        xmp::make_online_only_on_this_thread(&renamed);
        refresh_after_save(&clip, &renamed);
        let name = "beach.clip.mov".to_string();
        assert_eq!(
            FolderTagStore::read_file_cache(folder),
            [CachedFile { name, ..line }]
        );
    }

    /// The online-only clip was changed elsewhere: the line is about the clip as it was.
    #[test]
    fn an_online_only_clip_that_changed_loses_its_line() {
        let (clip, line) = listed_clip("cache-online-only-changed");
        let folder = clip.parent().expect("dir");
        let size = line.size + 1;
        FolderTagStore::update_file_cache(folder, &[], vec![CachedFile { size, ..line }]);
        xmp::make_online_only_on_this_thread(&clip);

        refresh_after_save(&clip, &clip);

        assert!(FolderTagStore::read_file_cache(folder).is_empty());
    }

    /// A write into the video that leaves its size and time as they were: the line does not
    /// survive it, or the old comment would come back.
    #[test]
    fn a_write_into_an_online_only_clip_drops_its_line() {
        let (clip, line) = listed_clip("cache-online-only-written");
        let folder = clip.parent().expect("dir");
        // The first write makes the room for the XMP that the second one then fits into.
        xmp::write(&clip, Some("old"), None).expect("first write");
        let size = std::fs::metadata(&clip).expect("metadata").len();
        FolderTagStore::update_file_cache(folder, &[], vec![CachedFile { size, ..line }]);
        xmp::make_online_only_on_this_thread(&clip);

        xmp::write(&clip, Some("old"), None).expect("nothing to write");
        refresh_after_save(&clip, &clip);
        assert_eq!(FolderTagStore::read_file_cache(folder).len(), 1);

        xmp::write(&clip, Some("new"), None).expect("second write");
        assert_eq!(std::fs::metadata(&clip).expect("metadata").len(), size);
        refresh_after_save(&clip, &clip);
        assert!(FolderTagStore::read_file_cache(folder).is_empty());
    }

    /// #820: when `.frename` cannot be written, that line stays, so it must not match the clip.
    #[test]
    fn a_line_an_online_only_clip_cannot_lose_does_not_match_it() {
        let (clip, line) = listed_clip("cache-online-only-refused");
        let folder = clip.parent().expect("dir");
        xmp::write(&clip, Some("old"), None).expect("first write");
        let size = std::fs::metadata(&clip).expect("metadata").len();
        FolderTagStore::update_file_cache(folder, &[], vec![CachedFile { size, ..line }]);
        xmp::make_online_only_on_this_thread(&clip);
        assert!(line_of_online_only(&clip).is_some());
        std::fs::create_dir(folder.join(".frename.tmp")).expect("in the way");

        xmp::write(&clip, Some("new"), None).expect("second write");
        refresh_after_save(&clip, &clip);

        assert_eq!(FolderTagStore::read_file_cache(folder).len(), 1);
        assert!(line_of_online_only(&clip).is_none());
    }
}
