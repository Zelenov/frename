use std::path::{Path, PathBuf};

use super::super::traits::Undoable;
use super::super::{UndoContext, UndoError};
use crate::db::{AppStateStore, StoredTagStore};
use crate::tags::{sidecar_name_too_long, target_name_taken};
use crate::{FileId, FileSnapshot};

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
}

impl<SD, ST> Undoable<SD, ST> for NavigateFileCommand
where
    SD: AppStateStore + Clone,
    ST: StoredTagStore + Clone,
{
    fn undo(&mut self, ctx: &mut UndoContext<'_, SD, ST>) -> Result<(), UndoError> {
        if self.renamed() {
            if !self.path_after.exists() {
                return Err(UndoError::FileNotFound(self.path_after.clone()));
            }
            rename_with_sidecars(&self.path_after, &self.path_before)?;
        }
        // A move that renamed nothing gives back the edits its save could not write (a comment, the
        // in/out points). Not after its redo: the saves since may have written them, or do so yet,
        // and the clip's row follows those saves (#733). Nor when another save has given the clip
        // a name since: the names and snapshots recorded here do not know it (#738).
        let still_as_recorded = !self.redone
            && ctx
                .directory
                .file_by_id(self.file_id)
                .is_some_and(|file| file.file_path() == self.path_before);
        if self.renamed() || still_as_recorded {
            ctx.directory
                .rename_file(self.file_id, &self.path_before, &self.snapshot_before);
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

    /// The save renamed the clip: its undo renames it back, but the clip's row keeps
    /// `snapshot_before`, the edits that rename applied.
    fn undo_leaves_unsaved(&self) -> Option<FileId> {
        self.renamed().then_some(self.file_id)
    }
}
