use super::{UndoContext, UndoError};
use crate::{Directory, FileId, FileSnapshot};

/// Trait implemented by every undoable command. Generic over the two store types used by
/// `UndoContext` (SD for Directory, ST for TagList).
pub trait Undoable<SD, ST>: Send {
    fn undo(&mut self, ctx: &mut UndoContext<'_, SD, ST>) -> Result<(), UndoError>;
    fn redo(&mut self, ctx: &mut UndoContext<'_, SD, ST>) -> Result<(), UndoError>;

    /// Whether undoing or redoing it turns a video, so the player must reopen the video to
    /// show it.
    fn turns_a_video(&self) -> bool {
        false
    }

    /// Whether it moves to another file (a navigation), so undoing it is not undoing an edit.
    fn switches_file(&self) -> bool {
        false
    }

    /// Whether it moves a tag, as a drag does. It goes through when the tag file refuses the new
    /// order, so the caller then asks [`crate::TagList::order_refused`] and says so (#755).
    fn moves_a_tag(&self) -> bool {
        false
    }

    /// Whether redoing it renames a file on disk, which the player may hold open (on Windows,
    /// until its video is unloaded; #602).
    fn redo_renames_file(&self) -> bool {
        false
    }

    /// Told just before its redo: the open file and its edits. The redo of a move saves that file
    /// again, and the undo after it must give back these edits: they can hold more than at the
    /// first move (#737), and more than the save manages to write.
    fn redo_leaves(&mut self, _file: FileId, _edits: &FileSnapshot) {}

    /// Whether it only changes the open video (its markers or its turn), which stay editable in
    /// batch mode, unlike tags and the file name.
    fn edits_open_video(&self) -> bool {
        false
    }

    /// The file undoing it leaves with edits that are not in the file on disk, to be undone in
    /// turn: an undone move brings the clip back with the edits it was left with, but renames it
    /// back to its name from before (#611), or a save could not write them (#742). Asked before
    /// the undo. Does not look at in/out points.
    fn undo_leaves_unsaved(&self, _directory: &Directory<SD>) -> Option<FileId> {
        None
    }
}

/// Trait for anything that can receive pushed commands.
pub trait CommandSink<SD, ST> {
    fn push(&mut self, cmd: Box<dyn Undoable<SD, ST>>);
}
