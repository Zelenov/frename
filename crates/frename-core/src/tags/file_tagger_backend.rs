//! FileTaggerBackend trait: the interface for parsing and saving file snapshots.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use super::file_snapshot::FileSnapshot;
use super::folder_info::FolderInfo;
use super::production_file_tagger::is_screenshot_sidecar;
use crate::markers::Marker;
use crate::metadata::{MarkersError, MetadataMove, Rotation, RotationError};

/// What a save did, as [`FileTaggerBackend::save_reporting`] tells it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Saved {
    /// The clip's path after the save (it differs after a rename).
    pub path: PathBuf,
    /// The save put the in/out points into the comment as its `In/Out:` line, or the comment
    /// holds one the editor typed: the setting says so, the video could not take them (a format
    /// without XMP, a read-only or locked file, points a marker cannot hold), or its XMP write
    /// failed. Only then do the points read back as set, so only then are they compared
    /// ([`crate::recovery::comment_or_points_not_saved`],
    /// [`crate::recovery::saved_what_was_wanted`]). Points that went into the video read back
    /// other than set even when saved (an in point at 0 s, an out point at the clip's end).
    pub points_in_comment: bool,
    /// The clip was not at `path` (another program renamed, moved or deleted it while it was
    /// open): nothing was written (#520).
    pub gone: bool,
    /// The new name would make a screenshot's, subtitle file's or transcript's name longer than
    /// the folder takes: the clip kept its name, so they are not left behind under the old one
    /// (#526). The rest of the save (comment, points, XMP) was written, as when a rename fails.
    pub name_too_long: bool,
}

/// The interface that both InMemoryFileTagger and ProductionFileTagger implement.
pub trait FileTaggerBackend: Send + Sync {
    /// Parse the file at `path` and return its snapshot (tags, name, extension, comment).
    fn parse(&self, path: &Path, folder_info: &FolderInfo) -> FileSnapshot;

    /// Save `snapshot` for the file at `path`.
    /// Returns the new path (which may differ from `path` if the file was renamed).
    fn save(&self, snapshot: &FileSnapshot, path: &Path) -> PathBuf;

    /// [`Self::save`], and what the save did with the in/out points (see [`Saved`]). By default
    /// they are compared: a backend that keeps them nowhere but the snapshot reads them back
    /// exactly as set.
    fn save_reporting(&self, snapshot: &FileSnapshot, path: &Path) -> Saved {
        Saved {
            path: self.save(snapshot, path),
            points_in_comment: true,
            gone: false,
            name_too_long: false,
        }
    }

    /// Whether the clip is not at `path` any more: another program renamed, moved or deleted it.
    /// A file that cannot be asked about (a network drive that is away) is not gone.
    fn is_gone(&self, path: &Path) -> bool {
        matches!(path.try_exists(), Ok(false))
    }

    /// Returns true if `path` is a sidecar file (should be hidden from the file list):
    /// a comment, a screenshot, or the folder's tag file.
    ///
    /// Which names are sidecars follows from the tag format, not from the backend, so every
    /// backend shares this. A debug build saves nothing to disk, but it still lists a real
    /// folder, and those files are no more part of it there than in a release build.
    fn is_sidecar_file(&self, path: &Path) -> bool {
        let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
        crate::comment::is_comment_file(path)
            || is_screenshot_sidecar(name)
            || crate::FolderTagStore::is_tag_file(path)
    }

    /// Load the comments a folder scan deferred (see [`FileSnapshot::comment_loading`]) for
    /// each `(path, snapshot)`, returning the snapshots in the same order. Backends that keep
    /// no comments inside videos have nothing to load.
    fn load_comments(&self, items: &[(PathBuf, FileSnapshot)]) -> Vec<FileSnapshot> {
        items
            .iter()
            .map(|(_, snapshot)| {
                let mut resolved = snapshot.clone();
                resolved.set_comment_loading(false);
                resolved
            })
            .collect()
    }

    /// Whether the file keeps anything `what` would move outside its destination.
    /// Backends that never touch the disk have nothing to move.
    fn metadata_move_needed(&self, _path: &Path, _what: MetadataMove) -> bool {
        false
    }

    /// See [`super::FileTagger::completed_from_video`]. The default is for backends without unread files.
    fn completed_from_video(&self, _path: &Path, _snapshot: &FileSnapshot) -> Option<FileSnapshot> {
        None
    }

    /// Move the file's comment or in/out points as `what` says, reading both of their homes.
    /// Returns the file's path afterwards.
    fn move_metadata(&self, path: &Path, _what: MetadataMove) -> PathBuf {
        path.to_path_buf()
    }

    /// Read the file's comment and in/out points again and replace the folder file list's line
    /// for it. Returns whether the line was missing or stale. Backends that never touch the
    /// disk keep no file list.
    fn reload_metadata(&self, _path: &Path) -> bool {
        false
    }

    /// Whether this backend writes what frename saves into the files on disk. A backend that
    /// keeps its changes in memory (a debug build) answers `false`, and side files such as a
    /// clip's description file are not written either.
    fn writes_files(&self) -> bool {
        true
    }

    /// Where the file at `path` is on disk. A backend that renames files only in memory
    /// keeps the files where they were; reading one (e.g. to play it) must use this path.
    fn disk_path(&self, path: &Path) -> PathBuf {
        path.to_path_buf()
    }

    /// The clip markers in the file's XMP; `None` when it cannot hold them. Every backend reads
    /// them from where the file is on disk. This reading never changes the file: a backend that
    /// writes files also stores the ids given to markers that had none (see
    /// [`crate::metadata::read_markers`]).
    fn load_markers(&self, path: &Path) -> Option<Vec<Marker>> {
        crate::metadata::read_markers(&self.disk_path(path))
    }

    /// Write the clip markers into the file's XMP (see [`crate::FileTagger::save_markers`]).
    /// Backends that never touch the disk keep nothing.
    fn save_markers(
        &self,
        _path: &Path,
        _markers: &[Marker],
        _known: &HashSet<String>,
    ) -> Result<(), MarkersError> {
        Ok(())
    }

    /// How the video at `path` is turned (see [`crate::Rotation`]). Reading never changes a
    /// file, so every backend reads it from where the file is on disk.
    fn video_rotation(&self, path: &Path) -> Result<Rotation, RotationError> {
        crate::metadata::rotation::read(&self.disk_path(path))
    }

    /// Turn the video at `path` by `quarter_turns` clockwise (negative: counter-clockwise) and
    /// return its new rotation (see [`crate::FileTagger::rotate_video`]).
    fn rotate_video(&self, path: &Path, quarter_turns: i32) -> Result<Rotation, RotationError>;

    /// Save a screenshot image for the given file and position.
    /// `image_data` is raw JPEG bytes (e.g. from GStreamer). Pass `&[]` to create an empty placeholder.
    /// An error says the file could not be written (#424: a clip's name too long for
    /// `<name>.snap.HH-MM-SS-mmm.jpg`, a read-only folder).
    fn save_screenshot(
        &self,
        _file_path: &Path,
        _position_ms: u64,
        _image_data: &[u8],
    ) -> std::io::Result<()> {
        Ok(())
    }

    /// Load the raw image bytes for a screenshot by position.
    #[allow(dead_code)]
    fn load_screenshot_image(&self, _file_path: &Path, _position_ms: u64) -> Option<Vec<u8>> {
        None
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::FileTaggerBackend;
    use crate::InMemoryFileTagger;

    /// Every backend hides sidecars, the in-memory one used by debug builds included:
    /// they back the folder list rather than appearing in it.
    #[test]
    fn default_backend_hides_sidecar_files() {
        let backend = InMemoryFileTagger::default();
        assert!(backend.is_sidecar_file(Path::new("shoots/.frename")));
        assert!(backend.is_sidecar_file(Path::new("shoots/clip.mp4.comment.txt")));
        assert!(backend.is_sidecar_file(Path::new("shoots/clip.mp4.snap.00-00-10-936.jpg")));
        assert!(!backend.is_sidecar_file(Path::new("shoots/clip.mp4")));
    }
}
