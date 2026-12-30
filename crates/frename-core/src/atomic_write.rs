//! Replace a small file whole: write the new contents to a scratch file in the same folder, then
//! rename it over the file. A rename within one folder is atomic on Windows and POSIX alike, so a
//! crash, a kill or a full disk part way through leaves the previous file intact, never a cut-off
//! one (#156).
//!
//! The scratch file is not flushed to disk before the rename: these writes happen on the
//! interface thread, and a power cut is what the recovery journal ([`crate::recovery`]) covers.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Write `contents` to `path`, replacing what is there in one step. Links and read-only files:
/// see [`replace_through`].
pub(crate) fn write_atomically(path: &Path, contents: impl AsRef<[u8]>) -> std::io::Result<()> {
    replace_through(path, &scratch_path(path), contents.as_ref())
}

/// An error when `path` is a read-only file: the editor protected it, so it is neither replaced
/// nor removed, though macOS and Linux would let the folder's owner do either (#601).
pub(crate) fn refuse_read_only(path: &Path) -> std::io::Result<()> {
    if std::fs::metadata(path).is_ok_and(|m| is_read_only(&m.permissions())) {
        return Err(std::io::Error::new(
            std::io::ErrorKind::PermissionDenied,
            format!("{} is read-only", path.display()),
        ));
    }
    Ok(())
}

/// Whether the owner of the file may not write it, as after `chmod u-w`. `readonly()` asks for more
/// here: that its group and everyone else may not either.
#[cfg(unix)]
fn is_read_only(permissions: &std::fs::Permissions) -> bool {
    use std::os::unix::fs::PermissionsExt;
    permissions.mode() & 0o200 == 0
}

#[cfg(not(unix))]
fn is_read_only(permissions: &std::fs::Permissions) -> bool {
    permissions.readonly()
}

/// Write `contents` to `scratch`, then rename it over `path`. A failed rename removes the scratch
/// file, so nothing is left next to the user's footage. When `path` is a link, the file it leads
/// to is replaced, through a scratch file next to that one: a rename over the link would leave a
/// copy in its place (#815). A link that leads nowhere (a drive that is away) is an error. A
/// read-only file is refused, as an in-place write refuses it: a rename would replace it on macOS
/// and Linux and drop the lock.
pub(crate) fn replace_through(path: &Path, scratch: &Path, contents: &[u8]) -> std::io::Result<()> {
    refuse_read_only(path)?;
    if path.is_symlink() {
        let file = std::fs::canonicalize(path)?;
        return replace_file(&file, &scratch_path(&file), contents);
    }
    replace_file(path, scratch, contents)
}

fn replace_file(path: &Path, scratch: &Path, contents: &[u8]) -> std::io::Result<()> {
    if let Err(e) = write_scratch(path, scratch, contents) {
        let _ = std::fs::remove_file(scratch);
        return Err(e);
    }
    rename(scratch, path).inspect_err(|_| {
        let _ = std::fs::remove_file(scratch);
    })
}

/// The pauses between the tries of [`rename`], [`remove_file`] and [`read`]: 0.17 s in all, short
/// enough for the interface thread.
const PAUSES: [Duration; 3] = [
    Duration::from_millis(20),
    Duration::from_millis(50),
    Duration::from_millis(100),
];

/// `std::fs::rename` that waits a moment for a file another program has open. On Windows an
/// antivirus, the search indexer or a sync client often opens a file just written or renamed,
/// and while it does the file cannot be moved or replaced (#793).
pub(crate) fn rename(from: &Path, to: &Path) -> std::io::Result<()> {
    rename_waiting(from, to, std::thread::sleep)
}

fn rename_waiting(from: &Path, to: &Path, wait: impl FnMut(Duration)) -> std::io::Result<()> {
    try_waiting(|| std::fs::rename(from, to), wait)
}

/// `std::fs::remove_file` that waits a moment for a file another program has open, as [`rename`]
/// does (#805).
pub(crate) fn remove_file(path: &Path) -> std::io::Result<()> {
    remove_file_waiting(path, std::thread::sleep)
}

fn remove_file_waiting(path: &Path, wait: impl FnMut(Duration)) -> std::io::Result<()> {
    try_waiting(|| std::fs::remove_file(path), wait)
}

/// `std::fs::read` that waits a moment for a file another program has open without letting others
/// read it, as [`rename`] does (#833).
pub(crate) fn read(path: &Path) -> std::io::Result<Vec<u8>> {
    try_waiting(|| std::fs::read(path), std::thread::sleep)
}

/// Run `step`, and again after each of [`PAUSES`] while another program may hold its file.
fn try_waiting<T>(
    step: impl Fn() -> std::io::Result<T>,
    mut wait: impl FnMut(Duration),
) -> std::io::Result<T> {
    for pause in PAUSES {
        match step() {
            Err(e) if may_be_held(&e) => wait(pause),
            result => return result,
        }
    }
    step()
}

/// Whether `error` is what Windows answers when another program has the file open. A lasting
/// refusal (no rights in the folder) has the same code, so it cannot be told apart.
fn may_be_held(error: &std::io::Error) -> bool {
    /// The file that would be replaced is open.
    const ERROR_ACCESS_DENIED: i32 = 5;
    /// The file that would be moved or deleted is open.
    const ERROR_SHARING_VIOLATION: i32 = 32;
    cfg!(windows)
        && matches!(
            error.raw_os_error(),
            Some(ERROR_ACCESS_DENIED | ERROR_SHARING_VIOLATION)
        )
}

/// Write `contents` to a new `scratch` file that has the permissions of the file at `path`, when
/// there is one. They are set while the file is empty, so a private text is never readable by
/// others. One a crash left is removed first: it may have the permissions of a read-only file.
fn write_scratch(path: &Path, scratch: &Path, contents: &[u8]) -> std::io::Result<()> {
    let _ = std::fs::remove_file(scratch);
    let mut file = std::fs::File::create(scratch)?;
    keep_permissions(path, &file);
    file.write_all(contents)
}

/// Give `file` the group and the mode of the file at `path`, as an in-place write keeps them. The
/// system may refuse either (a group the user is not in, a card without permissions); the text
/// is saved all the same.
#[cfg(unix)]
fn keep_permissions(path: &Path, file: &std::fs::File) {
    use std::os::unix::fs::{fchown, MetadataExt, PermissionsExt};
    let (Ok(old), Ok(new)) = (std::fs::metadata(path), file.metadata()) else {
        return;
    };
    // Neither is set when it is right already: some network drives refuse it even then, and on
    // some a set mode drops the access rules the file got from its folder.
    let group_kept = new.gid() == old.gid()
        || fchown(file, None, Some(old.gid()))
            .inspect_err(|e| log::debug!("{}: group not kept: {e}", path.display()))
            .is_ok();
    let mode = mode_to_keep(old.mode() & 0o7777, group_kept);
    if new.mode() & 0o7777 == mode {
        return;
    }
    if let Err(e) = file.set_permissions(std::fs::Permissions::from_mode(mode)) {
        log::debug!("{}: permissions not kept: {e}", path.display());
    }
}

/// Windows gives a new file the access rights of its folder.
#[cfg(not(unix))]
fn keep_permissions(_path: &Path, _file: &std::fs::File) {}

/// The mode of the new file for one of `mode`. When the group could not be kept, the group the
/// file has instead gets only what everyone has, not the rights of the old group.
#[cfg(unix)]
fn mode_to_keep(mode: u32, group_kept: bool) -> u32 {
    if group_kept {
        mode
    } else {
        (mode & !0o070) | ((mode & 0o007) << 3)
    }
}

/// `.frename-<hash of the file name>.tmp` next to the file. The length is fixed, so a file whose
/// name is close to the 255-character limit still gets one; the hash keeps two files of one
/// folder written at once (a batch job and the open clip) apart. Never a video, so a folder scan
/// does not list it; the leading dot hides it on macOS and Linux. Not given the hidden attribute
/// on Windows: the rename would carry it over to the file itself.
fn scratch_path(path: &Path) -> PathBuf {
    // FNV-1a: stable across Rust versions, so a scratch file a crash left is written over by the
    // next save of the same file.
    let hash = path
        .file_name()
        .unwrap_or_default()
        .as_encoded_bytes()
        .iter()
        .fold(0xcbf2_9ce4_8422_2325_u64, |hash, &byte| {
            (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
        });
    path.with_file_name(format!(".frename-{hash:016x}.tmp"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_new_contents_replace_the_old_and_no_scratch_file_is_left() {
        let dir = crate::test_support::fresh_dir("atomic-write-replace");
        let file = dir.join("clip.mp4.comment.txt");
        std::fs::write(&file, "an old comment that is longer than the new one").expect("old");

        write_atomically(&file, "new").expect("write");

        assert_eq!(std::fs::read_to_string(&file).expect("read"), "new");
        let names: Vec<_> = std::fs::read_dir(&dir)
            .expect("list")
            .map(|e| e.expect("entry").file_name())
            .collect();
        assert_eq!(
            names,
            vec![std::ffi::OsString::from("clip.mp4.comment.txt")]
        );
    }

    #[test]
    fn a_missing_file_is_created() {
        let dir = crate::test_support::fresh_dir("atomic-write-create");
        let file = dir.join("clip.markers.txt");

        write_atomically(&file, "0:01 Start").expect("write");

        assert_eq!(std::fs::read_to_string(&file).expect("read"), "0:01 Start");
    }

    /// A scratch file an earlier crash left behind is written over, not appended to.
    #[test]
    fn a_stale_scratch_file_does_not_leak_into_the_new_contents() {
        let dir = crate::test_support::fresh_dir("atomic-write-stale");
        let file = dir.join("clip.mp4.comment.txt");
        std::fs::write(scratch_path(&file), "half of an older comm").expect("stale");

        write_atomically(&file, "new").expect("write");

        assert_eq!(std::fs::read_to_string(&file).expect("read"), "new");
        assert!(!scratch_path(&file).exists());
    }

    /// When the rename cannot happen (here the target is a folder), the call fails, the target is
    /// untouched and the scratch file is removed.
    #[test]
    fn a_failed_replace_leaves_the_target_and_no_scratch_file() {
        let dir = crate::test_support::fresh_dir("atomic-write-fail");
        let target = dir.join("clip.mp4.comment.txt");
        std::fs::create_dir(&target).expect("folder in the way");

        assert!(write_atomically(&target, "new").is_err());

        assert!(target.is_dir());
        assert!(!scratch_path(&target).exists());
    }

    /// A clip name near the limit: the comment file fits, so its scratch file must fit too.
    #[test]
    fn a_comment_file_with_a_name_near_the_limit_is_written() {
        let dir = crate::test_support::fresh_dir("atomic-write-long");
        let file = dir.join(format!("{}.mp4.comment.txt", "a".repeat(238)));
        assert_eq!(file.file_name().expect("name").len(), 254);

        write_atomically(&file, "new").expect("write");

        assert_eq!(std::fs::read_to_string(&file).expect("read"), "new");
    }

    /// Two files of one folder get different scratch files.
    #[test]
    fn each_file_has_its_own_scratch_file() {
        let dir = Path::new("shoots");
        assert_ne!(
            scratch_path(&dir.join("a.mp4.comment.txt")),
            scratch_path(&dir.join("b.mp4.comment.txt"))
        );
    }

    /// A read-only file is refused and kept, as `std::fs::write` refused it.
    #[test]
    fn a_read_only_file_is_refused_and_kept() {
        let dir = crate::test_support::fresh_dir("atomic-write-read-only");
        let file = dir.join("clip.mp4.comment.txt");
        std::fs::write(&file, "locked").expect("old");
        let mut permissions = std::fs::metadata(&file).expect("meta").permissions();
        permissions.set_readonly(true);
        std::fs::set_permissions(&file, permissions.clone()).expect("lock");

        let result = write_atomically(&file, "new");

        assert_eq!(
            result.expect_err("refused").kind(),
            std::io::ErrorKind::PermissionDenied
        );
        assert_eq!(std::fs::read_to_string(&file).expect("read"), "locked");
        assert!(!scratch_path(&file).exists());
        #[allow(clippy::permissions_set_readonly_false)]
        permissions.set_readonly(false);
        std::fs::set_permissions(&file, permissions).expect("unlock");
    }

    /// `chmod u-w` protects a file also when its group may still write it.
    #[cfg(unix)]
    #[test]
    fn a_file_its_owner_may_not_write_is_refused_and_kept() {
        use std::os::unix::fs::PermissionsExt;
        let dir = crate::test_support::fresh_dir("atomic-write-owner-read-only");
        let file = dir.join("clip.mp4.comment.txt");
        std::fs::write(&file, "locked").expect("old");
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o464)).expect("lock");

        let result = write_atomically(&file, "new");

        assert_eq!(
            result.expect_err("refused").kind(),
            std::io::ErrorKind::PermissionDenied
        );
        assert_eq!(std::fs::read_to_string(&file).expect("read"), "locked");
        assert!(!scratch_path(&file).exists());
    }

    /// The new file keeps who may read and write the old one: a comment a team shares stays
    /// writable to the team, and a private one stays private.
    #[cfg(unix)]
    #[test]
    fn the_permissions_of_the_file_are_kept() {
        use std::os::unix::fs::PermissionsExt;
        let dir = crate::test_support::fresh_dir("atomic-write-mode");
        let file = dir.join("clip.mp4.comment.txt");
        // No umask gives a new file both of these, so a lost mode always shows.
        for mode in [0o600, 0o666] {
            std::fs::write(&file, "old").expect("old");
            std::fs::set_permissions(&file, std::fs::Permissions::from_mode(mode)).expect("mode");

            write_atomically(&file, "new").expect("write");

            let kept = std::fs::metadata(&file).expect("meta").permissions().mode();
            assert_eq!(kept & 0o777, mode, "{mode:o}");
        }
    }

    /// The group is kept too. Only root may give a file any group, so another user skips this.
    #[cfg(unix)]
    #[test]
    fn the_group_of_the_file_is_kept() {
        use std::os::unix::fs::{chown, MetadataExt};
        let dir = crate::test_support::fresh_dir("atomic-write-group");
        let file = dir.join("clip.mp4.comment.txt");
        std::fs::write(&file, "old").expect("old");
        let other = std::fs::metadata(&file).expect("meta").gid() + 1;
        if chown(&file, None, Some(other)).is_err() {
            eprintln!("skipped: this user cannot change the group of a file");
            return;
        }

        write_atomically(&file, "new").expect("write");

        assert_eq!(std::fs::metadata(&file).expect("meta").gid(), other);
    }

    #[cfg(unix)]
    #[test]
    fn another_group_gets_only_what_everyone_has() {
        assert_eq!(mode_to_keep(0o660, true), 0o660);
        assert_eq!(mode_to_keep(0o660, false), 0o600);
        assert_eq!(mode_to_keep(0o664, false), 0o644);
        assert_eq!(mode_to_keep(0o666, false), 0o666);
    }

    /// A scratch file a crash left may be read-only, as the file it was to replace.
    #[test]
    fn a_read_only_scratch_file_is_written_over() {
        let dir = crate::test_support::fresh_dir("atomic-write-stale-read-only");
        let file = dir.join(".frename");
        let scratch = dir.join(".frename.tmp");
        std::fs::write(&scratch, "half").expect("stale");
        let mut permissions = std::fs::metadata(&scratch).expect("meta").permissions();
        permissions.set_readonly(true);
        std::fs::set_permissions(&scratch, permissions).expect("read-only");

        replace_through(&file, &scratch, b"new").expect("write");

        assert_eq!(std::fs::read_to_string(&file).expect("read"), "new");
    }

    /// The file is replaced by a new one, not rewritten in place: an in-place write truncates the
    /// file first, so a crash in between would leave it empty or cut off.
    #[cfg(unix)]
    #[test]
    fn the_file_is_replaced_not_rewritten_in_place() {
        use std::os::unix::fs::MetadataExt;
        let dir = crate::test_support::fresh_dir("atomic-write-inode");
        let file = dir.join("clip.mp4.comment.txt");
        std::fs::write(&file, "old").expect("old");
        let before = std::fs::metadata(&file).expect("meta").ino();

        write_atomically(&file, "new").expect("write");

        assert_ne!(std::fs::metadata(&file).expect("meta").ino(), before);
    }

    /// A link to a file kept elsewhere stays a link, and the file it leads to gets the text, as
    /// an in-place write does (#815).
    #[cfg(unix)]
    #[test]
    fn a_link_stays_and_the_file_it_leads_to_is_replaced() {
        use std::os::unix::fs::symlink;
        let dir = crate::test_support::fresh_dir("atomic-write-link");
        let (shared, footage) = (dir.join("shared"), dir.join("footage"));
        std::fs::create_dir(&shared).expect("shared");
        std::fs::create_dir(&footage).expect("footage");
        let real = shared.join("comment.txt");
        std::fs::write(&real, "old").expect("old");
        // One relative link, and one that leads to it.
        let near = footage.join("near.txt");
        symlink("../shared/comment.txt", &near).expect("link");
        let file = footage.join("clip.mp4.comment.txt");
        symlink(&near, &file).expect("link to a link");

        write_atomically(&file, "new").expect("write");

        assert!(file.is_symlink() && near.is_symlink());
        assert_eq!(std::fs::read_to_string(&real).expect("read"), "new");
        assert_eq!(std::fs::read_dir(&shared).expect("list").count(), 1);
        assert_eq!(std::fs::read_dir(&footage).expect("list").count(), 2);
    }

    /// A link to a file that is away for now is kept, so it works again once the file is back.
    #[cfg(unix)]
    #[test]
    fn a_link_that_leads_nowhere_is_refused_and_kept() {
        let dir = crate::test_support::fresh_dir("atomic-write-dead-link");
        let file = dir.join("clip.mp4.comment.txt");
        std::os::unix::fs::symlink(dir.join("away/comment.txt"), &file).expect("link");

        assert!(write_atomically(&file, "new").is_err());

        assert!(file.is_symlink());
        assert_eq!(std::fs::read_dir(&dir).expect("list").count(), 1);
    }

    /// A rename no wait can help is tried once.
    #[test]
    fn a_rename_that_cannot_work_is_not_waited_for() {
        let dir = crate::test_support::fresh_dir("rename-missing");

        let result = rename_waiting(&dir.join("gone.mp4"), &dir.join("pick.gone.mp4"), |_| {
            panic!("waited for a file that is not there")
        });

        assert_eq!(
            result.expect_err("no such file").kind(),
            std::io::ErrorKind::NotFound
        );
    }

    /// Open `path` as an antivirus or a sync client may: others may read and write it meanwhile,
    /// but not move, replace or delete it.
    #[cfg(windows)]
    fn hold(path: &Path) -> std::fs::File {
        use std::os::windows::fs::OpenOptionsExt;
        const FILE_SHARE_READ_AND_WRITE: u32 = 3;
        std::fs::OpenOptions::new()
            .read(true)
            .share_mode(FILE_SHARE_READ_AND_WRITE)
            .open(path)
            .expect("hold")
    }

    /// Another program looks into the file that moves, or into the one it replaces, and lets it
    /// go a moment later (#793).
    #[cfg(windows)]
    #[test]
    fn a_file_held_for_a_moment_is_waited_for() {
        let dir = crate::test_support::fresh_dir("rename-held-a-moment");
        for held_name in ["new.txt", "clip.mp4.comment.txt"] {
            let (from, to) = (dir.join("new.txt"), dir.join("clip.mp4.comment.txt"));
            std::fs::write(&from, "new").expect("new");
            std::fs::write(&to, "old").expect("old");
            let mut held = Some(hold(&dir.join(held_name)));

            rename_waiting(&from, &to, |_| drop(held.take())).expect(held_name);

            assert_eq!(std::fs::read_to_string(&to).expect("read"), "new");
            assert!(!from.exists());
        }
    }

    /// A file that stays in use is given up on, and both files are as they were.
    #[cfg(windows)]
    #[test]
    fn a_file_that_stays_held_is_refused() {
        let dir = crate::test_support::fresh_dir("rename-held-for-good");
        let (from, to) = (dir.join("new.txt"), dir.join("clip.mp4.comment.txt"));
        std::fs::write(&from, "new").expect("new");
        std::fs::write(&to, "old").expect("old");
        let _held = hold(&to);
        let mut waited = Duration::ZERO;

        assert!(rename_waiting(&from, &to, |pause| waited += pause).is_err());

        assert!(waited > Duration::ZERO && waited < Duration::from_millis(300));
        assert_eq!(std::fs::read_to_string(&to).expect("read"), "old");
        assert_eq!(std::fs::read_to_string(&from).expect("read"), "new");
    }

    /// A delete no wait can help is tried once.
    #[test]
    fn a_missing_file_is_not_waited_for_when_removed() {
        let dir = crate::test_support::fresh_dir("remove-missing");

        let result = remove_file_waiting(&dir.join("clip.mp4.comment.txt"), |_| {
            panic!("waited for a file that is not there")
        });

        assert_eq!(
            result.expect_err("no such file").kind(),
            std::io::ErrorKind::NotFound
        );
    }

    /// Another program looks into the file that is deleted and lets it go a moment later (#805).
    #[cfg(windows)]
    #[test]
    fn a_file_held_for_a_moment_is_removed() {
        let file = crate::test_support::fresh_dir("remove-held-a-moment").join("comment.txt");
        std::fs::write(&file, "old").expect("old");
        let mut held = Some(hold(&file));

        remove_file_waiting(&file, |_| drop(held.take())).expect("removed");

        assert!(!file.exists());
    }

    /// A file that stays in use is given up on, and kept.
    #[cfg(windows)]
    #[test]
    fn a_file_that_stays_held_is_not_removed() {
        let file = crate::test_support::fresh_dir("remove-held-for-good").join("comment.txt");
        std::fs::write(&file, "old").expect("old");
        let held = hold(&file);
        let mut waited = Duration::ZERO;

        assert!(remove_file_waiting(&file, |pause| waited += pause).is_err());

        drop(held);
        assert!(waited > Duration::ZERO && waited < Duration::from_millis(300));
        assert_eq!(std::fs::read_to_string(&file).expect("read"), "old");
    }
}
