use super::super::traits::Undoable;
use super::super::{UndoContext, UndoError};
use crate::db::{AppStateStore, StoredTagStore};
use crate::TagId;

/// Records a tag creation (CreateTag message — new tag added and saved to store).
/// Undo removes the tag; redo re-creates with the same UUID and original color.
pub struct CreateTagCommand {
    pub tag_id: TagId,
    pub tag_name: String,
    pub color_index: u8,
}

impl<SD, ST> Undoable<SD, ST> for CreateTagCommand
where
    SD: AppStateStore + Clone,
    ST: StoredTagStore + Clone,
{
    fn undo(&mut self, ctx: &mut UndoContext<'_, SD, ST>) -> Result<(), UndoError> {
        ctx.tag_list
            .remove_stored_tag_by_id(self.tag_id)
            .map_err(|e| UndoError::tag_step(self.tag_id, e))
    }

    fn redo(&mut self, ctx: &mut UndoContext<'_, SD, ST>) -> Result<(), UndoError> {
        if !ctx
            .tag_list
            .create_tag_with_id(self.tag_id, self.tag_name.clone())
        {
            return Err(UndoError::TagNotFound(self.tag_id));
        }
        let saved = ctx
            .tag_list
            .save_tag_with_color(self.tag_id, self.color_index);
        if saved.is_err() {
            // The step did not happen: the tag goes again, or a second Ctrl+Y finds its name taken.
            let _ = ctx.tag_list.remove_stored_tag_by_id(self.tag_id);
        }
        saved.map_err(|e| UndoError::tag_step(self.tag_id, e))
    }
}
