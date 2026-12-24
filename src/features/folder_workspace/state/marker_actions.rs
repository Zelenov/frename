//! What the marker keys, the marker list and the progress bar do to the open file's markers:
//! add (a held `F2` draws a range), name, color, resize, delete and jump. The markers live in the file workspace's tag list, like in/out,
//! so saving, undo and renames carry them; this module also writes them into the file when it
//! is saved.

use std::collections::HashSet;
use std::path::Path;

use frename_core::{
    normalize_guid, AddMarkerCommand, DeleteMarkerCommand, FileId, FileTagger, Marker,
    MarkersError, SetMarkerColorCommand, SetMarkerNameCommand, SetMarkerSpanCommand,
    MARKER_SNAP_MS,
};
use iced::widget::operation;
use iced::Task;

use super::FolderWorkspace;
use crate::features::folder_workspace::Message;
use crate::features::markers::{self, view::MARKER_LIST_SCROLLABLE_ID};
use crate::features::media_viewer::{self, video};

/// `Shift+F1` skips a marker the playhead passed less than this ago, so pressing it again
/// while playing goes on to the one before instead of back to the same one.
const PREVIOUS_SLACK_MS: u64 = 750;

/// The GUIDs of `markers`, as compared ([`normalize_guid`]): another program may write one back
/// in other letters.
pub(super) fn guids(markers: &[Marker]) -> HashSet<String> {
    let guids = markers.iter().filter_map(|m| m.guid.as_deref());
    guids.map(normalize_guid).collect()
}

/// Said when markers could not be written into the video, or into a comment inside it.
pub(super) fn markers_not_saved() -> String {
    fl!("markers-not-saved-notice")
}

impl FolderWorkspace {
    /// Apply a marker key or marker list message; `position_ms` is the playhead. Markers kept in
    /// a comment file are in it when this returns.
    pub(super) fn handle_marker(
        &mut self,
        msg: markers::Message,
        position_ms: u64,
    ) -> Task<Message> {
        let before = self.file_workspace.markers().map(<[Marker]>::to_vec);
        // A held `F2` grows its marker with the playhead without a message of its own: the
        // press and the release always write.
        let held_key = matches!(msg, markers::Message::KeyDown | markers::Message::KeyUp);
        let task = self.apply_marker(msg, position_ms);
        if held_key || self.file_workspace.markers().map(<[Marker]>::to_vec) != before {
            return Task::batch([task, self.write_markers_to_comment_now()]);
        }
        task
    }

    /// With markers kept in the comment and the comment in a `.comment.txt`, write the open
    /// clip's marker lines into it now, not when the clip is left, so a crash loses nothing
    /// done here. A write that fails keeps the markers like a failed write into the video does:
    /// the file is marked in the list and the next edit tries again. A clip whose markers are
    /// still the video's, untouched, is left as it is; one edited back to that state loses its
    /// lines again, so the two places agree.
    pub(super) fn write_markers_to_comment_now(&mut self) -> Task<Message> {
        if frename_core::marker_storage() != frename_core::MarkerStorage::Comment {
            return Task::none();
        }
        let (Some(id), Some(path), Some(markers)) = (
            self.file_workspace.file().map(|f| f.id()),
            self.open_clip_path(),
            self.file_workspace.markers(),
        ) else {
            return Task::none();
        };
        let untouched = self
            .markers_in_video
            .get(&id)
            .is_some_and(|read| read.as_slice() == markers);
        let lines: &[Marker] = if untouched { &[] } else { markers };
        match frename_core::write_marker_lines(&path, lines) {
            Ok(true) => {
                self.unsaved_markers.remove(&id);
                Task::none()
            }
            Ok(false) => Task::none(),
            Err(e) => {
                log::warn!("markers of {path:?} not written into the comment file: {e}");
                self.keep_unsaved_markers(
                    id,
                    markers.to_vec(),
                    &fl!("markers-comment-not-saved-notice"),
                )
            }
        }
    }

    /// Keep the markers of the file `id` that could not be written: the file is marked in the
    /// list, the clip shows them when it opens again, and its next save writes them. `text` is
    /// said once, not at every save or edit that fails the same way.
    pub(super) fn keep_unsaved_markers(
        &mut self,
        id: FileId,
        markers: Vec<Marker>,
        text: &str,
    ) -> Task<Message> {
        if self.unsaved_markers.insert(id, markers).is_none() {
            Self::notice(text)
        } else {
            Task::none()
        }
    }

    /// The markers of the file `id` are in its comment: take them out of the video's XMP, so the
    /// two places never disagree. A failed write leaves them there; the comment wins on the
    /// next open, and the next save tries again.
    pub(super) fn move_markers_out_of_video(&mut self, id: FileId, path: &Path) {
        if !self.clear_from_video.contains(&id) {
            return;
        }
        let known = self.known_marker_guids.clone();
        match FileTagger::save_markers(path, &[], &known) {
            Ok(()) => {
                self.clear_from_video.remove(&id);
                self.markers_in_video.remove(&id);
                self.markers_left_in_video.remove(&id);
            }
            Err(e) => {
                log::warn!("markers of {path:?} are in the comment, not out of the video: {e:?}");
            }
        }
    }

    /// The clip `file` was just opened: of the markers frename left in its video, the ones the
    /// video does not have any more were deleted by another program.
    pub(super) fn note_markers_deleted_elsewhere(&mut self, file: &frename_core::File) {
        let id = file.id();
        let shown = guids(self.file_workspace.markers().unwrap_or_default());
        if let Some(deleted) = self.markers_deleted_elsewhere.get_mut(&id) {
            deleted.retain(|guid| !shown.contains(guid));
        }
        let Some(left) = self.markers_left_in_video.get(&id) else {
            return;
        };
        if left.is_subset(&shown) {
            return;
        }
        // A video that cannot be read now may have them still.
        if let Some(held) = FileTagger::load_markers(file.file_path()) {
            let held = guids(&held);
            self.markers_deleted_elsewhere
                .entry(id)
                .or_default()
                .extend(left.difference(&held).cloned());
        }
    }

    /// The markers an undone move brings the clip `file` back with, when they are not where its
    /// comment and video say: its row has them, but the clip opened without them (#747, #751).
    /// The row of a clip that was gone at its save has them too (#520); a saved clip's has none.
    /// Not the ones another program deleted. When the video cannot be read all others come back,
    /// also the ones it may hold still: the save of only some of them would delete those there.
    /// When the row's comment has the marker lines, they are shown already, or the setting was
    /// switched to the video since: then they stay text there, not markers twice.
    pub(super) fn give_back_markers(&mut self, file: &frename_core::File) {
        let row = file.snapshot();
        if !frename_core::markers_from_comment(row.comment())
            .1
            .is_empty()
        {
            return;
        }
        let mut shown = self.file_workspace.markers().unwrap_or_default().to_vec();
        let mut not_lost = guids(&shown);
        if let Some(deleted) = self.markers_deleted_elsewhere.get(&file.id()) {
            not_lost.extend(deleted.iter().cloned());
        }
        // One without a GUID was never frename's to move.
        let lost = row.markers().unwrap_or_default().iter();
        let lost: Vec<Marker> = lost
            .filter(|m| {
                m.guid
                    .as_deref()
                    .is_some_and(|guid| !not_lost.contains(&normalize_guid(guid)))
            })
            .cloned()
            .collect();
        if lost.is_empty() {
            return;
        }
        shown.extend(lost);
        self.file_workspace.take_markers(shown);
        self.unsaved_after_undo.insert(file.id());
    }

    /// Close the open marker row. The name typed in it is one undo step, pushed here, not one
    /// per key.
    pub(super) fn close_marker_row(&mut self) {
        let Some(edit) = self.markers.edit() else {
            return;
        };
        let (guid, original, was_ai) = (
            edit.guid.clone(),
            edit.original_name.clone(),
            edit.original_ai,
        );
        let now = self
            .file_workspace
            .tag_list()
            .marker(&guid)
            .map(|m| m.name.clone());
        match now {
            Some(new) if new != original => {
                self.history.push(Box::new(SetMarkerNameCommand {
                    guid,
                    old: original,
                    new,
                    was_ai,
                }));
            }
            // Typed back to what it was: the marker is as it was, the AI's if it was.
            Some(_) => {
                self.file_workspace
                    .tag_list_mut()
                    .update_marker(&guid, |m| m.ai = was_ai);
            }
            None => {}
        }
        self.markers.close();
    }

    fn apply_marker(&mut self, msg: markers::Message, position_ms: u64) -> Task<Message> {
        use markers::Message as M;
        if self.file_workspace.file().is_none() {
            return Task::none();
        }
        if !matches!(
            msg,
            M::Add | M::KeyDown | M::KeyUp | M::Scrolled(..) | M::RowHeight(..)
        ) {
            self.markers.forget_added();
        }
        match msg {
            M::Add => self.add_marker_key(position_ms, false),
            M::KeyDown => {
                // A press whose release never came (the 📍 button let go outside it) ends
                // there first.
                self.end_held_marker(position_ms);
                self.add_marker_key(position_ms, true)
            }
            M::KeyUp => {
                self.end_held_marker(position_ms);
                Task::none()
            }
            M::SetSpan(guid, start_ms, end_ms) => {
                self.set_marker_span(&guid, start_ms, end_ms);
                Task::none()
            }
            M::AddRange(start_ms, end_ms) => self.add_range(start_ms, end_ms),
            M::DeleteAtPlayhead => self.delete_marker_at(position_ms),
            M::Previous => self.jump_to_marker(position_ms, false),
            M::Next => self.jump_to_marker(position_ms, true),
            M::JumpTo(ms) => {
                if let Some(markers) = self.file_workspace.markers() {
                    self.markers
                        .clicked(markers::view::passed_index(markers, ms));
                }
                seek_exact(ms)
            }
            M::Open(guid) => self.open_marker_row(guid),
            M::Close => {
                self.close_marker_row();
                Task::none()
            }
            M::NameAction(action) => {
                // A name is one line: the field wraps it, `Enter` closes the row.
                if let Some((guid, name)) = self.markers.edit_name(action) {
                    // The editor's name now: the marker is theirs.
                    self.file_workspace
                        .tag_list_mut()
                        .edit_marker(&guid, |m| m.name = name);
                }
                Task::none()
            }
            M::ToggleColorPicker(guid) => {
                self.markers.toggle_color_picker(guid);
                Task::none()
            }
            M::SetColor(guid, color) => {
                self.markers.close_color_picker();
                let Some((old, was_ai)) = self
                    .file_workspace
                    .tag_list()
                    .marker(&guid)
                    .map(|m| (m.color, m.ai))
                else {
                    return Task::none();
                };
                if old != color {
                    self.file_workspace
                        .tag_list_mut()
                        .edit_marker(&guid, |m| m.color = color);
                    self.history.push(Box::new(SetMarkerColorCommand {
                        guid,
                        old,
                        new: color,
                        was_ai,
                    }));
                }
                Task::none()
            }
            M::Delete(guid) => {
                self.delete_marker(&guid);
                Task::none()
            }
            M::Describe(guid) => self.describe_marker(&guid),
            M::DescribeAtPlayhead => self.describe_marker_at(position_ms),
            M::DescribeUnnamed => self.describe_unnamed_markers(false),
            M::ConfirmDescribeUnnamed => self.describe_unnamed_markers(true),
            M::CancelDescribeUnnamed => {
                self.markers.set_describe_all_asked(None);
                Task::none()
            }
            M::StopDescribing(guid) => {
                // The slot of a stopped request frees when its answer is back, not before.
                self.markers.stop_describing(&guid);
                Task::none()
            }
            M::StopDescribingAll => {
                self.markers.stop_all_describing();
                Task::none()
            }
            M::CopyText => self.copy_markers_text(),
            M::ExportText => self.export_markers_text(),
            M::RowHeight(index, height) => {
                self.markers.set_row_height(index, height);
                Task::none()
            }
            M::Scrolled(y, viewport) => {
                self.markers.set_viewport(viewport);
                // The list was just put back (fullscreen): keep the lit marker in view.
                if !self.markers.set_scroll_y(y) || !self.media_viewer.marker_list_shown() {
                    return Task::none();
                }
                let (Some(markers), Some(position_ms)) = (
                    self.file_workspace.markers(),
                    self.media_viewer.video_position_ms(),
                ) else {
                    return Task::none();
                };
                let passed = markers::view::passed_index(markers, position_ms);
                match markers::view::offset_showing_lit(
                    self.markers.row_heights(),
                    passed,
                    y,
                    viewport,
                ) {
                    Some(wanted) => scroll_marker_list_to(wanted),
                    None => Task::none(),
                }
            }
        }
    }

    /// `F2` / `📍`: add a marker at the playhead; or open the row of the marker it just added
    /// (`F2 F2`) or of the one under the playhead, to name it. With a row open, close it and
    /// add without opening, so the next moment can be caught while typing; but right after `F2`
    /// opened the row of the marker under the playhead, `F2` on that marker keeps it open
    /// (`F2 F2` on a marker names it, and the keys typed next must not go to the tag search,
    /// #303). With `held` (the key, not the button), a marker it adds grows into a range until
    /// `F2` comes up.
    fn add_marker_key(&mut self, position_ms: u64, held: bool) -> Task<Message> {
        let Some(markers) = self.file_workspace.markers() else {
            // The list says the file cannot hold markers: a key press never does nothing.
            return self.show_marker_list();
        };
        let near = nearest(markers, position_ms).map(|m| m.guid.clone());
        if self.markers.is_editing() {
            // Kept open only while the playhead is still on the marker of the open row: moved
            // on, `F2` catches the next moment as before.
            // The field takes the keys again: a click on 📍 took them away from it.
            let open = self.markers.edit().map(|edit| edit.guid.clone());
            if open.is_some()
                && near.as_ref() == Some(&open)
                && self.markers.take_recently_opened() == open
            {
                return operation::focus(iced::widget::Id::new(
                    markers::view::MARKER_NAME_INPUT_ID,
                ));
            }
            self.close_marker_row();
            return match near {
                Some(_) => Task::none(),
                None => self.add_marker(position_ms, false, held),
            };
        }
        if let Some(guid) = self.markers.take_recently_added() {
            if self.file_workspace.tag_list().marker(&guid).is_some() {
                return self.open_marker_row(guid);
            }
        }
        match near {
            Some(Some(guid)) => {
                let task = self.open_marker_row(guid.clone());
                self.markers.opened_by_key(guid);
                task
            }
            Some(None) => Task::batch([
                self.show_marker_list(),
                Self::notice(&fl!("markers-read-only-notice")),
            ]),
            None => self.add_marker(position_ms, true, held),
        }
    }

    /// Add a point marker at `position_ms`. One undo step, which takes the marker as it is
    /// when undone, so a range a held `F2` drew goes back and forth whole.
    fn add_marker(&mut self, position_ms: u64, remember: bool, held: bool) -> Task<Message> {
        self.end_comment_session();
        let marker = Marker::new(position_ms);
        let guid = marker.guid.clone().unwrap_or_default();
        self.file_workspace
            .tag_list_mut()
            .add_marker(marker.clone());
        self.history.push(Box::new(AddMarkerCommand { marker }));
        if held {
            self.markers.start_recording(guid.clone(), position_ms);
        }
        if remember {
            self.markers.added(guid);
        }
        Task::none()
    }

    /// While `F2` is held, the marker it added reaches to the playhead (called on every
    /// playback tick).
    pub(super) fn grow_held_marker(&mut self) {
        let Some(position_ms) = self.media_viewer.video_position_ms() else {
            return;
        };
        let Some(recording) = self.markers.recording() else {
            return;
        };
        let (guid, duration_ms) = (recording.guid.clone(), recording.duration_at(position_ms));
        self.file_workspace
            .tag_list_mut()
            .update_marker(&guid, |m| m.duration_ms = duration_ms);
    }

    /// `F2` came up: the held marker ends at the playhead, or stays a point after a short
    /// press or when the playhead did not move past its start. `F2` right after still names
    /// it.
    fn end_held_marker(&mut self, position_ms: u64) {
        let Some(recording) = self.markers.stop_recording() else {
            return;
        };
        let duration_ms = at_least_a_range(recording.duration_at(position_ms));
        let found = self
            .file_workspace
            .tag_list_mut()
            .update_marker(&recording.guid, |m| m.duration_ms = duration_ms);
        if found {
            self.markers.added(recording.guid);
        }
    }

    /// A range's ends were dragged on the bar, or `Alt`+click made it a point: one undo step.
    /// Ends closer than [`markers::MIN_RANGE_MS`] make a point at the start.
    fn set_marker_span(&mut self, guid: &str, start_ms: u64, end_ms: u64) {
        self.end_comment_session();
        let (start_ms, end_ms) = (start_ms.min(end_ms), start_ms.max(end_ms));
        let Some(old) = self
            .file_workspace
            .tag_list()
            .marker(guid)
            .filter(|m| m.is_editable())
            .map(|m| ((m.start_ms, m.duration_ms), m.ai))
        else {
            return;
        };
        let (old, was_ai) = old;
        let new = (start_ms, at_least_a_range(end_ms - start_ms));
        if old == new {
            return;
        }
        self.file_workspace
            .tag_list_mut()
            .edit_marker(guid, |m| (m.start_ms, m.duration_ms) = new);
        self.history.push(Box::new(SetMarkerSpanCommand {
            guid: guid.to_string(),
            old,
            new,
            was_ai,
        }));
    }

    /// `Alt`+drag on the bar drew a range: add it as one undo step. A drag too short to be a
    /// range adds a point.
    fn add_range(&mut self, start_ms: u64, end_ms: u64) -> Task<Message> {
        self.end_comment_session();
        if self.file_workspace.markers().is_none() {
            return self.show_marker_list();
        }
        let (start_ms, end_ms) = (start_ms.min(end_ms), start_ms.max(end_ms));
        let mut marker = Marker::new(start_ms);
        marker.duration_ms = at_least_a_range(end_ms - start_ms);
        self.file_workspace
            .tag_list_mut()
            .add_marker(marker.clone());
        self.history.push(Box::new(AddMarkerCommand { marker }));
        Task::none()
    }

    /// `Shift+F2`: delete the marker under the playhead, saying what happened.
    fn delete_marker_at(&mut self, position_ms: u64) -> Task<Message> {
        if self.markers.is_editing() {
            return Task::none();
        }
        let near = self
            .file_workspace
            .markers()
            .and_then(|markers| nearest(markers, position_ms))
            .map(|m| m.guid.clone());
        match near {
            Some(Some(guid)) => {
                self.delete_marker(&guid);
                Self::notice(&fl!("markers-deleted-notice"))
            }
            // Read-only: another tool wrote it without a GUID, so it could not be found again.
            Some(None) => Self::notice(&fl!("markers-read-only-notice")),
            None => Self::notice(&fl!("markers-no-marker-notice")),
        }
    }

    fn delete_marker(&mut self, guid: &str) {
        self.end_comment_session();
        if self.markers.edit().is_some_and(|e| e.guid == guid) {
            self.close_marker_row();
        }
        self.markers.stop_describing(guid);
        if let Some(marker) = self.file_workspace.tag_list_mut().remove_marker(guid) {
            self.history.push(Box::new(DeleteMarkerCommand { marker }));
        }
    }

    /// `Shift+F1` / `Shift+F3`: jump to the previous / next marker, exactly onto it.
    fn jump_to_marker(&mut self, position_ms: u64, forward: bool) -> Task<Message> {
        let starts = self
            .file_workspace
            .markers()
            .unwrap_or_default()
            .iter()
            .map(|m| m.start_ms);
        let target = if forward {
            starts.filter(|&start| start > position_ms).min()
        } else {
            starts
                .filter(|&start| start + PREVIOUS_SLACK_MS <= position_ms)
                .max()
        };
        target.map_or_else(Task::none, seek_exact)
    }

    /// Show the marker list, in this update: a focus or scroll task started with it must find
    /// the list already there, which a `Task::done` would only show after them.
    pub(super) fn show_marker_list(&mut self) -> Task<Message> {
        self.media_viewer
            .update(media_viewer::Message::Video(video::Message::ShowMarkerList))
            .map(Message::MediaViewer)
    }

    /// Open the row of the marker for editing, with its name focused, in the marker list.
    fn open_marker_row(&mut self, guid: String) -> Task<Message> {
        // The name field takes the keys from the comment box; a row left open for this one is
        // closed first, so what was typed in it is a step.
        self.close_marker_row();
        self.end_comment_session();
        self.file_workspace.set_comment_focused(false);
        let Some(markers) = self.file_workspace.markers() else {
            return Task::none();
        };
        let Some(index) = markers.iter().position(|m| m.has_guid(&guid)) else {
            return Task::none();
        };
        let current = markers[index].name.clone();
        let ai = markers[index].ai;
        self.markers.open(guid, &current, ai);
        let name = iced::widget::Id::new(markers::view::MARKER_NAME_INPUT_ID);
        // A click on a row in view does not scroll the list (§13.2); a row out of view (opened by
        // key) is brought in with a row of context above it.
        let fallback =
            markers::view::row_offset(self.markers.row_heights(), index.saturating_sub(1));
        let (offset, viewport) = (self.markers.scroll_y(), self.markers.viewport());
        let wanted = if viewport > 0.0 {
            crate::ui::scroll::keep_row_in_view(
                offset,
                viewport,
                markers::view::row_offset(self.markers.row_heights(), index),
                markers::view::row_offset(self.markers.row_heights(), index + 1)
                    - crate::ui::tokens::SPACE_XXS,
                fallback,
            )
        } else {
            fallback
        };
        let scroll = if wanted == offset && viewport > 0.0 {
            Task::none()
        } else {
            scroll_marker_list_to(wanted)
        };
        Task::batch([self.show_marker_list(), scroll, operation::focus(name)])
    }

    /// Keep the last marker passed by the playhead in view while the marker
    /// list is shown, except while a row is open for editing. Scrolls only when the followed row
    /// changed, so a list scrolled by hand is not fought on every tick.
    pub(super) fn follow_marker_list(&mut self, force: bool) -> Task<Message> {
        if !self.media_viewer.marker_list_shown() {
            self.markers.follow(None);
            return Task::none();
        }
        if self.markers.is_editing() || self.side_search.is_filtering() {
            return Task::none();
        }
        let (Some(markers), Some(position_ms)) = (
            self.file_workspace.markers(),
            self.media_viewer.video_position_ms(),
        ) else {
            return Task::none();
        };
        let passed = markers::view::passed_index(markers, position_ms);
        if !self.markers.follow(passed) && !force {
            return Task::none();
        }
        scroll_marker_list_to(markers::view::row_offset(
            self.markers.row_heights(),
            passed.unwrap_or(0).saturating_sub(1),
        ))
    }

    /// The open file's markers were just read from it (another file was opened): remember their
    /// GUIDs, and show the markers whose write failed last time instead, if any.
    pub(super) fn markers_loaded(&mut self, id: FileId) {
        match self.file_workspace.markers_from_video() {
            Some(held) => {
                self.markers_in_video.insert(id, held.to_vec());
            }
            None => {
                self.markers_in_video.remove(&id);
            }
        }
        let read = self.file_workspace.markers().unwrap_or_default();
        self.known_marker_guids.extend(guids(read));
        if self.file_workspace.markers().is_none() {
            return;
        }
        if let Some(unsaved) = self.unsaved_markers.get(&id).cloned() {
            self.file_workspace
                .tag_list_mut()
                .set_markers(Some(unsaved));
        }
    }

    /// Write the markers of the file `id` at `path` into it. A failed write keeps them for the
    /// next save and marks the file in the list.
    pub(super) fn save_markers(
        &mut self,
        id: FileId,
        path: &Path,
        markers: &[Marker],
    ) -> Task<Message> {
        let result = FileTagger::save_markers(path, markers, &self.known_marker_guids);
        self.markers_written(id, path, markers, result)
    }

    /// What a write of the markers of the file `id` came to. A failed one says so once, not at
    /// every save.
    pub(super) fn markers_written(
        &mut self,
        id: FileId,
        path: &Path,
        markers: &[Marker],
        result: Result<(), MarkersError>,
    ) -> Task<Message> {
        match result {
            Ok(()) => {
                self.known_marker_guids.extend(guids(markers));
                self.unsaved_markers.remove(&id);
                self.markers_left_in_video.insert(id, guids(markers));
                Task::none()
            }
            Err(MarkersError::CannotHoldMarkers | MarkersError::Damaged) => {
                self.unsaved_markers.remove(&id);
                Task::none()
            }
            Err(MarkersError::WriteFailed(reason)) => {
                log::warn!("markers of {path:?} not saved, kept for the next save: {reason}");
                self.markers_left_in_video.remove(&id);
                self.keep_unsaved_markers(id, markers.to_vec(), &markers_not_saved())
            }
        }
    }

    /// Put the open clip's markers on the clipboard as text.
    fn copy_markers_text(&mut self) -> Task<Message> {
        let text = match self.file_workspace.markers() {
            Some(markers) if !markers.is_empty() => {
                frename_core::native_line_breaks(&frename_core::markers_text(markers))
            }
            _ => return Task::none(),
        };
        match self.set_clipboard_text(text) {
            Ok(()) => Self::notice(&fl!("file-menu-copied")),
            Err(e) => {
                log::warn!("could not copy the markers to the clipboard: {e}");
                Self::notice(&fl!("file-menu-not-copied"))
            }
        }
    }

    /// Ask where to save the open clip's markers as text (`clip.markers.txt` next to the video
    /// to begin with), then write them there.
    fn export_markers_text(&mut self) -> Task<Message> {
        let (Some(path), Some(markers)) = (self.open_clip_path(), self.file_workspace.markers())
        else {
            return Task::none();
        };
        if markers.is_empty() {
            return Task::none();
        }
        let markers = markers.to_vec();
        let suggested = frename_core::markers_text_path(&path);
        Task::perform(
            async move {
                let mut dialog = rfd::AsyncFileDialog::new()
                    .add_filter(fl!("markers-export-file-type"), &["txt"])
                    .set_title(fl!("markers-export"));
                if let Some(folder) = suggested.parent() {
                    dialog = dialog.set_directory(folder);
                }
                if let Some(name) = suggested.file_name() {
                    dialog = dialog.set_file_name(name.to_string_lossy());
                }
                let Some(target) = dialog.save_file().await else {
                    return Message::Noop;
                };
                let target = target.path().to_path_buf();
                match frename_core::write_markers_text(&target, &markers) {
                    Ok(()) => Self::notice_message(&fl!(
                        "markers-exported",
                        name = target
                            .file_name()
                            .map(|n| n.to_string_lossy().into_owned())
                            .unwrap_or_default()
                    )),
                    Err(e) => {
                        log::warn!("markers not written to {target:?}: {e}");
                        Self::notice_message(&fl!("markers-not-exported"))
                    }
                }
            },
            |message| message,
        )
    }

    /// Show a short note over the video's picture.
    pub(super) fn notice(text: &str) -> Task<Message> {
        Task::done(Self::notice_message(text))
    }

    /// Show a note that must be read, not glanced at, over the video's picture: it stays long.
    pub(super) fn long_notice(text: String) -> Task<Message> {
        Task::done(Message::MediaViewer(media_viewer::Message::Video(
            video::Message::ShowLongNotice(text),
        )))
    }

    /// The message that shows a short note over the video's picture, for a task's outcome.
    pub(super) fn notice_message(text: &str) -> Message {
        Message::MediaViewer(media_viewer::Message::Video(video::Message::ShowNotice(
            text.to_string(),
        )))
    }
}

/// `duration_ms`, or 0 (a point) when it is too short to be a range.
fn at_least_a_range(duration_ms: u64) -> u64 {
    if duration_ms < markers::MIN_RANGE_MS {
        0
    } else {
        duration_ms
    }
}

/// The marker nearest the playhead, if one is within [`MARKER_SNAP_MS`] of it.
fn nearest(markers: &[Marker], position_ms: u64) -> Option<&Marker> {
    markers
        .iter()
        .filter(|m| m.start_ms.abs_diff(position_ms) <= MARKER_SNAP_MS)
        .min_by_key(|m| m.start_ms.abs_diff(position_ms))
}

fn seek_exact(ms: u64) -> Task<Message> {
    Task::done(Message::MediaViewer(media_viewer::Message::Video(
        video::Message::SeekExact(ms),
    )))
}

/// Scroll the marker list to `y`: the top of the row before the one to show, so it keeps a
/// row of context above it (see [`markers::view::row_offset`]).
pub(super) fn scroll_marker_list_to(y: f32) -> Task<Message> {
    let offset = iced::widget::scrollable::AbsoluteOffset {
        x: None,
        y: Some(y),
    };
    operation::scroll_to::<()>(iced::widget::Id::new(MARKER_LIST_SCROLLABLE_ID), offset).discard()
}
