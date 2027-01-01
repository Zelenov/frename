//! #849: a recovery entry that could not be read at the start, with the tagger that writes real
//! files and a comment kept inside the video. Such a save puts the video's time back, and often
//! its size stays too, so the file does not show that it was changed.

use std::path::{Path, PathBuf};

use frename_core::recovery::{self, Entry, InstanceLock, Restored};
use frename_core::{FileSnapshot, FileTagger, FolderInfo, ProductionFileTagger};

/// A clip whose video holds the comment "First comment", with unsaved work of an earlier run that
/// the start could not read (a folder stood in its place) and that can be read by now.
fn clip_with_a_left_entry(name: &str, lock: &InstanceLock, dir: &Path) -> (PathBuf, PathBuf) {
    let clip = dir.join(format!("{name}.mov"));
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/tiny.mov");
    std::fs::copy(fixture, &clip).expect("clip");
    save_comment(&clip, "First comment");

    let mut work = on_disk(&clip);
    work.set_comment("Crash work".to_string());
    recovery::write(&Entry::new(&clip, &work).expect("entry")).expect("write");
    let journal = recovery::journal_dir();
    let entry = std::fs::read_dir(&journal)
        .expect("journal")
        .map(|e| e.expect("file").path())
        .find(|p| p.extension().is_some_and(|e| e == "json"))
        .expect("the entry");
    let held = journal.join("held");
    std::fs::rename(&entry, &held).expect("hold");
    std::fs::create_dir(&entry).expect("a folder");
    assert!(matches!(
        recovery::restore_all(lock).as_slice(),
        [Restored::Ignored { .. }]
    ));
    std::fs::remove_dir(&entry).expect("remove");
    std::fs::rename(&held, &entry).expect("let go");
    (clip, entry)
}

fn on_disk(clip: &Path) -> FileSnapshot {
    FileTagger::parse(clip, &FolderInfo::default())
}

fn save_comment(clip: &Path, comment: &str) {
    let mut snapshot = on_disk(clip);
    snapshot.set_comment(comment.to_string());
    assert_eq!(FileTagger::save(&snapshot, clip), clip);
    assert_eq!(on_disk(clip).comment(), comment);
}

fn size_and_time(clip: &Path) -> (u64, std::time::SystemTime) {
    let metadata = std::fs::metadata(clip).expect("metadata");
    (metadata.len(), metadata.modified().expect("time"))
}

#[test]
fn work_left_by_a_crash_follows_what_the_video_holds() {
    frename_core::install_file_tagger(Box::new(ProductionFileTagger));
    let dir = fresh_dir();
    recovery::use_dir_on_this_thread(dir.join("recovery"));
    let lock = InstanceLock::acquire().expect("the only instance");

    // A newer comment goes into the video: the older work is not put over it.
    let (clip, entry) = clip_with_a_left_entry("changed", &lock, &dir);
    let before = size_and_time(&clip);
    recovery::clip_opened(&clip);
    save_comment(&clip, "Newer comment");
    assert_eq!(size_and_time(&clip), before, "the file does not show it");
    recovery::clip_written(&clip, &clip);
    recovery::remove(&clip);
    assert!(!entry.exists());
    assert!(recovery::restore_all(&lock).is_empty());
    assert_eq!(on_disk(&clip).comment(), "Newer comment");

    // Saved without a change: the next start brings the work back.
    let (clip, _) = clip_with_a_left_entry("looked-at", &lock, &dir);
    recovery::clip_opened(&clip);
    save_comment(&clip, "First comment");
    recovery::clip_written(&clip, &clip);
    recovery::remove(&clip);
    assert!(matches!(
        recovery::restore_all(&lock).as_slice(),
        [Restored::Applied { .. }]
    ));
    assert_eq!(on_disk(&clip).comment(), "Crash work");

    let _ = std::fs::remove_dir_all(&dir);
}

fn fresh_dir() -> PathBuf {
    let dir = std::env::temp_dir().join(format!("frename-left-entry-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("a folder");
    dir
}
