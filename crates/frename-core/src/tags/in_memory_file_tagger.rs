//! In-memory FileTagger: no disk access, except the read-only existence checks `save` makes for
//! its overwrite guard (issue #84), which mirror `ProductionFileTagger`'s own. Used in debug/test
//! mode.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use super::file_snapshot::FileSnapshot;
use super::file_tagger_backend::FileTaggerBackend;
use super::FolderInfo;
use crate::markers::Marker;
use crate::metadata::{MarkersError, Rotation, RotationError};

#[derive(Default)]
pub struct InMemoryFileTagger {
    storage: Mutex<HashMap<PathBuf, FileSnapshot>>,
    /// Where each file "renamed" in memory still is on disk, by its in-memory path.
    disk_paths: Mutex<HashMap<PathBuf, PathBuf>>,
    /// Markers "written" to each file, by where it is on disk.
    markers: Mutex<HashMap<PathBuf, Vec<Marker>>>,
    /// Rotations "written" to each file, by where it is on disk.
    rotations: Mutex<HashMap<PathBuf, Rotation>>,
    /// Files that were really on disk when read. Most tests name files that never were.
    seen_on_disk: Mutex<HashSet<PathBuf>>,
}

impl FileTaggerBackend for InMemoryFileTagger {
    /// The file was on disk when it was read and is not any more (#520). A test may have made an
    /// in-memory rename on disk itself: then the file is at `path`.
    fn is_gone(&self, path: &Path) -> bool {
        let on_disk = self.disk_path(path);
        !on_disk.exists()
            && !path.exists()
            && self.seen_on_disk.lock().expect("lock").contains(&on_disk)
    }

    fn parse(&self, path: &Path, _folder_info: &FolderInfo) -> FileSnapshot {
        let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
        if self.is_gone(path) {
            return FileSnapshot::parse(name);
        }
        let on_disk = self.disk_path(path);
        if on_disk.exists() {
            self.seen_on_disk.lock().expect("lock").insert(on_disk);
        }
        let stored = self.storage.lock().expect("lock").get(path).cloned();
        if let Some(snap) = stored {
            return snap;
        }
        FileSnapshot::parse(name)
    }

    fn completed_from_video(&self, path: &Path, snapshot: &FileSnapshot) -> Option<FileSnapshot> {
        if !snapshot.entered_over_unread() {
            return None;
        }
        let held = self.storage.lock().expect("lock").get(path).cloned()?;
        Some(crate::metadata::complete_with(
            snapshot,
            held.comment(),
            held.segment(),
        ))
    }

    fn save(&self, snapshot: &FileSnapshot, path: &Path) -> PathBuf {
        // As production does.
        let full = self.completed_from_video(path, snapshot);
        let snapshot = full.as_ref().unwrap_or(snapshot);
        let new_file_name = snapshot.file_name_to_save();
        let new_path = path
            .parent()
            .map(|p| p.join(&new_file_name))
            .unwrap_or_else(|| PathBuf::from(&new_file_name));
        // Mirrors ProductionFileTagger's overwrite guard (issue #84): a real file (or sidecar)
        // already at the target name must refuse the same way here, or this backend (meant to be
        // "always correct for tests and debug builds", see the module doc) would let a test's
        // directory of real files be silently clobbered where production would not.
        // A sidecar that could not follow keeps the name too (#526), as `save_reporting` says.
        if super::file_tagger::target_name_taken(path, &new_path)
            || super::file_tagger::sidecar_name_too_long(path, &new_path).is_some()
        {
            return path.to_path_buf();
        }
        // Read back, as from disk: spelled as it was saved, and without the markers, which a
        // reparse does not read (#747).
        let mut stored = snapshot.clone();
        stored.set_markers(None);
        stored.set_initial_file_name(new_file_name);
        // Values that could not be read are left as the file has them (#811).
        let held = self.storage.lock().expect("lock").get(path).cloned();
        if let Some(held) = held {
            if snapshot.comment_unknown() {
                stored.set_comment(held.comment().to_string());
            }
            if snapshot.points_unknown() {
                stored.set_segment(held.segment());
            }
            stored.set_unread(held.unread());
        }
        self.storage
            .lock()
            .expect("lock")
            .insert(new_path.clone(), stored);
        let on_disk = self.disk_path(path);
        self.disk_paths
            .lock()
            .expect("lock")
            .insert(new_path.clone(), on_disk);
        new_path
    }

    /// [`Self::save`], and whether a sidecar's name was too long for the new name (#526), as
    /// production reports it. A file that was on disk and is not any more is `gone`: nothing is
    /// saved, and it reads back as a bare name (#520).
    fn save_reporting(&self, snapshot: &FileSnapshot, path: &Path) -> super::Saved {
        if self.is_gone(path) {
            return super::Saved {
                path: path.to_path_buf(),
                points_in_comment: true,
                gone: true,
                name_too_long: false,
            };
        }
        let wanted = path.with_file_name(snapshot.file_name_to_save());
        let name_too_long = super::file_tagger::sidecar_name_too_long(path, &wanted).is_some();
        super::Saved {
            path: self.save(snapshot, path),
            points_in_comment: true,
            gone: false,
            name_too_long,
        }
    }

    /// Read once and kept, so the ids given to markers that had none stay the same while the
    /// file itself is never written.
    fn load_markers(&self, path: &Path) -> Option<Vec<Marker>> {
        if self.is_gone(path) {
            return None;
        }
        let on_disk = self.disk_path(path);
        let mut kept = self.markers.lock().expect("lock");
        if let Some(saved) = kept.get(&on_disk) {
            return Some(saved.clone());
        }
        let read = crate::metadata::read_markers(&on_disk)?;
        kept.insert(on_disk, read.clone());
        Some(read)
    }

    /// Merges like the file does (`markers_xmp::apply_markers`): a marker of `markers` replaces
    /// the one with its GUID or is added after the others; a marker already there whose GUID
    /// frename knew (`known`) and that is no longer wanted goes; one it never knew (made
    /// elsewhere, e.g. in Premiere, since frename last read the file) stays (#518). A marker
    /// without a GUID is not written, as in the file.
    fn save_markers(
        &self,
        path: &Path,
        markers: &[Marker],
        known: &HashSet<String>,
    ) -> Result<(), MarkersError> {
        let guid = |marker: &Marker| marker.guid.as_deref().map(crate::metadata::normalize_guid);
        let known: HashSet<String> = known
            .iter()
            .map(|g| crate::metadata::normalize_guid(g))
            .collect();
        let existing = self.load_markers(path).unwrap_or_default();
        let mut merged: Vec<Marker> = Vec::with_capacity(existing.len() + markers.len());
        for marker in existing {
            let Some(id) = guid(&marker) else {
                merged.push(marker);
                continue;
            };
            match markers.iter().find(|m| guid(m).as_ref() == Some(&id)) {
                // The file keeps its own spelling of the GUID (`update_marker`).
                Some(wanted) => merged.push(Marker {
                    guid: marker.guid,
                    ..wanted.clone()
                }),
                None if known.contains(&id) => {}
                None => merged.push(marker),
            }
        }
        for wanted in markers {
            let Some(id) = guid(wanted) else { continue };
            if !merged.iter().any(|m| guid(m).as_ref() == Some(&id)) {
                merged.push(wanted.clone());
            }
        }
        // The file keeps them in time order when read back.
        crate::markers::sort_markers(&mut merged);
        self.markers
            .lock()
            .expect("lock")
            .insert(self.disk_path(path), merged);
        Ok(())
    }

    fn video_rotation(&self, path: &Path) -> Result<Rotation, RotationError> {
        let on_disk = self.disk_path(path);
        let saved = self.rotations.lock().expect("lock").get(&on_disk).copied();
        // A file that cannot turn says so even after a turn was kept for it (it cannot have one).
        let from_file = crate::metadata::rotation::read(&on_disk)?;
        Ok(saved.unwrap_or(from_file))
    }

    fn rotate_video(&self, path: &Path, quarter_turns: i32) -> Result<Rotation, RotationError> {
        let turned = self.video_rotation(path)?.turned(quarter_turns);
        self.rotations
            .lock()
            .expect("lock")
            .insert(self.disk_path(path), turned);
        Ok(turned)
    }

    fn writes_files(&self) -> bool {
        false
    }

    fn disk_path(&self, path: &Path) -> PathBuf {
        self.disk_paths
            .lock()
            .expect("lock")
            .get(path)
            .cloned()
            .unwrap_or_else(|| path.to_path_buf())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Renames stay in memory, so a renamed file is still found on disk under its first name,
    /// however many times it was renamed.
    #[test]
    fn renamed_files_are_still_found_on_disk() {
        let tagger = InMemoryFileTagger::default();
        let original = Path::new("shoots/clip.mp4");
        let mut snapshot = FileSnapshot::parse("clip.mp4");
        snapshot.set_tags(["Goat"]);
        let renamed = tagger.save(&snapshot, original);
        assert_eq!(renamed, Path::new("shoots/Goat.clip.mp4"));
        snapshot.set_tags(["Goat", "Commented"]);
        let renamed = tagger.save(&snapshot, &renamed);
        assert_eq!(tagger.disk_path(&renamed), original);
        assert_eq!(tagger.disk_path(original), original);
    }

    /// #778: only a file that was read from disk and is not there any more is gone, and what was
    /// saved of it is back when it is.
    #[test]
    fn a_file_read_and_then_deleted_is_gone() {
        let tagger = InMemoryFileTagger::default();
        let folder = crate::test_support::fresh_dir("in-memory-gone");
        let path = folder.join("clip.mp4");
        let read = |path: &Path| tagger.parse(path, &FolderInfo::default());
        let mut snapshot = read(&path);
        assert!(!tagger.save_reporting(&snapshot, &path).gone, "never there");

        std::fs::write(&path, []).expect("the clip");
        let _ = read(&path);
        snapshot.set_comment("note".to_string());
        assert!(!tagger.save_reporting(&snapshot, &path).gone, "there");

        let away = folder.join("away.mp4");
        std::fs::rename(&path, &away).expect("moved away");
        assert!(tagger.save_reporting(&snapshot, &path).gone, "moved away");
        assert_eq!(read(&path).comment(), "", "nothing to read");
        assert_eq!(tagger.load_markers(&path), None, "no markers either");

        std::fs::rename(&away, &path).expect("moved back");
        assert_eq!(read(&path).comment(), "note", "back again");
        let _ = std::fs::remove_dir_all(&folder);
    }

    /// #518: like the file, a save keeps a marker frename never knew (made elsewhere since it
    /// last read the clip), drops one it knew and no longer wants, and updates one by its GUID.
    #[test]
    fn saved_markers_keep_the_ones_frename_never_knew() {
        let tagger = InMemoryFileTagger::default();
        let path = Path::new("shoots/no-such-clip.mp4");
        let named = |start_ms: u64, name: &str| {
            let mut marker = Marker::new(start_ms);
            marker.name = name.to_string();
            marker
        };
        let mut kept = named(1_000, "Kept");
        let gone = named(2_000, "Gone");
        let outside = named(3_000, "Outside");
        tagger
            .save_markers(path, &[kept.clone(), gone.clone()], &HashSet::new())
            .expect("first");
        tagger
            .save_markers(path, &[outside], &HashSet::new())
            .expect("outside");
        kept.name = "Kept, renamed".to_string();
        let known: HashSet<String> = [&kept, &gone]
            .iter()
            .filter_map(|m| m.guid.as_ref().map(|g| g.to_ascii_uppercase()))
            .collect();
        tagger.save_markers(path, &[kept], &known).expect("again");
        let names: Vec<String> = tagger
            .load_markers(path)
            .expect("markers")
            .into_iter()
            .map(|m| m.name)
            .collect();
        assert_eq!(names, ["Kept, renamed", "Outside"]);
    }

    /// A debug build turns videos in memory only: the file keeps its bytes, and the turn
    /// follows the file through in-memory renames.
    #[test]
    fn rotations_stay_in_memory() {
        let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/wide.mp4");
        let dir = crate::test_support::fresh_dir("memory-rotation");
        let original = dir.join("clip.mp4");
        std::fs::copy(fixture, &original).expect("copy");
        let bytes = std::fs::read(&original).expect("read");

        let tagger = InMemoryFileTagger::default();
        assert_eq!(tagger.video_rotation(&original), Ok(Rotation::UPRIGHT));
        assert_eq!(
            tagger.rotate_video(&original, 1).map(Rotation::degrees),
            Ok(90)
        );
        let mut snapshot = FileSnapshot::parse("clip.mp4");
        snapshot.set_tags(["Goat"]);
        let renamed = tagger.save(&snapshot, &original);
        assert_eq!(
            tagger.rotate_video(&renamed, 1).map(Rotation::degrees),
            Ok(180)
        );
        assert_eq!(
            tagger.video_rotation(&original).map(Rotation::degrees),
            Ok(180)
        );
        assert_eq!(std::fs::read(&original).expect("read"), bytes);

        let text = dir.join("notes.mkv");
        std::fs::write(&text, b"no").expect("write");
        assert_eq!(
            tagger.rotate_video(&text, 1),
            Err(RotationError::CannotRotate)
        );
    }
}
