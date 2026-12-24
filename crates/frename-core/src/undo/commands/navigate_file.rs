use std::path::{Path, PathBuf};

use super::super::traits::Undoable;
use super::super::{UndoContext, UndoError};
use crate::db::{AppStateStore, StoredTagStore};
use crate::recovery::saved_what_was_wanted;
use crate::tags::{sidecar_name_too_long, target_name_taken};
use crate::{File, FileId, FileSnapshot};

/// Records a file navigation (next / previous / indexed) together with its deferred save.
/// One Ctrl+Z reverses both the rename on disk and the file selection change. When the save
/// renamed nothing (no tag change, or the system refused it), neither does the undo or the redo.
pub struct NavigateFileCommand {
    /// Stable id of the file that was renamed (navigated away from).
    pub file_id: FileId,
    /// Stable id of the file that was navigated to (restored on redo).
    pub to_file_id: FileId,
    /// Path of the file before the deferred rename.
    pub path_before: PathBuf,
    /// Path after save_and_reparse. Equals `path_before` when the save renamed nothing: no change
    /// of the name, or the system refused it.
    pub path_after: PathBuf,
    pub snapshot_before: FileSnapshot,
    pub snapshot_after: FileSnapshot,
    /// Set by the redo; `false` in a new step.
    pub redone: bool,
}

/// Rename `from` to `to` with the comment, subtitle and transcript files that travel with it.
/// Refuses, changing nothing, when `to` or one of its sidecars exists, or a sidecar's name under
/// `to` would be too long: the same guards as the save that made the rename, so Ctrl+Z / Ctrl+Y
/// never replace another clip nor leave a sidecar behind (#526).
fn rename_with_sidecars(from: &Path, to: &Path) -> Result<(), UndoError> {
    if target_name_taken(from, to) {
        return Err(UndoError::NameTaken(to.to_path_buf()));
    }
    if sidecar_name_too_long(from, to).is_some() {
        return Err(UndoError::NameTooLong(to.to_path_buf()));
    }
    crate::recovery::rename_clip(from, to, false)?;
    Ok(())
}

impl NavigateFileCommand {
    /// Whether the save of the move renamed the clip.
    fn renamed(&self) -> bool {
        self.path_before != self.path_after
    }

    /// Whether `file`, the clip's row, holds something else than the save of the move left.
    fn saved_more_since(&self, file: &File) -> bool {
        file.file_path() != self.path_after
            || !saved_what_was_wanted(&self.snapshot_after, file.snapshot(), true)
    }
}

impl<SD, ST> Undoable<SD, ST> for NavigateFileCommand
where
    SD: AppStateStore + Clone,
    ST: StoredTagStore + Clone,
{
    fn undo(&mut self, ctx: &mut UndoContext<'_, SD, ST>) -> Result<(), UndoError> {
        // The first undo gives back the edits the move's save was given, also one it could not
        // write (a comment whose file is read-only). A save after a redo may have written what
        // that save did not (a tag, a comment, in/out points): then the clip's row follows it,
        // and the name and snapshots recorded here do not (#733, #737).
        let row = ctx
            .directory
            .file_by_id(self.file_id)
            .filter(|file| self.redone && self.saved_more_since(file));
        let (from, edits) = match row {
            Some(file) => (file.file_path().to_path_buf(), file.snapshot().clone()),
            None => (self.path_after.clone(), self.snapshot_before.clone()),
        };
        if self.renamed() && from != self.path_before {
            if !from.exists() {
                return Err(UndoError::FileNotFound(from));
            }
            rename_with_sidecars(&from, &self.path_before)?;
        }
        if self.renamed() || !self.redone {
            ctx.directory
                .rename_file(self.file_id, &self.path_before, &edits);
        }
        ctx.directory
            .select_by_id(self.file_id)
            .ok_or(UndoError::FileNotFound(self.path_before.clone()))?;
        Ok(())
    }

    fn redo(&mut self, ctx: &mut UndoContext<'_, SD, ST>) -> Result<(), UndoError> {
        // From the name the clip has now, not `path_before`: the undo left its edits unsaved, and
        // a save since then (the redo of a tag, a file action) may have renamed it already (#723).
        let from = ctx
            .directory
            .file_by_id(self.file_id)
            .map_or(self.path_before.as_path(), |file| file.file_path())
            .to_path_buf();
        // With nothing to rename the clip's row stays as it is, for the same reason as in `undo`.
        if self.renamed() && from != self.path_after {
            if !from.exists() {
                return Err(UndoError::FileNotFound(from));
            }
            rename_with_sidecars(&from, &self.path_after)?;
            ctx.directory
                .rename_file(self.file_id, &self.path_after, &self.snapshot_after);
        }
        self.redone = true;
        ctx.directory
            .select_by_id(self.to_file_id)
            .ok_or(UndoError::FileNotFound(self.path_after.clone()))?;
        Ok(())
    }

    fn switches_file(&self) -> bool {
        true
    }

    fn redo_renames_file(&self) -> bool {
        self.renamed()
    }

    /// The save renamed the clip: its undo renames it back, but the clip's row keeps the edits
    /// that rename applied.
    fn undo_leaves_unsaved(&self) -> Option<FileId> {
        self.renamed().then_some(self.file_id)
    }
}
