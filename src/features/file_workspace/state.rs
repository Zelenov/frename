//! State for file workspace: the file currently being edited and stored tags with checked state.
//!
//! We do not change the open file's snapshot on toggle; we only change the workspace tag list.
//! File workspace does not save; it provides a snapshot (path + tags) that folder workspace persists when switching file.
//!
//! Generic over the store type S (like Directory and TagList). Store is passed to the constructor; used to build the tag list.

use frename_core::ai::block;
use frename_core::{
    File, FileId, FileSnapshot, FolderTagStore, StoredTagStore, TagColorMapping, TagId, TagList,
};
use iced::widget::text_editor;
use std::collections::HashMap;

/// File workspace: current file and stored tags with checked state (source of truth for UI).
/// Generic over the store type S; store is set only in the constructor.
#[derive(Clone, Debug)]
pub struct FileWorkspace<S> {
    loading: bool,
    /// Current file when ready. None while loading or when nothing set.
    file: Option<File>,
    /// Store for tag names (used to build tag list on file change).
    store: S,
    /// Stored tags with checked state (synced from file on load; toggles update only this, not the file).
    tag_list: TagList<S>,
    /// Backing state for the multiline comment editor: the whole comment, its AI description
    /// included, edited as plain text.
    pub comment_content: text_editor::Content,
    /// Height of the comment box, set by dragging the handle above it.
    comment_height: f32,
    /// The comment box takes the whole panel instead of the tags.
    comment_expanded: bool,
    /// The comment box has the keys: its edge draws the focus ring.
    comment_focused: bool,
    /// Markers kept in the comment, read from the video's XMP instead because the comment has
    /// none yet (the clip got them in the other storage, from Premiere or from the AI).
    markers_from_video: Option<Vec<frename_core::Marker>>,
    /// The open clip's markers came from its row in the file list (an undone move brought them
    /// back): neither its comment nor its video has them (#747).
    markers_from_row: bool,
    /// The markers of the clips opened before, as each was left. Kept in the comment they have no
    /// ids there; a clip opened again gets them back from here, for the undo steps (#745).
    markers_left: HashMap<FileId, Vec<frename_core::Marker>>,
}

/// The comment box's heights: at first, lowest, tallest.
pub use crate::ui::tokens::{COMMENT_HEIGHT, COMMENT_MAX_HEIGHT, COMMENT_MIN_HEIGHT};

impl<S: StoredTagStore + Clone> FileWorkspace<S> {
    /// Create a file workspace with the given store. Tag list is built from the store; no file selected.
    pub fn new(store: S) -> Self {
        Self {
            loading: false,
            file: None,
            store: store.clone(),
            tag_list: TagList::new(store, FileSnapshot::default()),
            comment_content: text_editor::Content::new(),
            comment_height: COMMENT_HEIGHT,
            comment_expanded: false,
            comment_focused: false,
            markers_from_video: None,
            markers_from_row: false,
            markers_left: HashMap::new(),
        }
    }

    /// Set the file to work on. When changing file, syncs workspace tags to the current file first, then loads the new one.
    ///
    /// The same file again (same [`FileId`], e.g. after an in-place rename or an undo refresh)
    /// only takes its new path: the tag list keeps the edits not saved yet, markers included,
    /// which must not be read from the file again while a save of them may still be waiting.
    /// Another file gets its clip markers read from the file; read from its comment, they get back
    /// the ids they had when it was left.
    /// When markers are kept in the comment and neither it nor the video has any, the ones in the
    /// file's snapshot are shown: an undone move brings them back (#747).
    pub fn set_file(&mut self, file: Option<File>) {
        match file {
            None => {
                self.remember_markers();
                self.loading = false;
                self.file = None;
                self.tag_list = TagList::new(self.store.clone(), FileSnapshot::default());
            }
            Some(f) => {
                let already_loaded = self
                    .file
                    .as_ref()
                    .is_some_and(|current| current.id() == f.id());
                if already_loaded {
                    self.file = Some(f);
                    return;
                }
                self.remember_markers();
                let mut snapshot = f.snapshot().clone();
                // Markers kept in the comment come out of it while the file is open: they are
                // edited as markers, and saving writes them back as lines.
                self.markers_from_video = None;
                self.markers_from_row = false;
                let mut markers_unread = false;
                let markers = match frename_core::marker_storage() {
                    frename_core::MarkerStorage::Comment => {
                        let (text, mut markers) =
                            frename_core::markers_from_comment(snapshot.comment());
                        snapshot.set_comment(text);
                        if let Some(left) = self.markers_left.get(&f.id()) {
                            frename_core::keep_marker_ids(&mut markers, left);
                        }
                        // A comment without marker lines, on a clip whose video holds some:
                        // they are shown, and move into the comment on the first edit.
                        if markers.is_empty() {
                            match frename_core::FileTagger::load_markers(f.file_path()) {
                                Some(held) if !held.is_empty() => {
                                    self.markers_from_video = Some(held.clone());
                                    markers = held;
                                }
                                // An undone move from when the video held them; they moved into
                                // the comment since, and the next save writes them there (#747).
                                Some(_) => {
                                    markers = f.snapshot().markers().unwrap_or_default().to_vec();
                                    self.markers_from_row = !markers.is_empty();
                                }
                                // The video cannot be read now: it may hold them still.
                                None => markers_unread = true,
                            }
                        }
                        Some(markers)
                    }
                    frename_core::MarkerStorage::InVideo => {
                        frename_core::FileTagger::load_markers(f.file_path())
                    }
                };
                snapshot.set_unread(frename_core::Unread {
                    markers: markers_unread,
                    ..snapshot.unread()
                });
                self.comment_content = text_editor::Content::with_text(snapshot.comment());
                self.file = Some(f);
                self.tag_list = TagList::new(self.store.clone(), snapshot);
                self.tag_list.set_markers(markers);
            }
        }
    }

    /// The open clip is being left: keep its markers for [`Self::markers_left`].
    fn remember_markers(&mut self) {
        if let (Some(open), Some(markers)) = (&self.file, self.tag_list.markers()) {
            self.markers_left.insert(open.id(), markers.to_vec());
        }
    }

    /// Show `markers` for the open clip instead of the ones read from its comment or video: the
    /// clip was opened from edits not saved yet, which hold the markers they were left with.
    /// What the video holds stays noted: the save of those edits has still to take it out.
    pub fn take_markers(&mut self, markers: Vec<frename_core::Marker>) {
        self.tag_list.set_markers(Some(markers));
    }

    /// The markers the open clip's video holds that are shown because the comment has none, as
    /// they were read; see [`Self::set_file`].
    pub fn markers_from_video(&self) -> Option<&[frename_core::Marker]> {
        self.markers_from_video.as_deref()
    }

    /// Whether the open clip's markers are in no file yet; see [`Self::set_file`].
    pub fn markers_from_row(&self) -> bool {
        self.markers_from_row
    }

    /// The current file when ready. Returns None if nothing set or still loading.
    pub fn file(&self) -> Option<&File> {
        if self.loading {
            return None;
        }
        self.file.as_ref()
    }

    /// Stored tags with checked state (use this for UI; checked is the workspace source of truth).
    pub fn tag_list(&self) -> &TagList<S> {
        &self.tag_list
    }

    /// Mutable access to the tag list (used by undo/redo to apply ReorderTagCommand).
    pub fn tag_list_mut(&mut self) -> &mut TagList<S> {
        &mut self.tag_list
    }

    /// Tag name -> color index mapping (for rendering file name chips in lists).
    pub fn tag_color_mapping(&self) -> TagColorMapping {
        self.store.get_tag_color_mapping().unwrap_or_default()
    }

    /// Height of the comment box when it does not take the whole panel.
    pub fn comment_height(&self) -> f32 {
        self.comment_height
    }

    /// Whether the comment box takes the whole panel instead of the tags.
    /// Whether the comment box has the keys.
    pub fn comment_focused(&self) -> bool {
        self.comment_focused
    }

    pub fn set_comment_focused(&mut self, focused: bool) {
        self.comment_focused = focused;
    }

    pub fn comment_expanded(&self) -> bool {
        self.comment_expanded
    }

    /// Resize the comment box, within [`COMMENT_MIN_HEIGHT`]..=[`COMMENT_MAX_HEIGHT`], or let it
    /// take the whole panel.
    pub fn update_comment_layout(&mut self, layout: super::CommentLayout) {
        match layout {
            super::CommentLayout::Grow(by) => {
                self.comment_height =
                    (self.comment_height + by).clamp(COMMENT_MIN_HEIGHT, COMMENT_MAX_HEIGHT);
            }
            super::CommentLayout::ToggleExpanded => self.comment_expanded = !self.comment_expanded,
        }
    }

    /// Whether the comment's cursor is on its last line.
    pub fn comment_cursor_on_last_line(&self) -> bool {
        self.comment_content.cursor().position.line + 1 >= self.comment_content.line_count()
    }

    /// Apply a text_editor action to the comment content and sync the string to tag_list.
    /// `false` when a commented tag it added could not be saved to the folder's tag file (#633).
    pub fn apply_comment_action(&mut self, action: text_editor::Action) -> bool {
        self.comment_content.perform(action);
        let text = self.comment_content.text();
        // text() appends a trailing newline; strip it for storage.
        let trimmed = text.trim_end_matches('\n').to_string();
        self.store_comment(trimmed)
    }

    /// Show the tag list's comment in the comment box again, after an undo or redo changed it.
    pub fn sync_comment_editor(&mut self) {
        let comment = self.tag_list.comment();
        if self.comment_content.text().trim_end_matches('\n') != comment {
            self.comment_content = text_editor::Content::with_text(comment);
        }
    }

    /// Put the comment in the tag list. When the editor's own text (all but the AI
    /// description) goes from empty to non-empty the commented tag is checked, and when it is
    /// cleared the tag is unchecked; any other edit leaves the tag to the user. An AI
    /// description alone never counts. See [`frename_core::active_commented_tag`].
    /// `false` when the commented tag it added could not be saved (#633).
    fn store_comment(&mut self, comment: String) -> bool {
        let was_empty = !block::has_editor_comment(self.tag_list.comment());
        let is_empty = !block::has_editor_comment(&comment);
        self.tag_list.set_comment(comment);
        if was_empty == is_empty {
            return true;
        }
        match frename_core::active_commented_tag() {
            Some(tag) => self.tag_list.set_checked_by_name(&tag, !is_empty),
            None => true,
        }
    }

    /// Clip markers of the current file, in time order; `None` when it cannot hold them.
    pub fn markers(&self) -> Option<&[frename_core::Marker]> {
        self.tag_list.markers()
    }

    /// Set the tag list filter query (case-insensitive contains). Used by the search bar.
    pub fn set_tag_filter(&mut self, query: String) {
        self.tag_list.set_filter(query);
    }

    /// Toggle stored tag by id. Only updates workspace tag_list; file is synced after save.
    /// `false` when it did not change: a tag a file name cannot hold is not checked (#421).
    pub fn toggle_tag_by_id(&mut self, id: TagId) -> bool {
        self.tag_list.toggle_by_id(id)
    }

    /// Remove a stored tag by id from the store and rebuild the tag list. Delegates to TagList.
    pub fn remove_stored_tag_by_id(
        &mut self,
        id: TagId,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        self.tag_list.remove_stored_tag_by_id(id)
    }

    /// Save a snapshot-only tag to the store (add to DB). Delegates to TagList. `Ok(false)`: it
    /// was stored already and nothing changed.
    pub fn save_tag(
        &mut self,
        id: TagId,
    ) -> Result<bool, Box<dyn std::error::Error + Send + Sync>> {
        self.tag_list.save_tag_once(id)
    }

    /// Returns true if any tag in the list has the given name (case-insensitive exact match). Used to
    /// decide whether to show the "create" button in the search bar.
    pub fn has_tag_with_name(&self, name: &str) -> bool {
        self.tag_list.has_tag_with_name(name)
    }

    /// Create a new unsaved tag, insert at the front of both collections, then immediately save to
    /// the store (assigns a random color). Returns the new tag's id.
    pub fn create_and_save_new_tag(
        &mut self,
        name: String,
    ) -> Result<TagId, Box<dyn std::error::Error + Send + Sync>> {
        // An existing name is `AlreadyExists`; a tag file that refuses the save is another error.
        let id = self.tag_list.create_new_tag(name).ok_or_else(|| {
            Box::new(std::io::Error::new(
                std::io::ErrorKind::AlreadyExists,
                "a tag with this name exists, or a file name cannot hold it",
            )) as Box<dyn std::error::Error + Send + Sync>
        })?;
        self.tag_list.save_tag(id)?;
        self.set_tag_filter(String::new());
        Ok(id)
    }

    /// Reorders tags: place `dragged_id` at `drop_index` (file name panel drag). Only reorder entry point.
    pub fn reorder_tag_to_index(&mut self, dragged_id: TagId, drop_index: usize) -> bool {
        self.tag_list.reorder_tag_to_index(dragged_id, drop_index)
    }

    /// Star a stored tag (pin to section 2). Delegates to TagList.
    pub fn star_tag(&mut self, id: TagId) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        self.tag_list.star_tag(id)
    }

    /// Unstar a stored tag (move to section 3). Delegates to TagList.
    pub fn unstar_tag(
        &mut self,
        id: TagId,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        self.tag_list.unstar_tag(id)
    }

    /// Sync Up: copy file name panel order → display/DB. Returns error if persist fails.
    pub fn sync_selected_to_display(
        &mut self,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        self.tag_list.sync_selected_to_display()
    }

    /// Sync Down: copy display/DB order → file name panel. No DB write.
    pub fn sync_display_to_selected(&mut self) {
        self.tag_list.sync_display_to_selected();
    }

    /// Rebuild the tag list from scratch using the given snapshot (but keeping the same store).
    /// Used by paste: constructs a new TagList with the pasted tags as the snapshot.
    /// Uses unlocked mode: display keeps DB order (new unstored tags prepended), selected reflects
    /// the pasted snapshot order.
    /// The markers are kept: they are not tags (see [`TagList::reinitialize_from_snapshot`]).
    pub fn reinitialize_tags_from_snapshot(&mut self, snapshot: FileSnapshot) {
        self.tag_list.reinitialize_from_snapshot(snapshot);
    }

    /// Segment start in seconds for the current file, if set.
    pub fn segment_start_secs(&self) -> Option<f32> {
        self.tag_list.segment_start_secs()
    }

    /// Segment end in seconds for the current file, if set.
    pub fn segment_end_secs(&self) -> Option<f32> {
        self.tag_list.segment_end_secs()
    }

    /// Set the segment start marker to the given position in seconds.
    pub fn set_segment_start_secs(&mut self, secs: Option<f32>) {
        self.tag_list.set_segment_start_secs(secs);
    }

    /// Set the segment end marker to the given position in seconds.
    pub fn set_segment_end_secs(&mut self, secs: Option<f32>) {
        self.tag_list.set_segment_end_secs(secs);
    }

    /// Snapshot of the current file's stable id and workspace tag state.
    /// Used by folder workspace to save when switching file. Does not persist anything.
    pub fn get_snapshot(&self) -> Option<(FileId, FileSnapshot)> {
        let file = self.file()?;
        let id = file.id();
        let snapshot = self.tag_list.file_snapshot();
        Some((id, snapshot))
    }
}

impl Default for FileWorkspace<FolderTagStore> {
    /// Workspace with no folder open yet: the tag store holds nothing until a folder is loaded.
    fn default() -> Self {
        Self::new(FolderTagStore::empty())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::features::file_workspace::CommentLayout;
    use iced::widget::text_editor::{Action, Edit};
    use std::time::SystemTime;

    const BLOCK: &str = "AI: A walk.\n0:00–0:05 Street.\n— Claude Haiku 4.5, 2026-09-26 —";

    fn open(comment: &str) -> FileWorkspace<FolderTagStore> {
        let mut file = File::from_path("C:/clips/clip.mp4", SystemTime::UNIX_EPOCH);
        let mut snapshot = file.snapshot().clone();
        snapshot.set_comment(comment.to_string());
        file.set_file_snapshot(&snapshot);
        let mut workspace = FileWorkspace::default();
        workspace.set_file(Some(file));
        workspace
    }

    fn saved_comment(workspace: &FileWorkspace<FolderTagStore>) -> String {
        let (_, snapshot) = workspace.get_snapshot().expect("open file");
        snapshot.comment().to_string()
    }

    fn tags(workspace: &FileWorkspace<FolderTagStore>) -> Vec<String> {
        workspace.tag_list().file_snapshot().tags().to_vec()
    }

    #[test]
    fn the_comment_box_resizes_within_its_limits_and_expands() {
        let mut workspace = open("");
        assert_eq!(workspace.comment_height(), COMMENT_HEIGHT);
        workspace.update_comment_layout(CommentLayout::Grow(40.0));
        assert_eq!(workspace.comment_height(), COMMENT_HEIGHT + 40.0);
        workspace.update_comment_layout(CommentLayout::Grow(-10_000.0));
        assert_eq!(workspace.comment_height(), COMMENT_MIN_HEIGHT);
        workspace.update_comment_layout(CommentLayout::Grow(10_000.0));
        assert_eq!(workspace.comment_height(), COMMENT_MAX_HEIGHT);

        assert!(!workspace.comment_expanded());
        workspace.update_comment_layout(CommentLayout::ToggleExpanded);
        assert!(workspace.comment_expanded());
        workspace.update_comment_layout(CommentLayout::ToggleExpanded);
        assert!(!workspace.comment_expanded());
        assert_eq!(
            workspace.comment_height(),
            COMMENT_MAX_HEIGHT,
            "collapsing gives the box its height back"
        );
    }

    #[test]
    fn typing_on_the_last_line_is_told_apart() {
        let mut workspace = open(
            "one
two",
        );
        assert!(
            !workspace.comment_cursor_on_last_line(),
            "starts at the top"
        );
        workspace.apply_comment_action(Action::Move(text_editor::Motion::DocumentEnd));
        assert!(workspace.comment_cursor_on_last_line());
    }

    #[test]
    fn the_box_holds_the_whole_comment_ai_description_included() {
        let comment = format!("Mine\n\n{BLOCK}");
        let mut workspace = open(&comment);
        assert_eq!(
            workspace.comment_content.text().trim_end_matches('\n'),
            comment
        );

        workspace.apply_comment_action(Action::Edit(Edit::Insert('!')));
        assert_eq!(saved_comment(&workspace), format!("!{comment}"));
    }

    #[test]
    fn an_ai_description_alone_does_not_check_the_commented_tag() {
        let mut workspace = open(BLOCK);
        assert!(tags(&workspace).is_empty());
        workspace.apply_comment_action(Action::Edit(Edit::Insert('x')));
        workspace.apply_comment_action(Action::Edit(Edit::Enter));
        workspace.apply_comment_action(Action::Edit(Edit::Enter));
        assert_eq!(saved_comment(&workspace), format!("x\n\n{BLOCK}"));
        assert_eq!(
            tags(&workspace),
            ["Commented"],
            "the editor's first letter counts"
        );
        for _ in 0..3 {
            workspace.apply_comment_action(Action::Edit(Edit::Backspace));
        }
        assert_eq!(saved_comment(&workspace), BLOCK);
        assert!(
            tags(&workspace).is_empty(),
            "clearing the editor's text unchecks it though the block stays"
        );
    }
}
