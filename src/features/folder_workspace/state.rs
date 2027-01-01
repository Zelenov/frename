//! State for folder workspace: only data and selection logic.
//!
//! Owns: loaded folder (directory + files), currently selected file, loading flag.
//! Also holds child feature state (video, rename panel) and workspace layout (splitter positions).
//! No UI concepts (scrollable, shape, size of children)—only data passed to feature views.
//! Each feature view decides how it looks; the workspace view only arranges regions.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use frename_core::undo::History;
use frename_core::{
    AppDatabase, AppStateStore, CheckTagsCommand, CreateTagCommand, DeleteTagCommand, File, FileId,
    FileSnapshot, FolderAndFile, FolderTagStore, LoggingAppStateStore, Marker, NavigateFileCommand,
    PasteTagsCommand, RenameFileCommand, ReorderTagCommand, SaveAndReparse, SaveTagCommand,
    Segment, SetCommentCommand, SetSegmentCommand, SetSegmentEndCommand, SetSegmentStartCommand,
    StarTagCommand, SyncTagOrderCommand, ToggleTagCommand, UndoContext, UndoError,
};
use rfd;

use super::messages::GlobalSearchKey;
use super::Directory;
use iced::widget::operation;
use iced::{Subscription, Task};

use crate::features::batch::{self, BatchState, ItemResult, ItemStatus};
use crate::features::drag_out::{self, DragOutState};
use crate::features::file_menu::{self, FileAction, FileMenuState};
use crate::features::file_name_panel::{self, FileNamePanelState};
use crate::features::file_workspace::FileWorkspace;
use crate::features::folder;
use crate::features::markers::MarkersState;
use crate::features::media_viewer::{self, video as media_viewer_video, MediaViewerState};
use crate::features::recent_folders::{self, RecentFoldersState};
use crate::features::sync_panel;
use crate::features::tag_grid::groups::Shape;
use crate::features::tag_panel::{self, TagPanelState, TAG_LIST_SCROLLABLE_ID};
use crate::features::video_controls;
use crate::ui::tokens::{
    FILE_LIST_MAX_WIDTH, FILE_LIST_MIN_WIDTH, FILE_LIST_WIDTH, SPLITTER_HIT, VIDEO_MIN_WIDTH,
    VIDEO_WIDTH,
};
use crate::widgets::search_bar::SEARCH_BAR_INPUT_ID;

use super::Message;

mod drag_out_actions;
mod file_actions;
mod journal;
mod marker_actions;
mod marker_ai;
mod recent_list;
mod rotation;
mod side_search;
mod solo;

/// How many actions undo/redo keeps. Reset per folder, since tags are per folder.
const HISTORY_DEPTH: usize = 50;

/// How long typing in the notes for the AI must pause before they are written to the folder.
const AI_NOTES_SAVE_DELAY: std::time::Duration = std::time::Duration::from_millis(700);

/// Concrete history type for this workspace: Directory uses LoggingAppStateStore<AppDatabase>,
/// TagList uses the tag store of the open folder.
type WorkspaceHistory = History<LoggingAppStateStore<AppDatabase>, FolderTagStore>;

/// What an undo or redo step did to the open clip, for what to refresh after it.
#[derive(Clone, Copy)]
struct UndoKind {
    /// It turned the video: the player reopens it.
    turns_a_video: bool,
    /// It only changed markers: nothing is saved or reopened.
    markers_only: bool,
    /// It moved a tag: the folder's tag file may have refused the order.
    moved_a_tag: bool,
    /// The folder's tag order was refused before the step already, which said so then.
    order_was_unsaved: bool,
}

/// What a running job holds back.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Hold {
    /// The clip the job works on.
    Clip,
    /// The folder: no other folder opens, no file moves, nothing is undone.
    Folder,
}

/// The job's item that has begun (marked running) and is about to run on its thread.
struct BatchItem {
    id: FileId,
    operation: batch::Operation,
    cancel: std::sync::Arc<std::sync::atomic::AtomicBool>,
    progress: std::sync::Arc<batch::ItemProgress>,
}

/// A navigation whose save has not run yet.
struct WaitingMove {
    left: FileId,
    to: FileId,
    /// The history's mark when it happened.
    mark: frename_core::Mark,
    /// Saves of `left` that waited already when it happened (an undone tag, an earlier
    /// navigation): they run before its own.
    saves_before: usize,
}

/// Folder workspace: owns directory, loading. Current file is the directory's selection.
pub struct FolderWorkspace {
    /// Runs of the open clip started without the batch panel (#249).
    solo: solo::Solo,
    directory: Option<Directory>,
    loading: bool,
    /// The folder the newest scan opens. A scan of another folder that ends later is dropped, so
    /// the folder opened last is the one that stays (#481). It tells folders apart, not scans: a
    /// folder asked for twice shows whichever of its scans ends, as a reload does.
    scanning: Option<PathBuf>,
    /// File currently being edited: copy of file + tag selection. Rename panel reads/updates this.
    file_workspace: FileWorkspace<FolderTagStore>,
    media_viewer: MediaViewerState,
    tag_panel: TagPanelState,
    file_name_panel: FileNamePanelState,
    /// Deferred renames: set when media must unload before a file can be renamed. Usually one
    /// entry (the file just left); a second can queue up if another save (closing, opening
    /// another folder, switching files again) is requested before the first `Unloaded` fires,
    /// since only one video is ever loaded — pushed, never overwritten, so an earlier entry is
    /// never silently dropped. Applied in order once `Unloaded` fires.
    pending_file_updates: Vec<(FileId, FileSnapshot)>,
    /// The path of the open clip being read again from disk on purpose (opening it again): its
    /// next opening does not take the markers of the edits it was left with.
    reread_path: Option<PathBuf>,
    /// A folder scan waiting for a playing video to unload first, since the open file's pending
    /// edits (in `pending_file_updates`) may rename it.
    pending_scan: Option<FolderAndFile>,
    /// The window close waiting for a playing video to unload first. Sets it apart from a plain
    /// file switch: once the pending saves are applied, the video must not be reopened — the
    /// app is closing, not moving to another file.
    closing: bool,
    /// Batch mode: checked files, the chosen action and its job.
    batch: BatchState,
    /// The job has ended and `BatchFinished` has not been handled yet: its outcome is still to be
    /// reported, so the next queued run waits for that.
    batch_end_pending: bool,
    /// The job's next item is the clip that plays: it starts once the video has unloaded, since
    /// the item may write into and rename that very file.
    batch_item_waits_for_unload: Option<BatchItem>,
    /// Marker "Describe with AI" requests whose answer has not come back yet, stopped ones too.
    marker_requests: usize,
    /// Notes for the AI typed and not yet written: the folder and the text (#310). Written when
    /// typing pauses, at once on a folder change or when the window closes.
    pending_ai_notes: Option<(PathBuf, String)>,
    /// Edits of the notes so far: only the wait of the last one writes.
    ai_notes_edits: u64,
    /// The notes editor has the keys: undo and redo are its own, not the open clip's.
    notes_focused: bool,
    /// Of those, the ones (guid, request number) that have not yet let go of the clip: one may
    /// still be reading its frames, which holds the file open. A request leaves this on
    /// `Stage::Released` or when it ends, whichever comes first.
    marker_readers: std::collections::HashSet<(String, u64)>,
    /// The file being renamed in place in the folder list, if any.
    inline_rename: Option<folder::InlineRename>,
    /// The file list's filter menu is open.
    filter_menu_open: bool,
    /// The folders opened recently: the dropdown by the open button and the empty screen's list.
    recent_folders: RecentFoldersState,
    /// The app database every read and write of the workspace goes to: the recent folders, the
    /// last batch run, the panel widths, the last session. A test gives each workspace its own.
    app_db: AppDatabase,
    /// Bumped per folder, so a comment batch for a folder no longer open is dropped.
    comment_load_generation: u64,
    /// Frame of the loading spinner shown in rows whose comment is still loading.
    spinner_frame: usize,
    /// The ID of the file navigated to (captured after dir.select_*).
    /// Taken by apply_file_opened, which pairs it with the file left.
    pending_to_file_id: Option<FileId>,
    /// The navigations whose save has not run yet, oldest first. apply_file_updated pushes the
    /// NavigateFileCommand of each from its own save, at its mark: under the steps made on the
    /// clip navigated to while the save waited. A list, not one value, so navigations before the
    /// video unloads each get their own step.
    navigation_targets: Vec<WaitingMove>,
    left_width: f32,
    folder_width: f32,
    /// Last reported tag list scroll offset and viewport height (for scroll-into-view).
    tag_list_scroll_y: Option<f32>,
    tag_list_viewport_height: Option<f32>,
    /// Last reported folder list scroll offset and viewport height (for scroll-into-view).
    folder_scroll_y: Option<f32>,
    folder_viewport_height: Option<f32>,
    /// The batch header's last reported height (0 without it): a taller one may cover the open
    /// file (#694).
    folder_header_height: f32,
    /// Internally copied tag names (for paste onto another file).
    copied_tags: Option<Vec<String>>,
    /// Undo/redo history for all undoable actions.
    history: WorkspaceHistory,
    /// The open file's tags and comment when the comment box was first typed in; the typing up
    /// to the box losing the keys (or the file changing) is one undo step.
    comment_session: Option<FileSnapshot>,
    /// Whether the media viewer is currently shown fullscreen (F5).
    media_fullscreen: bool,
    /// A redo that renames the clip open in the player waits for its video to let go, as a save
    /// does (#602); it runs on `MediaViewer::Unloaded`.
    redo_after_unload: bool,
    /// The marker list's own state: the row being edited and what `F2` did last.
    markers: MarkersState,
    /// The search over the side list (#170).
    side_search: crate::features::media_viewer::video::SideSearch,
    /// Every marker GUID read from or written to a file this session. A save deletes a file
    /// marker whose GUID is here but no longer in the list: the user deleted it. Other markers
    /// frename never saw (added by Premiere while the file was open) are kept. GUIDs are unique
    /// across files, so one set serves them all.
    known_marker_guids: HashSet<String>,
    /// Markers whose write into their file failed (the file read-only or open in Premiere),
    /// kept until the file is saved again. By `FileId`, which the next folder scan renews.
    unsaved_markers: HashMap<FileId, Vec<Marker>>,
    /// Files shown with the markers their video holds, while markers are kept in the comment:
    /// as read. Untouched, they stay in the video; edited, they move into the comment.
    markers_in_video: HashMap<FileId, Vec<Marker>>,
    /// The open clip's state when it was opened or last saved: edits are journaled once the clip
    /// differs from this.
    journal_baseline: Option<(FileId, frename_core::recovery::Entry)>,
    /// What the recovery journal holds of the open clip.
    journal_written: Option<(FileId, frename_core::recovery::Entry)>,
    /// The open clip was reopened with edits still waiting to be saved: journal it as it is.
    journal_force: bool,
    /// Clips an undone move brought back with edits their files on disk do not have, as it renamed
    /// them back or a save could not write the edits: until their next save, the one after a redo
    /// included (#611, #742).
    unsaved_after_undo: HashSet<FileId>,
    /// Clips whose last save could not write their in/out points (or a changed comment).
    points_not_written: HashSet<FileId>,
    /// The clip whose journal entry is being written (one write at a time).
    journal_in_flight: Option<FileId>,
    /// That clip was saved while its entry was being written: the entry is removed when the
    /// write lands.
    journal_saved_while_writing: bool,
    /// Messages from the start (edits restored after a crash), shown once a clip is open.
    startup_notes: Vec<String>,
    /// Files whose markers were shown from the video and then edited into the comment: the
    /// video's own are taken out once a save shows the comment holds them. Kept apart from
    /// `markers_in_video`, which is replaced whenever the clip is opened again: a save still
    /// waiting for the video to unload must find it after a reopen.
    clear_from_video: HashSet<FileId>,
    /// A press on a file row that may become a drag out of the window.
    drag_out: DragOutState,
    /// Ctrl/Shift held right now, as of the last `ModifiersChanged`/window-unfocus event: a
    /// mouse click carries no modifiers of its own in iced, so a file-row click reads this.
    modifiers: iced::keyboard::Modifiers,
    /// The file a Shift+click range runs from: the last Ctrl-clicked file, or, once multi-select
    /// starts without one (a first Shift+click), the file that was open before it. `None` outside
    /// multi-selection, so the next one starts fresh from whatever is open then.
    select_anchor: Option<FileId>,
    /// The file context menu (right-click on a file).
    file_menu: FileMenuState,
    /// A file menu action waiting for its file's pending edits to reach the disk, so it acts on
    /// the file's final name. Run by the save of that file.
    pending_file_action: Option<(FileId, FileAction)>,
    /// The system clipboard, kept open: on Linux what was copied lasts only while it is.
    clipboard: Option<arboard::Clipboard>,
}

/// The video pane's and the file list's widths, kept within their limits (§13.9).
fn column_widths(video: f32, file_list: f32) -> (f32, f32) {
    (
        video.max(VIDEO_MIN_WIDTH),
        file_list.clamp(FILE_LIST_MIN_WIDTH, FILE_LIST_MAX_WIDTH),
    )
}

/// The one-line text fields of the main window that iced lets Ctrl+Z and Ctrl+Y through
/// (#488, #499): while one of them has the focus, Undo and Redo do nothing. A new batch one-line
/// field goes here and in [`WRITING_FIELDS`].
const LINE_FIELDS: &[&str] = &[
    folder::FOLDER_RENAME_INPUT_ID,
    crate::features::video_controls::view::TIME_EDIT_ID,
    batch::describe_ai::ONE_OFF_NOTES_ID,
    batch::pipeline::CAP_FIELD_ID,
];

/// The text fields that keep `Ctrl+Alt+←/→`, `Alt+←/→` and `Home` while they have the focus: the
/// comment box, the time field and batch mode's one-line fields (#621); a new batch one-line
/// field goes here and in [`LINE_FIELDS`]. Not the search fields, where the keys still act, nor
/// the rename field: while a file name is typed `Ctrl+Alt+←/→` and `Alt+←/→` still turn and step
/// the clip, and `Home` asks the rename field separately.
const WRITING_FIELDS: &[&str] = &[
    crate::features::file_workspace::view::COMMENT_EDITOR_ID,
    crate::features::video_controls::view::TIME_EDIT_ID,
    batch::describe_ai::ONE_OFF_NOTES_ID,
    batch::pipeline::CAP_FIELD_ID,
];

/// The answer to "which of these fields has the focus?" for a key a field may keep: nothing while
/// one of them is typed in (the key stays with its text), else the key's `message` (#621; Undo and
/// Redo ask [`LINE_FIELDS`], the video keys [`WRITING_FIELDS`]).
fn keep_or_send(field: Option<&str>, message: Message) -> Message {
    match field {
        Some(_) => Message::Noop,
        None => message,
    }
}

/// Takes the keys from the one focusable widget with this id and leaves every other one as it
/// is (iced's own `unfocus` takes them from all, the rename field and comment box included).
fn unfocus_only(target: iced::widget::Id) -> impl iced::advanced::widget::Operation<()> {
    use iced::advanced::widget::operation::{Focusable, Operation};
    struct UnfocusOnly {
        target: iced::widget::Id,
    }
    impl Operation<()> for UnfocusOnly {
        fn focusable(
            &mut self,
            id: Option<&iced::widget::Id>,
            _bounds: iced::Rectangle,
            state: &mut dyn Focusable,
        ) {
            if id == Some(&self.target) {
                state.unfocus();
            }
        }

        fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation<()>)) {
            operate(self);
        }
    }
    UnfocusOnly { target }
}

impl FolderWorkspace {
    /// Whether one of [`LINE_FIELDS`] is on screen, so Undo and Redo must ask its focus first:
    /// a file name being edited, the time field, or batch mode with its fields.
    fn may_be_typing_in_a_line(&self) -> bool {
        self.inline_rename.is_some()
            || self.media_viewer.is_editing_time()
            || self.batch.is_active()
    }

    pub fn new() -> Self {
        Self::with_app_db(AppDatabase::new())
    }

    /// A workspace that reads and writes `app_db` instead of the global app database.
    pub fn with_app_db(app_db: AppDatabase) -> Self {
        let (left_width, folder_width) = app_db
            .get_window_state()
            .and_then(|w| {
                if w.left_panel_width > 0.0 && w.folder_panel_width > 0.0 {
                    Some((w.left_panel_width, w.folder_panel_width))
                } else {
                    None
                }
            })
            .unwrap_or((VIDEO_WIDTH, FILE_LIST_WIDTH));
        // A width saved by an older version or on a smaller screen is raised to the minimum.
        let (left_width, folder_width) = column_widths(left_width, folder_width);
        let mut recent_folders = RecentFoldersState::default();
        recent_folders.set_entries(
            app_db.get_recent_folders(),
            frename_core::recent_folders::now_ms(),
        );
        let mut batch = BatchState::default();
        if let Some(run) = app_db.get_batch_run() {
            batch.restore_last_run(run);
        }
        Self {
            directory: None,
            loading: false,
            scanning: None,
            file_workspace: FileWorkspace::<FolderTagStore>::default(),
            media_viewer: MediaViewerState::default(),
            tag_panel: TagPanelState::default(),
            file_name_panel: FileNamePanelState::default(),
            pending_file_updates: Vec::new(),
            reread_path: None,
            pending_scan: None,
            closing: false,
            batch,
            batch_item_waits_for_unload: None,
            batch_end_pending: false,
            marker_requests: 0,
            pending_ai_notes: None,
            ai_notes_edits: 0,
            notes_focused: false,
            marker_readers: std::collections::HashSet::new(),
            inline_rename: None,
            filter_menu_open: false,
            recent_folders,
            app_db,
            comment_load_generation: 0,
            spinner_frame: 0,
            pending_to_file_id: None,
            navigation_targets: Vec::new(),
            left_width,
            folder_width,
            tag_list_scroll_y: None,
            tag_list_viewport_height: None,
            folder_scroll_y: None,
            folder_viewport_height: None,
            folder_header_height: 0.0,
            copied_tags: None,
            history: WorkspaceHistory::new(HISTORY_DEPTH),
            comment_session: None,
            media_fullscreen: false,
            redo_after_unload: false,
            markers: MarkersState::default(),
            side_search: Default::default(),
            known_marker_guids: HashSet::new(),
            unsaved_markers: HashMap::new(),
            markers_in_video: HashMap::new(),
            solo: solo::Solo::default(),
            journal_baseline: None,
            journal_written: None,
            journal_force: false,
            unsaved_after_undo: HashSet::new(),
            points_not_written: HashSet::new(),
            journal_in_flight: None,
            journal_saved_while_writing: false,
            startup_notes: Vec::new(),
            clear_from_video: HashSet::new(),
            drag_out: DragOutState::default(),
            modifiers: iced::keyboard::Modifiers::empty(),
            select_anchor: None,
            file_menu: FileMenuState::default(),
            pending_file_action: None,
            clipboard: None,
        }
    }

    pub fn update(&mut self, message: Message) -> Task<Message> {
        let task = self.update_message(message);
        // Runs of one clip move on after every message: their reads come in as messages.
        Task::batch([task, self.advance_solo()])
    }

    fn update_message(&mut self, message: Message) -> Task<Message> {
        self.drop_stale_describe_all_question();
        // The open recent folders list has the arrows, Enter and Esc, also in batch mode.
        if let Some(key) = self.recent_folders_key(&message) {
            return key.map_or_else(Task::none, |key| self.handle_recent_folders(key));
        }
        if self.is_blocked(&message) {
            return self
                .blocked_notice(&message)
                .map_or_else(Task::none, |note| Self::notice(&note));
        }
        match message {
            // While a marker row is open, keys belong to its fields: `[b-roll]` is typed, not in
            // and out. Undo and redo are the exception: they close the row first (below), so
            // they never leave a row open on a marker they remove.
            Message::SetSegmentStart
            | Message::SetSegmentEnd
            | Message::TagPanel(tag_panel::Message::ToggleSelectedTag)
            | Message::CopyTags
            | Message::PasteTags
            | Message::RotateVideoWhileTyping(_)
            | Message::StepFrameWhileTyping(_)
            | Message::GoToStartWhileTyping
                if self.markers.is_editing() =>
            {
                Task::none()
            }
            Message::OpenPath(path) => self.open_path(path),
            Message::LoadLastSession => {
                Task::batch([self.load_last_session(), self.reload_recent_folders()])
            }
            Message::RecentFolders(msg) => self.handle_recent_folders(msg),
            Message::ScanFolder(pair) => self.begin_scan_folder(pair),
            Message::FolderLoaded {
                directory,
                target_file,
            } => self.folder_loaded(directory, target_file),
            Message::FolderLoadFailed(folder) => self.folder_load_failed(&folder),
            Message::FileOpened(file) => self.apply_file_opened(file),
            Message::FileUpdated { id, snapshot } => self.apply_file_updated(id, snapshot),
            Message::Batch(msg) => self.handle_batch(msg),
            Message::PrepareBatch(operation) => {
                let files = self.listed_ids();
                Task::done(Message::Batch(batch::Message::Prepare { operation, files }))
            }
            Message::BatchItemDone { id, result } => self.batch_item_done(id, result),
            Message::BatchFinished => self.batch_finished(),
            Message::CommentBatchLoaded {
                generation,
                results,
            } => self.comment_batch_loaded(generation, results),
            // The tick doubles as the pump for the start-up notes: it runs while a clip is open,
            // which is when they can be shown.
            Message::JournalTick => Task::batch([self.journal_tick(), self.show_startup_notes()]),
            Message::ShowDescribing(name) => {
                let guid = self
                    .file_workspace
                    .markers()
                    .and_then(|markers| markers.iter().find(|m| m.name == name))
                    .and_then(|m| m.guid.clone());
                if let Some(guid) = guid {
                    let _ = self.markers.start_describing(&guid);
                }
                Task::none()
            }
            Message::ShowBatchRetry(seconds) => {
                let files: Vec<FileId> = self.directory.as_ref().map_or_else(Vec::new, |dir| {
                    dir.all_files()
                        .filter(|f| self.batch.is_checked(f.id()))
                        .map(|f| f.id())
                        .collect()
                });
                if !self.batch.start(files) {
                    // The clip lengths are still being read: try again shortly.
                    return Task::future(async move {
                        tokio::time::sleep(std::time::Duration::from_millis(300)).await;
                        Message::ShowBatchRetry(seconds)
                    });
                }
                if self.batch.begin_next().is_some() {
                    if let Some(progress) = self.batch.item_progress() {
                        batch::describe_ai::show_retry(&progress, seconds);
                    }
                }
                Task::none()
            }
            Message::ShowDescribeFilesKept => {
                let kept = batch::ItemResult {
                    note: Some(fl!("batch-ai-describe-file-kept")),
                    ..batch::ItemResult::new(batch::ItemStatus::Done, None)
                };
                self.finish_demo_job(Message::ShowDescribeFilesKept, |_| kept.clone())
            }
            Message::ShowDescribeDeclined => {
                let reasons = [
                    fl!("batch-ai-fail-blank"),
                    fl!("batch-ai-fail-sexual"),
                    fl!("batch-ai-fail-refused"),
                    fl!("batch-ai-fail-blocked"),
                ];
                self.finish_demo_job(Message::ShowDescribeDeclined, |i| {
                    batch::ItemResult::failed(reasons[i % reasons.len()].clone())
                })
            }
            Message::ShowSubtitleStage(stage) => {
                let files: Vec<FileId> = self.directory.as_ref().map_or_else(Vec::new, |dir| {
                    dir.all_files()
                        .filter(|f| self.batch.is_checked(f.id()))
                        .map(|f| f.id())
                        .collect()
                });
                if !self.batch.start(files) {
                    // The clip lengths are still being read: try again shortly.
                    return Task::future(async move {
                        tokio::time::sleep(std::time::Duration::from_millis(300)).await;
                        Message::ShowSubtitleStage(stage)
                    });
                }
                if self.batch.begin_next().is_some() {
                    if let Some(progress) = self.batch.item_progress() {
                        batch::generate_subtitles::show_stage(&progress, &stage);
                    }
                }
                Task::none()
            }
            Message::ShowWaitingRuns => {
                if self.batch.is_running() {
                    self.show_waiting_runs();
                    return Task::none();
                }
                // The job has not started yet (the clip lengths are still being read).
                Task::future(async {
                    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
                    Message::ShowWaitingRuns
                })
            }
            Message::ShowHeldPress => {
                if self.batch.is_running() {
                    return self.update(Message::OpenFolderPicker);
                }
                // The job has not started yet (the clip lengths are still being read).
                Task::future(async {
                    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
                    Message::ShowHeldPress
                })
            }
            Message::ShowConfirmingDescribeUnnamed => {
                let asked = self.unnamed_marker_guids().len();
                self.markers.set_describe_all_asked(Some(asked));
                Task::none()
            }
            Message::ShowDescribingUnnamed => {
                let guids = self.unnamed_marker_guids();
                self.markers.queue_describing(guids);
                // As `send_waiting_markers` starts them, but nothing is sent.
                while self
                    .markers
                    .start_next_waiting(self.markers.in_flight(), |_| true)
                    .is_some()
                {}
                Task::none()
            }
            Message::MarkerDescribed {
                file,
                guid,
                request,
                outcome,
            } => self.marker_described(file, guid, request, outcome),
            Message::MarkerRequestReleased { guid, request } => {
                self.marker_request_released(guid, request)
            }
            Message::JournalWritten(id, outcome) => {
                self.journal_written(id, outcome);
                Task::none()
            }
            Message::SpinnerTick => {
                self.spinner_frame = self.spinner_frame.wrapping_add(1);
                Task::none()
            }
            Message::DragOut(msg) => self.handle_drag_out(msg),
            // Intercepted by the app, which owns the window; no-op here.
            Message::StartDragOut(_) => Task::none(),
            Message::DragOutFinished => self.drag_out_finished(),
            Message::ModifiersChanged(modifiers) => {
                self.modifiers = modifiers;
                Task::none()
            }
            Message::Folder(folder_msg) => self.handle_folder_message(folder_msg),
            Message::FileMenu(msg) => self.handle_file_menu(msg),
            Message::FileAction(action) => self.file_action_on_open_file(action),
            Message::RunFileAction(id, action) => self.run_file_action(id, action),
            Message::MediaViewer(msg) => match msg {
                media_viewer::Message::Unloaded => self.on_media_unloaded(),
                media_viewer::Message::ToggleFullscreen => {
                    self.set_fullscreen(!self.media_fullscreen)
                }
                media_viewer::Message::SegmentStartMarked(secs) => self.set_segment_start(secs),
                media_viewer::Message::SegmentEndMarked(secs) => self.set_segment_end(secs),
                media_viewer::Message::ScreenshotTaken(position_ms, jpeg) => {
                    Task::done(Message::ScreenshotTaken(position_ms, jpeg))
                }
                // Straight to the markers in this update, not re-sent with `Task::done`: a
                // view built in between would hand the name field its old text, and fast
                // typing lost letters.
                media_viewer::Message::Video(media_viewer_video::Message::SideSearch(msg)) => {
                    self.handle_side_search(msg)
                }
                media_viewer::Message::Video(media_viewer_video::Message::Markers(msg)) => {
                    let position_ms = self.media_viewer.video_position_ms().unwrap_or(0);
                    self.handle_marker(msg, position_ms)
                }
                media_viewer::Message::Video(media_viewer_video::Message::Controls(
                    video_controls::Message::Rotate(quarter_turns),
                )) => self.rotate_video(quarter_turns),
                other => {
                    let task = self.media_viewer.update(other).map(Message::MediaViewer);
                    self.grow_held_marker();
                    Task::batch([task, self.follow_marker_list(false)])
                }
            },
            // Fullscreen, or the comment box on the whole panel, hides the tag panel: Delete,
            // Enter, Shift+Space and the arrows must not act on a selection the editor cannot see
            // (#587, #600).
            Message::RemoveTag
            | Message::SaveSelectedTag
            | Message::TagPanel(
                tag_panel::Message::SelectLeft
                | tag_panel::Message::SelectRight
                | tag_panel::Message::SelectUp
                | tag_panel::Message::SelectDown
                | tag_panel::Message::ToggleSelectedTag,
            ) if self.tag_panel_hidden() => Task::none(),
            Message::TagPanel(msg) => self.handle_tag_panel(msg),
            Message::FileNamePanel(msg) => self.handle_file_name_panel(msg),
            Message::SyncPanel(msg) => self.handle_sync_panel(msg),
            Message::LeftSplitterDragged(x) => {
                self.left_width = x;
                let folder_start = self.left_width + SPLITTER_HIT;
                let folder_end = folder_start + self.folder_width;
                let new_folder_width = folder_end - x - SPLITTER_HIT;
                self.folder_width =
                    new_folder_width.clamp(FILE_LIST_MIN_WIDTH, FILE_LIST_MAX_WIDTH);
                self.app_db
                    .set_panel_widths(self.left_width, self.folder_width);
                Task::none()
            }
            Message::RightSplitterDragged(x) => {
                let new_folder_width = x - self.left_width - SPLITTER_HIT;
                self.folder_width =
                    new_folder_width.clamp(FILE_LIST_MIN_WIDTH, FILE_LIST_MAX_WIDTH);
                self.app_db
                    .set_panel_widths(self.left_width, self.folder_width);
                Task::none()
            }
            // Fullscreen, or the comment box on the whole panel, hides the tag search: a letter
            // typed there must not go to it (#585, #600).
            Message::FocusSearchBarAndKey(_) if self.tag_panel_hidden() => Task::none(),
            Message::FocusSearchBarAndKey(key) => self.focus_search_bar_and_key(key),
            Message::Noop => Task::none(),
            Message::RunOnOpenClip(action) => self.run_on_open_clip(action),
            Message::SuggestTagsOnOpenClip => self.suggest_tags_on_open_clip(),
            Message::ScrollFolderListToSelected => self.scroll_folder_list_to_selected(),
            Message::FolderListScrollAdjusted(y) => {
                self.folder_scroll_y = Some(y);
                Task::none()
            }
            Message::ScrollTagListToSelection => self.scroll_tag_list_to_selection(),
            Message::TagListScrollAdjusted(scroll_y) => {
                self.tag_list_scroll_y = Some(scroll_y);
                Task::none()
            }
            Message::RemoveTag => self.handle_tag_panel(tag_panel::Message::DeleteSelectedTag),
            Message::SaveSelectedTag => {
                if let Some(id) = self.visible_selected_tag() {
                    self.handle_tag_panel(tag_panel::Message::SaveTag(id))
                } else {
                    Task::none()
                }
            }
            Message::CopyTags => self.copy_tags(),
            Message::PasteTags => self.paste_tags(),
            Message::PasteTagsWhileTyping => Self::if_tag_search_has_the_keys(Message::PasteTags),
            Message::ToggleSelectedTagWhileTyping => Self::if_tag_search_has_the_keys(
                Message::TagPanel(tag_panel::Message::ToggleSelectedTag),
            ),
            // The comment box has the keys while it is focused: its text is not the app's to undo.
            Message::Undo
            | Message::Redo
            | Message::UndoUnlessTyping
            | Message::RedoUnlessTyping
                if self.file_workspace.comment_focused()
                    || (self.notes_focused && self.batch.is_active()) =>
            {
                Task::none()
            }
            // Until the save of the clip just left has run (it may wait for its video to close),
            // the move to this clip is not a step yet: the top step is still that clip's, and
            // undoing it now would act on the clip open since. Nothing happens until then.
            Message::Undo
            | Message::Redo
            | Message::UndoUnlessTyping
            | Message::RedoUnlessTyping
                if !self.navigation_targets.is_empty() =>
            {
                Task::none()
            }
            // A one-line field being typed in keeps the keys too: iced's text field leaves
            // Ctrl+Z and Ctrl+Y alone, and undoing a step now would drop a file name or time being
            // typed, or edit the clip under a batch field (#488, #499). A field that is open but
            // not focused does not hold them, so the focus decides (as for Shift+Space).
            Message::Undo | Message::Redo if self.may_be_typing_in_a_line() => {
                let then = if matches!(message, Message::Undo) {
                    Message::UndoUnlessTyping
                } else {
                    Message::RedoUnlessTyping
                };
                crate::widgets::focus_ring::focused_among(LINE_FIELDS)
                    .map(move |field| keep_or_send(field, then.clone()))
            }
            // What was typed or named is a step first, so it is the one undone.
            Message::Undo | Message::UndoUnlessTyping => {
                self.close_marker_row();
                self.end_comment_session();
                if self.history.can_undo() {
                    self.perform_undo()
                } else {
                    Task::none()
                }
            }
            Message::Redo | Message::RedoUnlessTyping => {
                self.close_marker_row();
                self.end_comment_session();
                if self.history.can_redo() {
                    self.perform_redo()
                } else {
                    Task::none()
                }
            }
            Message::RotateVideo(quarter_turns) => self.rotate_video(quarter_turns),
            Message::RotateVideoWhileTyping(quarter_turns) => {
                self.unless_writing(Message::RotateVideo(quarter_turns))
            }
            Message::StepFrame(step) => {
                Task::done(Message::MediaViewer(media_viewer::Message::Video(
                    media_viewer_video::Message::Controls(video_controls::Message::StepFrame(step)),
                )))
            }
            Message::StepFrameWhileTyping(step) => self.unless_writing(Message::StepFrame(step)),
            Message::GoToStart => {
                // Only a video shown has a start to go to: a clip hidden behind another file's
                // placeholder is not touched.
                if !self.media_viewer.is_previewable() {
                    return Task::none();
                }
                Task::done(Message::MediaViewer(media_viewer::Message::Video(
                    media_viewer_video::Message::GoToStart,
                )))
            }
            Message::GoToStartWhileTyping => {
                // Only the note's promise takes Home from a search field; a name being typed
                // keeps it. A rename open on another row does not hold the key: ask whether
                // its field is the one that has it.
                if !self.media_viewer.resume_note_shown() {
                    return Task::none();
                }
                if self.inline_rename.is_none() {
                    return self.unless_writing(Message::GoToStart);
                }
                iced::widget::operation::is_focused(iced::widget::Id::from(
                    folder::FOLDER_RENAME_INPUT_ID,
                ))
                .map(|renaming| {
                    if renaming {
                        Message::Noop
                    } else {
                        Message::GoToStartUnlessWriting
                    }
                })
            }
            Message::GoToStartUnlessWriting => self.unless_writing(Message::GoToStart),
            Message::ToggleSelectedTagUnlessRenaming => self.toggle_selected_tag(),
            Message::ToggleMediaFullscreen => self.set_fullscreen(!self.media_fullscreen),
            Message::RestoreListScrolls { markers_y, cues_y } => {
                // Only a list on screen reports back; armed otherwise it would fire much later.
                if self.media_viewer.marker_list_shown() {
                    self.markers.restored(markers_y);
                }
                Task::batch([
                    marker_actions::scroll_marker_list_to(markers_y),
                    self.media_viewer
                        .update(media_viewer::Message::Video(
                            media_viewer_video::Message::RestoreCueScroll(cues_y),
                        ))
                        .map(Message::MediaViewer),
                ])
            }
            Message::SetSegmentStart | Message::SetSegmentEnd if self.inline_rename.is_some() => {
                Task::none()
            }
            Message::SetSegmentStart => Task::done(Message::MediaViewer(
                media_viewer::Message::Video(media_viewer_video::Message::CaptureSegmentStart),
            )),
            Message::SetSegmentEnd => Task::done(Message::MediaViewer(
                media_viewer::Message::Video(media_viewer_video::Message::CaptureSegmentEnd),
            )),
            Message::CheckCommentFocus => {
                // Asked only while the box is on screen: about a missing widget, no answer comes.
                if self.batch.is_active() || self.file_workspace.file().is_none() {
                    self.end_comment_session();
                    self.file_workspace.set_comment_focused(false);
                    // The notes editor of the batch panel, when it is on screen; until it
                    // answers, it has not got the keys.
                    self.notes_focused = false;
                    if !self.batch.is_active() {
                        return Task::none();
                    }
                    return iced::widget::operation::is_focused(iced::widget::Id::new(
                        batch::describe_ai::NOTES_EDITOR_ID,
                    ))
                    .map(Message::NotesFocused);
                }
                iced::widget::operation::is_focused(iced::widget::Id::new(
                    crate::features::file_workspace::view::COMMENT_EDITOR_ID,
                ))
                .map(Message::CommentFocused)
            }
            Message::CommentFocused(focused) => {
                if !focused {
                    self.end_comment_session();
                }
                self.file_workspace.set_comment_focused(focused);
                Task::none()
            }
            Message::NotesFocused(focused) => {
                self.notes_focused = focused;
                Task::none()
            }
            Message::SaveAiNotes(edit) => {
                // A later edit has its own wait; this one is out of date.
                if edit == self.ai_notes_edits {
                    self.flush_ai_notes()
                } else {
                    Task::none()
                }
            }
            Message::CommentAction(action) => {
                // Anything done in the box (a click, typing) means it has the keys.
                self.file_workspace.set_comment_focused(true);
                let typed = matches!(action, iced::widget::text_editor::Action::Edit(_));
                if typed && self.comment_session.is_none() {
                    self.comment_session = self.file_workspace.get_snapshot().map(|(_, s)| s);
                }
                let saved = self.file_workspace.apply_comment_action(action);
                let notice = if saved {
                    Task::none()
                } else {
                    self.tags_not_saved()
                };
                // The box grows with its text inside a scrollable: typing on the last line
                // keeps that line in view.
                if typed && self.file_workspace.comment_cursor_on_last_line() {
                    Task::batch([
                        iced::widget::operation::snap_to_end(iced::widget::Id::new(
                            crate::features::file_workspace::view::COMMENT_SCROLLABLE_ID,
                        )),
                        notice,
                    ])
                } else {
                    notice
                }
            }
            Message::CommentLayout(layout) => {
                self.file_workspace.update_comment_layout(layout);
                Task::none()
            }
            // Save the frame next to the video, like VLC's snapshot, and forget it.
            Message::ScreenshotTaken(position_ms, jpeg) => {
                let Some(file_path) = self.open_clip_path() else {
                    return Task::none();
                };
                // Said either way: a frame that could not be written is not "saved" (#424).
                match frename_core::FileTagger::save_screenshot(&file_path, position_ms, &jpeg) {
                    Ok(()) => Self::notice(&fl!("folder-frame-saved")),
                    // The player had no frame to give (#430).
                    Err(e) if e.kind() == std::io::ErrorKind::InvalidData => {
                        Self::notice(&fl!("folder-frame-not-taken"))
                    }
                    Err(_) => Self::notice(&fl!("folder-frame-not-saved")),
                }
            }
            Message::CopyTimecode | Message::PasteTimecode
                if !self.media_viewer.is_previewable() =>
            {
                Task::none()
            }
            Message::CopyTimecode => {
                self.video_controls_message(video_controls::Message::CopyTimecode)
            }
            Message::PasteTimecode => {
                self.video_controls_message(video_controls::Message::PasteTimecode)
            }
            Message::EscapePressed => {
                if self.media_viewer.cancel_time_edit() {
                    return Task::none();
                }
                if self.file_menu.is_open() {
                    return self.handle_file_menu(file_menu::Message::Close);
                }
                // A menu on screen closes first, and nothing else happens (#592). One left open
                // but hidden (fullscreen, a folder loading, a pane too wide to fold) keeps out
                // of the way.
                let filter_menu_shown =
                    self.directory.is_some() && !self.media_fullscreen && !self.loading;
                if self.filter_menu_open && filter_menu_shown {
                    return self.handle_folder_message(folder::Message::CloseFilterMenu);
                }
                // Fullscreen, the whole window is the pane: nothing folds into More.
                let pane_width = if self.media_fullscreen {
                    f32::INFINITY
                } else {
                    self.left_width()
                };
                if self.media_viewer.more_shown(pane_width) {
                    return self
                        .media_viewer
                        .update(media_viewer::Message::Video(
                            media_viewer_video::Message::CloseMore,
                        ))
                        .map(Message::MediaViewer);
                }
                if self.markers.describe_all_asked().is_some() {
                    self.markers.set_describe_all_asked(None);
                    return Task::none();
                }
                if self.markers.is_editing() {
                    self.close_marker_row();
                    return Task::none();
                }
                if self.inline_rename.take().is_some() {
                    return Task::none();
                }
                if let Some(task) = self.escape_side_search() {
                    return task;
                }
                if self.media_fullscreen {
                    return self.set_fullscreen(false);
                }
                if self.batch.is_active() {
                    // A running job goes on behind the closed panel (#249).
                    self.select_anchor = None;
                    return self.handle_batch(batch::Message::SetActive(false));
                }
                // Both search bars label their clear button "Esc", so clear both.
                let clear_files = self.set_file_name_filter(String::new());
                Task::batch([
                    self.handle_tag_panel(tag_panel::Message::SetFilter(String::new())),
                    clear_files,
                ])
            }
            Message::OpenFolderPicker => Task::perform(
                async {
                    rfd::AsyncFileDialog::new()
                        .pick_folder()
                        .await
                        .map(|f| f.path().to_path_buf())
                },
                |opt| opt.map_or(Message::Noop, Message::OpenPath),
            ),
            Message::OpenFilePicker => Task::perform(
                async {
                    rfd::AsyncFileDialog::new()
                        .pick_file()
                        .await
                        .map(|f| f.path().to_path_buf())
                },
                |opt| opt.map_or(Message::Noop, Message::OpenPath),
            ),
        }
    }

    /// Demo: start the batch job on the checked files and end it at once, the `i`-th file
    /// with `result(i)`; nothing is sent. While the clip lengths are still being read, `retry`
    /// comes back shortly.
    fn finish_demo_job(
        &mut self,
        retry: Message,
        result: impl Fn(usize) -> batch::ItemResult,
    ) -> Task<Message> {
        let files: Vec<FileId> = self.directory.as_ref().map_or_else(Vec::new, |dir| {
            dir.all_files()
                .filter(|f| self.batch.is_checked(f.id()))
                .map(|f| f.id())
                .collect()
        });
        if !self.batch.start(files) {
            return Task::future(async move {
                tokio::time::sleep(std::time::Duration::from_millis(300)).await;
                retry
            });
        }
        let mut i = 0;
        while let Some((id, _, _)) = self.batch.begin_next() {
            self.batch.finish(id, &result(i));
            i += 1;
        }
        Task::none()
    }

    /// Emulate the key into the filter and focus the search bar (Iced cannot replay the event to the widget).
    fn focus_search_bar_and_key(&mut self, key: GlobalSearchKey) -> Task<Message> {
        let current = self.file_workspace.tag_list().filter_query().to_string();
        let new_value = match key {
            GlobalSearchKey::Char(c) => format!("{}{}", current, c),
            GlobalSearchKey::Backspace | GlobalSearchKey::Delete => {
                let mut s = current;
                s.pop();
                s
            }
        };
        self.file_workspace.set_tag_filter(new_value);
        self.end_comment_session();
        self.file_workspace.set_comment_focused(false);
        operation::focus(iced::widget::Id::from(SEARCH_BAR_INPUT_ID)).map(|_: ()| Message::Noop)
    }

    fn set_segment_start(&mut self, secs: f32) -> Task<Message> {
        if self.file_workspace.file().is_none() {
            return Task::none();
        }
        self.end_comment_session();
        let old_secs = self.file_workspace.segment_start_secs();
        // Marking the same frame again changes nothing: no undo step, Redo stays (#381).
        if old_secs == Some(secs) {
            return Task::none();
        }
        self.file_workspace.set_segment_start_secs(Some(secs));
        self.history.push(Box::new(SetSegmentStartCommand {
            old_secs,
            new_secs: Some(secs),
        }));
        Task::none()
    }

    fn set_segment_end(&mut self, secs: f32) -> Task<Message> {
        if self.file_workspace.file().is_none() {
            return Task::none();
        }
        self.end_comment_session();
        let old_secs = self.file_workspace.segment_end_secs();
        // Marking the same frame again changes nothing: no undo step, Redo stays (#381).
        if old_secs == Some(secs) {
            return Task::none();
        }
        self.file_workspace.set_segment_end_secs(Some(secs));
        self.history.push(Box::new(SetSegmentEndCommand {
            old_secs,
            new_secs: Some(secs),
        }));
        Task::none()
    }

    /// Set the open clip's in and out points to the ones its AI description suggests, as one
    /// undo step. Like `[` and `]`, nothing happens while the clip's name is being edited.
    fn apply_suggested_in_out(&mut self) -> Task<Message> {
        if self.inline_rename.is_some() {
            return Task::none();
        }
        self.end_comment_session();
        let Some(new) = file_name_panel::suggested_in_out(self.file_workspace.tag_list()) else {
            return Task::none();
        };
        let old = Segment {
            start: self.file_workspace.segment_start_secs(),
            end: self.file_workspace.segment_end_secs(),
        };
        self.file_workspace.set_segment_start_secs(new.start);
        self.file_workspace.set_segment_end_secs(new.end);
        self.history.push(Box::new(SetSegmentCommand { old, new }));
        Task::none()
    }

    /// Add the tags the open clip's AI description suggests, by name, as adding them by hand
    /// would: one undo step, whether one tag or all. Only the folder's tags the clip does not
    /// have yet; like `[` and `]`, nothing happens while the clip's name is being edited.
    fn add_suggested_tags(&mut self, names: &[String]) -> Task<Message> {
        if self.inline_rename.is_some() {
            return Task::none();
        }
        self.end_comment_session();
        let tag_list = self.file_workspace.tag_list();
        let ids: Vec<frename_core::TagId> = names
            .iter()
            .filter_map(|name| file_name_panel::suggested_tag_to_add(tag_list, name))
            .collect();
        for id in &ids {
            self.file_workspace.toggle_tag_by_id(*id);
        }
        match ids.as_slice() {
            [] => {}
            [id] => self.history.push(Box::new(ToggleTagCommand::new(
                self.file_workspace.tag_list(),
                *id,
                false,
            ))),
            _ => self
                .history
                .push(Box::new(CheckTagsCommand { tag_ids: ids })),
        }
        Task::none()
    }

    fn copy_tags(&mut self) -> Task<Message> {
        let Some((_, snapshot)) = self.file_workspace.get_snapshot() else {
            return Task::none();
        };
        self.copied_tags = Some(snapshot.tags().to_vec());
        // The name the clip has, or gets when it is saved: its own spelling while it says the
        // same (#647).
        if let Err(e) = self.set_clipboard_text(snapshot.file_name_to_save()) {
            log::warn!("could not copy the file name to the clipboard: {e}");
        }
        Task::none()
    }

    fn paste_tags(&mut self) -> Task<Message> {
        let Some(names) = self.copied_tags.clone() else {
            return Task::none();
        };
        self.end_comment_session();
        let Some((_, snapshot_before)) = self.file_workspace.get_snapshot() else {
            return Task::none();
        };
        // The clip already has exactly these tags: nothing to paste, no undo step, Redo stays
        // (#381). The search filter is still cleared, as below: Ctrl+V reaches the search bar too.
        if snapshot_before.tags() == names.as_slice() {
            self.file_workspace.set_tag_filter(String::new());
            self.clamp_selection_to_filtered();
            return Task::none();
        }
        let mut snapshot_after = FileSnapshot::new(
            names,
            snapshot_before.name_without_extension(),
            snapshot_before.extension(),
            snapshot_before.initial_file_name(),
        );
        // Pasting changes the tags only; the comment and in/out points are not in the name any
        // more and must be carried over, or they would show as wiped until the next save (#83).
        snapshot_after.take_comment_and_points(&snapshot_before);
        self.file_workspace
            .reinitialize_tags_from_snapshot(snapshot_after.clone());
        self.file_workspace.set_tag_filter(String::new());
        self.clamp_selection_to_filtered();
        self.history.push(Box::new(PasteTagsCommand {
            snapshot_before,
            snapshot_after,
        }));
        Task::none()
    }

    fn load_last_session(&self) -> Task<Message> {
        let store = LoggingAppStateStore::new(self.app_db.clone());
        let Some(session) = store.get_last_session() else {
            return Task::none();
        };
        Task::done(Message::ScanFolder(session))
    }

    fn open_path(&mut self, path: PathBuf) -> Task<Message> {
        let Some(pair) = FolderAndFile::from_path(&path) else {
            log::warn!("Path does not exist, not opening: {}", path.display());
            return Task::none();
        };
        match pair.file() {
            Some(file_path) => self.open_file(file_path.to_path_buf()),
            None => Task::done(Message::ScanFolder(pair)),
        }
    }

    fn open_file(&mut self, path: PathBuf) -> Task<Message> {
        // While another folder opens, the listing is the folder being left: opening the path
        // there would be replaced when the scan lands, its edits unsaved (#507). Scan its folder.
        let listed = if self.opening_folder() {
            None
        } else {
            self.directory.as_mut().and_then(|dir| dir.open_path(&path))
        };
        let Some(file) = listed else {
            // Capture the open file's pending edits before resetting file_workspace (issue #21).
            // The reset itself stays immediate and unconditional, as before: a reopen of the
            // very same path (`Directory::open_path` returns `None` for the already-selected
            // file too, which is what routes that case here — see
            // `a_white_ai_range_read_from_the_file_takes_a_new_color_and_keeps_it`, which reopens
            // the open file to pick up markers written externally) relies on file_workspace going
            // through `None` so the next `FileOpened` sees `same_file = false` and reloads. Do not
            // clear `pending_file_updates` here: an earlier deferred save (still waiting for the
            // same unload) must not be dropped by this one.
            let pending = self.file_workspace.get_snapshot();
            self.file_workspace.set_file(None);
            self.reread_path = Some(path.clone());
            let pair = FolderAndFile::new(path.parent().unwrap_or(&path), Some(path.clone()));
            return self.save_then_scan(pending, pair);
        };
        // Leaving the open clip is one undo step with the selection change, like a click (#357).
        self.pending_to_file_id = Some(file.id());
        Task::done(Message::FileOpened(file))
    }

    /// Save the open file's pending edits before scanning a new folder, so tags, comment and
    /// in/out set on the last clip of the previous folder are not lost when the user never
    /// switched files first (opening a different folder, `frename <folder>`, dropping a folder,
    /// "Open with", …). Mirrors the snapshot capture in `apply_file_opened`.
    fn begin_scan_folder(&mut self, pair: FolderAndFile) -> Task<Message> {
        let pending = self.file_workspace.get_snapshot();
        self.save_then_scan(pending, pair)
    }

    /// Apply an already-captured snapshot (deferred past a needed unload, same as a file
    /// switch) and only then scan the new folder, so the save resolves the old file's id
    /// against the still-current directory instead of racing the scan that replaces it.
    fn save_then_scan(
        &mut self,
        pending: Option<(FileId, FileSnapshot)>,
        pair: FolderAndFile,
    ) -> Task<Message> {
        // An earlier save may still wait for the video: this one goes after it.
        self.pending_file_updates.extend(pending);
        if self.pending_file_updates.is_empty() {
            return self.scan_folder(pair);
        }
        if self.media_viewer.needs_unload_before_rename() {
            self.pending_scan = Some(pair);
            Task::done(Message::MediaViewer(media_viewer::Message::Unload))
        } else {
            // Nor may a folder asked for before this one open after it.
            self.pending_scan = None;
            let saved = self.apply_pending_file_updates();
            Task::batch([saved, self.scan_folder(pair)])
        }
    }

    fn scan_folder(&mut self, pair: FolderAndFile) -> Task<Message> {
        self.batch.update(batch::Message::StopWaiting);
        self.inline_rename = None;
        self.markers.reset();
        // File ids are renewed by the scan, so markers kept for them cannot be matched again.
        self.unsaved_markers.clear();
        self.markers_in_video.clear();
        self.clear_from_video.clear();
        // Batches for the folder being left must not land in the next one.
        self.comment_load_generation += 1;
        let folder = pair.folder().to_path_buf();
        let target_file = pair.file().map(|p| p.to_path_buf());
        let store = LoggingAppStateStore::new(self.app_db.clone());
        self.loading = true;
        self.scanning = Some(folder.clone());
        self.file_workspace.set_file(None);
        // Any deferred save must already be applied by now: `save_then_scan` only reaches this
        // call after applying (or, past a needed unload, queuing it for `on_media_unloaded` to
        // apply before this same call runs). This clear is just belt-and-braces against a stale
        // entry from a directory this scan is about to replace.
        self.pending_file_updates.clear();
        self.navigation_targets.clear();
        // The scan reads every row from disk again (#611).
        self.unsaved_after_undo.clear();
        self.points_not_written.clear();

        Task::future(async move {
            match Directory::open(&folder, store).await {
                Ok(dir) => Message::FolderLoaded {
                    directory: dir,
                    target_file,
                },
                Err(_) => Message::FolderLoadFailed(folder),
            }
        })
    }

    fn folder_load_failed(&mut self, folder: &Path) -> Task<Message> {
        // A failed scan of a folder left since says nothing about the one now loading (#481).
        if self
            .scanning
            .as_deref()
            .is_some_and(|asked| asked != folder)
        {
            return Task::none();
        }
        self.loading = false;
        Task::none()
    }

    fn folder_loaded(
        &mut self,
        mut directory: Directory,
        target_file: Option<PathBuf>,
    ) -> Task<Message> {
        if self
            .scanning
            .as_deref()
            .is_some_and(|asked| asked != directory.path())
        {
            log::info!(
                "dropping the scan of {}: another folder was opened since",
                directory.path().display()
            );
            return Task::none();
        }
        self.loading = false;
        directory.persist_session();
        // A list left open (on the empty screen, where nothing shows it) must not pop up over
        // the folder that just opened.
        let _ = self.recent_folders.update(recent_folders::Message::Close);
        // The list filters are user settings, not properties of the folder: carry them over.
        if let Some(previous) = self.directory.as_ref() {
            directory.set_untagged_only(previous.untagged_only());
            directory.set_subtitled_only(previous.subtitled_only());
            directory.set_commented_only(previous.commented_only());
            directory.set_marked_only(previous.marked_only());
        }
        // Notes typed in the folder being left are written before the next one is shown.
        let notes_not_saved = self.flush_ai_notes();
        let same_folder = self
            .directory
            .as_ref()
            .is_some_and(|previous| previous.path() == directory.path());
        self.directory = Some(directory); // replace previous directory only on success
        self.batch.reset_files();
        self.forget_solo();
        let folder = self
            .directory
            .as_ref()
            .expect("just set")
            .path()
            .to_path_buf();
        // The notes for the AI belong to the folder, like its tags (#310).
        // A reload of the same folder keeps what the editor holds.
        if !same_folder {
            self.batch
                .set_ai_notes(&FolderTagStore::get_ai_notes(&folder));
        }
        // Tags belong to the folder, so the workspace starts over on a new one. The history goes
        // with them: undoing "create tag" from the previous folder would delete it from this one.
        self.file_workspace = FileWorkspace::new(FolderTagStore::for_folder(&folder));
        self.history = WorkspaceHistory::new(HISTORY_DEPTH);
        let load_comments_task = self.load_next_comment_batch(true);
        let dir = self.directory.as_mut().expect("just set");
        // A specific file (a dropped file, "Open with", the last session) always wins when it is
        // still there; opening the folder itself, or a specific file that is gone since (a
        // rename, most likely), returns to the file this folder last had open (#98), by name and
        // then by name without tags, falling back to the first one listed.
        let selected = match target_file.as_deref().and_then(|p| dir.open_path(p)) {
            Some(file) => Some(file),
            None => {
                let last_viewed = target_file
                    .as_deref()
                    .and_then(|p| p.file_name())
                    .and_then(|n| n.to_str())
                    .map(str::to_string)
                    .unwrap_or_else(|| FolderTagStore::get_last_viewed(&folder));
                dir.open_last_viewed(&last_viewed)
                    .or_else(|| dir.select_index(0))
            }
        };
        if let Some(file) = selected {
            Task::batch([
                Task::done(Message::FileOpened(file)),
                Task::done(Message::ScrollFolderListToSelected),
                load_comments_task,
                notes_not_saved,
            ])
        } else {
            self.file_workspace.set_file(None);
            self.pending_file_updates.clear();
            self.navigation_targets.clear();
            Task::batch([load_comments_task, notes_not_saved])
        }
    }

    /// Load the next batch of comments the folder scan deferred, on a blocking thread. `start`
    /// begins a new run for a newly opened folder, which drops any batch still in flight.
    fn load_next_comment_batch(&mut self, start: bool) -> Task<Message> {
        /// Files per batch: each costs about 20 ms cold, so a batch fills in the list about
        /// twice a second, and writes the folder's file list once.
        const BATCH: usize = 32;
        if start {
            self.comment_load_generation += 1;
        }
        let Some(dir) = self.directory.as_ref() else {
            return Task::none();
        };
        let batch: Vec<(FileId, PathBuf, FileSnapshot)> = dir
            .files_loading_comments()
            .into_iter()
            .take(BATCH)
            .collect();
        if batch.is_empty() {
            return Task::none();
        }
        let generation = self.comment_load_generation;
        Task::future(async move {
            let results = tokio::task::spawn_blocking(move || {
                let items: Vec<(PathBuf, FileSnapshot)> = batch
                    .iter()
                    .map(|(_, path, snapshot)| (path.clone(), snapshot.clone()))
                    .collect();
                let resolved = frename_core::FileTagger::load_comments(&items);
                batch
                    .into_iter()
                    .zip(resolved)
                    .map(|((id, path, _), snapshot)| (id, path, snapshot))
                    .collect()
            })
            .await
            .unwrap_or_else(|e| {
                log::error!("background comment load failed: {e}");
                Vec::new()
            });
            Message::CommentBatchLoaded {
                generation,
                results,
            }
        })
    }

    /// Take a background batch into the list, then start the next one.
    fn comment_batch_loaded(
        &mut self,
        generation: u64,
        results: Vec<(FileId, PathBuf, FileSnapshot)>,
    ) -> Task<Message> {
        if generation != self.comment_load_generation || results.is_empty() {
            return Task::none();
        }
        let Some(dir) = self.directory.as_mut() else {
            return Task::none();
        };
        for (id, path, snapshot) in &results {
            dir.apply_loaded_comment(*id, path, snapshot);
        }
        // A batch job may be writing the next files; loading goes on once it ends.
        if self.batch.is_running() {
            return Task::none();
        }
        self.load_next_comment_batch(false)
    }

    /// The file with its comment loaded, so a file opens with its comment and in/out already
    /// there instead of having them pop up after it was shown.
    fn with_comment_loaded(&mut self, file: frename_core::File) -> frename_core::File {
        if !file.snapshot().comment_loading() {
            return file;
        }
        let resolved = frename_core::FileTagger::load_comment(file.file_path(), file.snapshot());
        let Some(dir) = self.directory.as_mut() else {
            return file;
        };
        dir.apply_loaded_comment(file.id(), file.file_path(), &resolved);
        dir.file_by_id(file.id()).cloned().unwrap_or(file)
    }

    /// The file as its edits left it. A save waiting for the video to unload has not reached the
    /// directory yet, so a clip opened again in the meantime would show what it held before the
    /// edit (a cleared comment coming back), and leaving it again would save that over the edit.
    fn with_pending_edits(&self, file: &frename_core::File) -> frename_core::File {
        let mut file = file.clone();
        if let Some((_, edited)) = self
            .pending_file_updates
            .iter()
            .rev()
            .find(|(id, _)| *id == file.id())
        {
            file.set_file_snapshot(edited);
        }
        file
    }

    /// The markers of the newest edit of `id` waiting for its save, if it carries any.
    fn pending_markers(&self, id: FileId) -> Option<Vec<Marker>> {
        self.pending_file_updates
            .iter()
            .rev()
            .find(|(pending, _)| *pending == id)
            .and_then(|(_, edited)| edited.markers())
            .map(<[Marker]>::to_vec)
    }

    fn apply_file_opened(&mut self, file: frename_core::File) -> Task<Message> {
        let same_file = self
            .file_workspace
            .file()
            .is_some_and(|f| f.id() == file.id());
        let reset = if same_file || self.busy_clip() == Some(file.id()) {
            Task::none()
        } else {
            self.reset_side_search()
        };
        Task::batch([reset, self.open_file_now(file)])
    }

    /// The part of [`Self::apply_file_opened`] that follows the side search's reset.
    fn open_file_now(&mut self, file: frename_core::File) -> Task<Message> {
        // The click that selected it came before the job reached it: the job is writing it now.
        if self.busy_clip() == Some(file.id()) {
            self.pending_to_file_id = None;
            return Task::none();
        }
        // A save that waited for the clip's video may have run since the message was sent: the
        // clip's row is the one to open, not the copy sent (#771).
        let row = self.directory.as_ref();
        let row = row.and_then(|d| d.file_by_id(file.id())).cloned();
        let file = row.unwrap_or(file);
        // The typing in the comment box belongs to the file it was typed in.
        self.end_comment_session();
        let file = self.with_comment_loaded(file);
        // Opening another file closes the in-place rename editor, like leaving the row.
        if self
            .inline_rename
            .as_ref()
            .is_some_and(|r| r.id != file.id())
        {
            self.inline_rename = None;
        }
        // Detect same-file "refresh" (e.g. undo of a tag toggle on the current file, or an
        // in-place rename, whose path changed). In that case, skip media reload and fullscreen
        // reset — only persist state.
        let same_file = self
            .file_workspace
            .file()
            .is_some_and(|f| f.id() == file.id());
        if !same_file {
            self.media_fullscreen = false;
            self.close_marker_row();
            self.markers.reset();
        }
        let snapshot = self.file_workspace.get_snapshot();
        let navigated_to = self.pending_to_file_id.take();
        if let (Some((left, _)), Some(to)) = (snapshot.as_ref(), navigated_to) {
            let saves_before = self
                .pending_file_updates
                .iter()
                .filter(|(id, _)| id == left)
                .count();
            self.navigation_targets.push(WaitingMove {
                left: *left,
                to,
                mark: self.history.mark(),
                saves_before,
            });
        }
        // A same-file refresh (undo, in-place rename) brings its own, newer state.
        let opened = if same_file {
            file.clone()
        } else {
            self.with_pending_edits(&file)
        };
        let reread = self
            .reread_path
            .take()
            .is_some_and(|path| path == file.file_path());
        let pending_markers = if same_file || reread {
            None
        } else {
            self.pending_markers(file.id())
        };
        self.file_workspace.set_file(Some(opened));
        // The pending snapshot's comment has its marker lines taken out, so the markers it
        // carries are the ones to show, not those read from the comment (or the video).
        if let Some(markers) = pending_markers {
            self.file_workspace.take_markers(markers);
        }
        if !same_file {
            self.markers_loaded(file.id());
            if self.file_workspace.markers_from_row() {
                self.unsaved_after_undo.insert(file.id());
            }
            self.journal_reset_baseline();
        }
        log::info!("Opening file: {}", file.file_path().display());
        let Some((id, snap)) = snapshot else {
            // Nothing new to save: leave any earlier deferred entry (still waiting for the same
            // unload) queued rather than dropping it here.
            if same_file {
                return Task::none();
            }
            return self.media_viewer.open(&file).map(Message::MediaViewer);
        };
        if self.media_viewer.needs_unload_before_rename() {
            self.pending_file_updates.push((id, snap));
            Task::done(Message::MediaViewer(media_viewer::Message::Unload))
        } else if !self.pending_file_updates.is_empty() {
            // The video has closed and its `Unloaded` is on its way, which runs the saves in
            // order and opens the clip. Sent now, this one could overtake an older one of its clip.
            self.pending_file_updates.push((id, snap));
            Task::none()
        } else {
            let media_task = if same_file {
                Task::none()
            } else {
                self.media_viewer.open(&file).map(Message::MediaViewer)
            };
            Task::batch([
                Task::done(Message::FileUpdated { id, snapshot: snap }),
                media_task,
            ])
        }
    }

    /// A message to the video controls, as if its button had been pressed.
    fn video_controls_message(&self, message: video_controls::Message) -> Task<Message> {
        Task::done(Message::MediaViewer(media_viewer::Message::Video(
            media_viewer_video::Message::Controls(message),
        )))
    }

    /// A video key (`Ctrl+Alt+←/→` turns, `Alt+←/→` frame steps, `Home`) pressed while a text
    /// field had the keys: send `message`, unless the field is one of [`WRITING_FIELDS`] or the
    /// notes for the AI, where the keys belong to the text (the search fields hold nothing the
    /// keys would do, so there they still act).
    fn unless_writing(&self, message: Message) -> Task<Message> {
        // Batch mode's notes box is known from `notes_focused`, as Undo/Redo use it (#591).
        if self.batch.is_active() && self.notes_focused {
            return Task::none();
        }
        // The comment box, the time field and batch mode's one-line fields keep the keys they
        // type with (#621). Unlike `is_focused`, this answers when none of them is on screen.
        crate::widgets::focus_ring::focused_among(WRITING_FIELDS)
            .map(move |field| keep_or_send(field, message.clone()))
    }

    /// Messages to drop now. Batch mode shows batch actions instead of the open file, so what
    /// would edit that file is off. A running job keeps the folder as it is (no other folder
    /// opens, no file is deleted or moved) and its clip in work is busy: it cannot be opened or
    /// edited until its item ends. Everything else goes on while the job runs (#249). While
    /// another folder opens, what would open a clip of the folder being left, or strand the scan,
    /// is dropped too (`held_while_opening_folder`, #507, #513).
    fn is_blocked(&self, message: &Message) -> bool {
        self.blocked_by_batch_mode(message)
            || self.held_while_opening_folder(message)
            || self.job_holds(message).is_some()
    }

    /// While another folder opens (or waits for the video to let go before it does), the list
    /// still holds the folder being left: a step, or an undo or redo of its history, would open
    /// one of its clips, and the folder landing would drop that clip's edits unsaved (#507). So
    /// would an open already queued, and a batch run would strand the scan (#513).
    fn held_while_opening_folder(&self, message: &Message) -> bool {
        self.opening_folder()
            && (Self::steps_to_clip(message)
                || matches!(
                    message,
                    Message::Undo
                        | Message::Redo
                        | Message::UndoUnlessTyping
                        | Message::RedoUnlessTyping
                        // A job on the folder being left would also take the unload the folder's
                        // scan may wait for, so that scan would never start (#513).
                        | Message::Batch(batch::Message::Run | batch::Message::Retry)
                )
                || self.queued_open(message))
    }

    /// An open of another clip queued by a step just before the folder was asked for (#513): the
    /// folder that lands sends its own once `loading` is over, even for the clip a reopen asked
    /// for (#518). Except a refresh of the clip still open while the folder waits for the video
    /// (an inline rename's commit, a save before Copy path): it queues that clip's save, which
    /// `on_media_unloaded` applies before the scan. Once the scan runs no clip is open.
    fn queued_open(&self, message: &Message) -> bool {
        let Message::FileOpened(file) = message else {
            return false;
        };
        !self
            .file_workspace
            .file()
            .is_some_and(|open| open.id() == file.id())
    }

    /// Another folder is on its way in: its scan runs, or waits for the video to unload.
    fn opening_folder(&self) -> bool {
        self.loading || self.pending_scan.is_some()
    }

    /// `message` opens another clip of the list: a click on its row, or a step to it.
    fn steps_to_clip(message: &Message) -> bool {
        matches!(
            message,
            Message::Folder(
                folder::Message::SelectFile(_)
                    | folder::Message::StartRename(_)
                    | folder::Message::PreviousFile
                    | folder::Message::NextFile
            )
        )
    }

    /// Messages that edit the open file: off in batch mode, which shows no open file.
    fn edits_open_file(message: &Message) -> bool {
        matches!(
            message,
            Message::TagPanel(_)
                | Message::FileNamePanel(_)
                | Message::SyncPanel(_)
                | Message::CommentAction(_)
                | Message::RemoveTag
                | Message::SaveSelectedTag
                | Message::CopyTags
                | Message::PasteTags
                | Message::SetSegmentStart
                | Message::SetSegmentEnd
                | Message::FocusSearchBarAndKey(_)
                | Message::ScreenshotTaken(..)
                | Message::Folder(
                    folder::Message::StartRename(_)
                        | folder::Message::RenameInput(_)
                        | folder::Message::SubmitRename
                )
        )
    }

    /// Batch mode shows batch actions instead of the open file, so what would edit that file is
    /// off. Silent: the panel is what the editor sees.
    fn blocked_by_batch_mode(&self, message: &Message) -> bool {
        if !self.batch.is_active() {
            return false;
        }
        if Self::edits_open_file(message) {
            return true;
        }
        // Undo and redo follow what they step over: a marker or a turn of the open video is
        // undone in batch mode (when no job runs), a tag change is not.
        match message {
            Message::Undo | Message::UndoUnlessTyping => !self.history.undo_edits_open_video(),
            Message::Redo | Message::RedoUnlessTyping => !self.history.redo_edits_open_video(),
            _ => false,
        }
    }

    /// Why a running job holds `message` back, if it does: the clip it works on, or the folder
    /// it keeps as it is. The editor is told (`blocked_notice`).
    fn job_holds(&self, message: &Message) -> Option<Hold> {
        if self.solo_holds(message) {
            return Some(Hold::Folder);
        }
        if !self.batch.is_running() {
            return None;
        }
        // The job renames files behind the history, so a step back could use a stale path.
        if matches!(
            message,
            Message::Undo | Message::Redo | Message::UndoUnlessTyping | Message::RedoUnlessTyping
        ) {
            return Some(Hold::Folder);
        }
        let open_is_busy = self.open_clip_is_busy();
        // The video and its marker list stay in batch mode, unlike the tags: markers and turns of
        // the open video are off only while the job works on that clip (it has closed the file).
        let edits_open_media = matches!(
            message,
            Message::MediaViewer(media_viewer::Message::Video(
                media_viewer_video::Message::Markers(..)
                    | media_viewer_video::Message::Controls(video_controls::Message::Rotate(_))
            )) | Message::RotateVideo(_)
                | Message::RotateVideoWhileTyping(_)
                | Message::ToggleMediaFullscreen
        );
        if open_is_busy && (Self::edits_open_file(message) || edits_open_media) {
            return Some(Hold::Clip);
        }
        let changes_files = matches!(
            message,
            Message::OpenPath(_)
                | Message::LoadLastSession
                | Message::ScanFolder(_)
                | Message::OpenFolderPicker
                | Message::OpenFilePicker
                | Message::RecentFolders(recent_folders::Message::Toggle)
                | Message::PrepareBatch(_)
                | Message::FileAction(_)
                | Message::RunFileAction(..)
                | Message::FileMenu(file_menu::Message::Open(_))
                | Message::Folder(
                    folder::Message::OpenFolder
                        | folder::Message::ToggleRecentFolders
                        | folder::Message::ToggleChecked(_)
                        | folder::Message::ToggleAllChecked
                        | folder::Message::InvertChecks
                )
        );
        if changes_files {
            return Some(Hold::Folder);
        }
        // Another clip must not open while the job waits for the video to let go of this one:
        // the unload would meet the switch half way.
        if Self::steps_to_clip(message) && self.batch_item_waits_for_unload.is_some() {
            return Some(Hold::Clip);
        }
        // The clip in work cannot be opened: the job is writing it. A step with the arrow keys
        // goes past it instead (`select_next`, `select_previous`).
        let by_step = matches!(
            message,
            Message::Folder(folder::Message::PreviousFile | folder::Message::NextFile)
        );
        (!by_step && self.opens_busy_clip(message)).then_some(Hold::Clip)
    }

    /// The note for something the running job holds back that no message stands for (a marker
    /// description): nothing while no job runs.
    pub(super) fn job_holds_note(&self) -> Task<Message> {
        if !self.batch.is_running() {
            return Task::none();
        }
        let action = self
            .batch
            .job_action()
            .unwrap_or(self.batch.action())
            .label();
        Self::notice(&fl!("batch-folder-held", action = action))
    }

    /// What the editor is told when `message` is held back by the running job, so a lock is
    /// never mistaken for a hang.
    fn blocked_notice(&self, message: &Message) -> Option<String> {
        let action = self
            .batch
            .job_action()
            .unwrap_or(self.batch.action())
            .label();
        Some(match self.job_holds(message)? {
            Hold::Clip => fl!("batch-clip-in-work", action = action),
            Hold::Folder => fl!("batch-folder-held", action = action),
        })
    }

    /// The clip the running job works on now.
    fn busy_clip(&self) -> Option<FileId> {
        self.batch.current()
    }

    /// The open clip is the one the running job works on.
    fn open_clip_is_busy(&self) -> bool {
        self.busy_clip()
            .is_some_and(|busy| self.file_workspace.file().map(|f| f.id()) == Some(busy))
    }

    /// `message` would open the clip the running job works on: a click on its row, or a step
    /// to it with the arrow keys of the list.
    fn opens_busy_clip(&self, message: &Message) -> bool {
        let Some(busy) = self.busy_clip() else {
            return false;
        };
        let Some(dir) = self.directory.as_ref() else {
            return false;
        };
        let selected = dir
            .selected_file()
            .and_then(|selected| dir.files_in_order().position(|f| f.id() == selected.id()));
        let target = match message {
            Message::Folder(
                folder::Message::SelectFile(index) | folder::Message::StartRename(index),
            ) => Some(*index),
            Message::Folder(folder::Message::PreviousFile) => {
                selected.and_then(|i| i.checked_sub(1))
            }
            Message::Folder(folder::Message::NextFile) => selected.map(|i| i + 1),
            _ => None,
        };
        target
            .and_then(|index| dir.files_in_order().nth(index))
            .is_some_and(|f| f.id() == busy)
    }

    /// IDs of the files the folder list shows, in list order.
    fn listed_ids(&self) -> Vec<FileId> {
        self.directory.as_ref().map_or_else(Vec::new, |dir| {
            dir.files_in_order().map(|f| f.id()).collect()
        })
    }

    /// Write the folder's notes for the AI to its `.frename` once typing has paused for a
    /// moment: a keystroke does not rewrite a file. The write blocks the UI for the moment it takes,
    /// like `set_last_viewed`; only the last edit's wait writes.
    fn save_ai_notes_later(&mut self) -> Task<Message> {
        let Some(directory) = self.directory.as_ref() else {
            return Task::none();
        };
        let folder = directory.path().to_path_buf();
        let notes = self.batch.actions().ai_notes();
        self.ai_notes_edits += 1;
        let edit = self.ai_notes_edits;
        self.pending_ai_notes = Some((folder, notes));
        Task::perform(
            async {
                tokio::time::sleep(AI_NOTES_SAVE_DELAY).await;
            },
            move |()| Message::SaveAiNotes(edit),
        )
    }

    /// Write the notes typed and not yet written, now. When the folder's tag file does not take
    /// them they last only until another folder is opened, so say so (#817).
    fn flush_ai_notes(&mut self) -> Task<Message> {
        match self.pending_ai_notes.take() {
            Some((folder, notes)) if !FolderTagStore::set_ai_notes(&folder, &notes) => {
                // The folder of the notes: another one may be open by now.
                let why = tag_file_refused_because(Some(&folder));
                Self::long_notice(fl!("ai-notes-not-saved", why = why))
            }
            _ => Task::none(),
        }
    }

    fn handle_batch(&mut self, msg: batch::Message) -> Task<Message> {
        if let batch::Message::Run = msg {
            return self.start_batch();
        }
        // The panel opening or closing: its notes editor has not got the keys.
        if let batch::Message::SetActive(_) = msg {
            self.notes_focused = false;
        }
        // Typing in the folder's notes for the AI: written once the typing pauses (#310).
        if let batch::Message::Action(batch::ActionMessage::DescribeAi(
            batch::describe_ai::Message::NotesAction(iced::widget::text_editor::Action::Edit(_)),
        )) = &msg
        {
            self.notes_focused = true;
            let handled = self.handle_batch_many([msg]);
            let save = self.save_ai_notes_later();
            return Task::batch([handled, save]);
        }
        if let batch::Message::Cancel = msg {
            self.cancel_solo();
        }
        if let batch::Message::Withdraw(action, clip) = msg {
            return self.withdraw_run(action, clip);
        }
        // Groups worked out in the background belong to the run whose result is shown: one that
        // comes late, after a new run started or the job was dismissed, is dropped.
        if let batch::Message::Action(batch::ActionMessage::PrepareClips(
            batch::pipeline::Message::Groups(_),
        )) = msg
        {
            if self.batch.is_running()
                || self.batch.job_action() != Some(batch::Action::PrepareClips)
            {
                return Task::none();
            }
        }
        // The clips the last Prepare clips run left: check exactly those.
        if let batch::Message::Action(batch::ActionMessage::CheckLeft) = msg {
            let names = self.left_names();
            let ids = self.left_clips(&names);
            return self.handle_batch_many([batch::Message::CheckOnly(ids)]);
        }
        if let batch::Message::Retry = msg {
            if !self.batch.prepare_retry() {
                return Task::none();
            }
            let started = self.start_batch();
            if self.batch.is_running() {
                return started;
            }
            // Not started: the plan of the clips is made again first (Prepare clips and Generate
            // subtitles need it), and Run starts it.
            return Task::batch([started, self.describe_ai_reads(), self.subtitle_reads()]);
        }
        if let batch::Message::OpenLog = msg {
            open_in_default_app(crate::package::log_path_for_other_apps());
            return Task::none();
        }
        // From the job's report, when the service said its credit is used up.
        if let batch::Message::OpenBilling(service) = msg {
            open_in_default_app(service.billing_url());
            return Task::none();
        }
        if let batch::Message::OpenKeyPage(service) = msg {
            open_in_default_app(service.key_url());
            return Task::none();
        }
        self.handle_batch_many([msg])
    }

    /// What "Generate subtitles" shows before it runs is worked out in the background while
    /// its panel is shown: the plan of the checked videos (their headers), the price, and
    /// whether a Soniox key is saved.
    fn subtitle_reads(&mut self) -> Task<Message> {
        let Some(dir) = self.directory.as_ref() else {
            return Task::none();
        };
        let batch = &mut self.batch;
        // Every checked file, listed or hidden by a filter: the job runs them all.
        let checked: Vec<&frename_core::File> = dir
            .all_files()
            .filter(|f| batch.is_checked(f.id()))
            .collect();
        let reads = batch.subtitle_reads(&checked);
        let wrap = |msg: batch::generate_subtitles::Message| {
            Message::Batch(batch::Message::Action(
                batch::ActionMessage::GenerateSubtitles(msg),
            ))
        };
        let mut tasks = Vec::new();
        // The app reads it (the settings show it too) and passes the answer back.
        if reads.key_state {
            tasks.push(Task::done(Message::Batch(batch::Message::Action(
                batch::ActionMessage::ReadSonioxKeyState,
            ))));
        }
        if let Some((generation, files, replace, formats)) = reads.plan {
            tasks.push(Task::future(async move {
                let plan = tokio::task::spawn_blocking(move || {
                    batch::generate_subtitles::plan(&files, replace, formats)
                })
                .await
                .unwrap_or_else(|e| {
                    log::error!("subtitles: working out the plan failed: {e}");
                    batch::generate_subtitles::Plan::default()
                });
                wrap(batch::generate_subtitles::Message::PlanReady {
                    generation,
                    plan: Box::new(plan),
                })
            }));
        }
        if reads.price {
            tasks.push(Task::future(async move {
                let price = tokio::task::spawn_blocking(batch::generate_subtitles::price)
                    .await
                    .unwrap_or(batch::generate_subtitles::Price::Typical);
                wrap(batch::generate_subtitles::Message::PriceReady(price))
            }));
        }
        Task::batch(tasks)
    }

    /// What "Describe with AI" shows before it runs needs reading from disk: the length of
    /// each checked video and whether an API key is saved. Read in the background while its
    /// panel is shown.
    fn describe_ai_reads(&mut self) -> Task<Message> {
        let Some(dir) = self.directory.as_ref() else {
            return Task::none();
        };
        let batch = &mut self.batch;
        let checked: Vec<&frename_core::File> = dir
            .all_files()
            .filter(|f| batch.is_checked(f.id()))
            .collect();
        let (missing, read_key) = batch.describe_ai_reads(checked.into_iter());
        let wrap = |msg: batch::describe_ai::Message| {
            Message::Batch(batch::Message::Action(batch::ActionMessage::DescribeAi(
                msg,
            )))
        };
        // The app reads it (the settings show it too) and passes the answer back.
        let key = if read_key {
            Task::done(Message::Batch(batch::Message::Action(
                batch::ActionMessage::ReadKeyState,
            )))
        } else {
            Task::none()
        };
        if missing.is_empty() {
            return key;
        }
        let probes = Task::future(async move {
            let ids: Vec<FileId> = missing.iter().map(|(id, _)| *id).collect();
            let results =
                tokio::task::spawn_blocking(move || batch::describe_ai::probe_all(missing))
                    .await
                    .unwrap_or_else(|e| {
                        log::error!("reading clip lengths failed: {e}");
                        // Unreadable rather than estimating forever.
                        ids.into_iter()
                            .map(|id| {
                                (
                                    id,
                                    batch::describe_ai::Probe {
                                        duration_s: None,
                                        subtitle_bytes: 0,
                                    },
                                )
                            })
                            .collect()
                    });
            wrap(batch::describe_ai::Message::Probed(results))
        });
        Task::batch([key, probes])
    }

    /// Start the selected batch action on the checked files, in folder order. The job runs in the
    /// background (#249); see [`Self::run_batch_item`] for the clip that is open.
    fn start_batch(&mut self) -> Task<Message> {
        // Run and Retry are held while a folder opens (`held_while_opening_folder`); a run of one clip
        // from the comment box comes here directly. The list is the folder being left, and a job
        // waiting for the video would take the unload the folder's scan waits for (#513).
        if self.opening_folder() {
            return Task::none();
        }
        // A list left open would swallow the keys with nothing to show for it.
        let _ = self.recent_folders.update(recent_folders::Message::Close);
        let Some(dir) = self.directory.as_ref() else {
            return Task::none();
        };
        let checked: Vec<&frename_core::File> = dir
            .all_files()
            .filter(|f| self.batch.is_checked(f.id()))
            .collect();
        let files = self
            .batch
            .actions()
            .job_files(self.batch.action(), &checked);
        // The job closes the clip: its marker requests stop, and the job starts once the last
        // one has let go of the clip (it may be reading its frames).
        if !files.is_empty() && !self.batch.is_running() && self.stop_marker_requests() {
            // The batch panel says so and offers Cancel.
            self.batch.update(batch::Message::WaitForMarkers);
            return Task::none();
        }
        self.share_folder_tags();
        let one_off_used = self.batch.action() == batch::Action::DescribeAi;
        if !self.batch.start(files) {
            return Task::none();
        }
        // The line for one run is spent once the run has it.
        if one_off_used {
            self.batch.clear_ai_one_off();
        }
        let action = self.batch.action();
        self.batch.forget_prepare_groups();
        self.app_db.set_batch_run(self.batch.last_run(action));
        // The editor keeps the open clip; it is closed only while the job's item for that very
        // clip runs (see `run_batch_item`).
        self.next_batch_item()
    }

    /// Tell "Describe with AI" the folder's own tags, so its panel and its next run suggest from
    /// the tags the folder has now.
    fn share_folder_tags(&mut self) {
        let tags = self.file_workspace.tag_list().saved_tag_names();
        self.batch.set_folder_tags(tags);
        // Prepare clips offers the clips its last run left, those of them the folder has now.
        let names = self.left_names();
        let found = self.left_clips(&names).len();
        self.batch.set_prepare_left_found(found);
    }

    /// Start the job's next file on a blocking thread, or end the job when it has none left or was
    /// cancelled. One file per step: progress names the file in work, and a cancel stops after it,
    /// so no file is left half done. The file's path is read now, so an item always works on the
    /// clip's current name (a busy clip cannot be renamed meanwhile).
    fn next_batch_item(&mut self) -> Task<Message> {
        let Some((id, operation, cancel)) = self.batch.begin_next() else {
            self.batch_end_pending = true;
            return Task::done(Message::BatchFinished);
        };
        let item = BatchItem {
            id,
            operation,
            cancel,
            progress: self.batch.item_progress().unwrap_or_default(),
        };
        // The video plays this clip, or a save of it waits for the video to let go: the file is
        // free first.
        let touches_it = self.file_workspace.file().map(|f| f.id()) == Some(id)
            || self
                .pending_file_updates
                .iter()
                .any(|(pending, _)| *pending == id);
        if touches_it && self.media_viewer.needs_unload_before_rename() {
            self.batch_item_waits_for_unload = Some(item);
            return Task::done(Message::MediaViewer(media_viewer::Message::Unload));
        }
        self.run_batch_item(item)
    }

    /// Run `item`. When the job reaches the open clip, the edits waiting for the disk are saved
    /// and the clip is closed until its item ends (`batch_item_done` opens it again): the item
    /// may rename it and rewrite its comment, and the editor must not hold a copy that is
    /// about to be stale.
    fn run_batch_item(&mut self, item: BatchItem) -> Task<Message> {
        let BatchItem {
            id,
            operation,
            cancel,
            progress,
        } = item;
        // Cancelled while the video let go of the clip: the item is not reached, and the video
        // that was unloaded for it comes back.
        if cancel.load(std::sync::atomic::Ordering::Relaxed) {
            self.batch
                .finish(id, &ItemResult::new(ItemStatus::Pending, None));
            let saved = self.apply_pending_file_updates();
            let video = self
                .directory
                .as_ref()
                .and_then(|d| d.selected_file())
                .filter(|_| self.file_workspace.file().is_some())
                .cloned()
                .map_or_else(Task::none, |file| {
                    self.media_viewer.open(&file).map(Message::MediaViewer)
                });
            return Task::batch([saved, video, self.next_batch_item()]);
        }
        let mut saved = Task::none();
        let pending_for_it = self
            .pending_file_updates
            .iter()
            .any(|(pending, _)| *pending == id);
        if self.file_workspace.file().map(|f| f.id()) == Some(id) || pending_for_it {
            let pending_saved = self.apply_pending_file_updates();
            let mut open_saved = Task::none();
            if self.file_workspace.file().map(|f| f.id()) == Some(id) {
                if let Some((open, snapshot)) = self.file_workspace.get_snapshot() {
                    open_saved = self.apply_file_updated(open, snapshot);
                }
                self.file_workspace.set_file(None);
                // Nothing is left to show full screen.
                self.media_fullscreen = false;
            }
            saved = Task::batch([pending_saved, open_saved]);
        }
        let Some(path) = self
            .directory
            .as_ref()
            .and_then(|d| d.file_by_id(id))
            .map(|f| f.file_path().to_path_buf())
        else {
            self.batch
                .finish(id, &ItemResult::new(ItemStatus::Failed, None));
            return Task::batch([saved, self.next_batch_item()]);
        };
        // Compared after the action: one that changed nothing leaves the clip's recovery entry.
        frename_core::recovery::clip_opened(&path);
        let run = Task::future(async move {
            let result =
                tokio::task::spawn_blocking(move || operation.run(&path, &cancel, &progress))
                    .await
                    .unwrap_or_else(|e| {
                        log::error!("batch operation task failed: {e}");
                        ItemResult::new(ItemStatus::Failed, None)
                    });
            Message::BatchItemDone {
                id,
                result: Box::new(result),
            }
        });
        Task::batch([saved, run])
    }

    /// Take a finished file into the list (it may have been renamed), then start the next.
    fn batch_item_done(&mut self, id: FileId, result: Box<ItemResult>) -> Task<Message> {
        if let Some(dir) = self.directory.as_mut() {
            if let Some(file) = dir.file_by_id(id) {
                let before = file.file_path();
                let after = result.update.as_ref().map_or(before, |(path, _)| path);
                frename_core::recovery::clip_written(before, after);
            }
            if let Some((path, snapshot)) = result.update.as_ref() {
                dir.rename_file(id, path, snapshot);
            }
            // Its subtitles marker, the "with subtitles" filter and its count, after a job
            // that may have written a `.srt`.
            let has_subtitles = dir.file_by_id(id).map(|f| {
                frename_core::existing_subtitle_path(&frename_core::FileTagger::disk_path(
                    f.file_path(),
                ))
                .is_some()
            });
            if let Some(has_subtitles) = has_subtitles {
                dir.set_has_subtitles(id, has_subtitles);
            }
        }
        self.batch.finish(id, &result);
        // The clip was closed for its item: the editor gets it back, under its name now.
        let reopen = self.reopen_selected_if_closed();
        Task::batch([reopen, self.next_batch_item()])
    }

    /// The selected clip was closed for the job: open it again.
    fn reopen_selected_if_closed(&self) -> Task<Message> {
        let open = self.file_workspace.file().map(|f| f.id());
        self.directory
            .as_ref()
            .and_then(|d| d.selected_file())
            // A click that selected it has its `FileOpened` on the way.
            .filter(|selected| open != Some(selected.id()))
            .filter(|selected| self.pending_to_file_id != Some(selected.id()))
            .cloned()
            .map_or_else(Task::none, |file| Task::done(Message::FileOpened(file)))
    }

    /// The job ended: reopen the selected file if it was closed, and resume loading comments.
    fn batch_finished(&mut self) -> Task<Message> {
        self.batch_end_pending = false;
        self.solo.tags_running = None;
        self.prune_suggest_tags();
        // The job renamed files behind the history: undoing across it would use stale paths.
        // Cleared, not replaced: a move still waiting for its save keeps its mark (#490).
        self.history.clear();
        // The job may have written subtitles: the plan is made again.
        let load_comments =
            Task::batch([self.load_next_comment_batch(false), self.subtitle_reads()]);
        Task::batch([
            self.reopen_selected_if_closed(),
            load_comments,
            // The marker descriptions that waited for the job go now.
            self.send_waiting_markers(),
            self.prepare_clips_finished(),
            self.report_job_behind_closed_panel(),
        ])
    }

    /// What a finished Prepare clips run leaves behind: the clips it did not reach, remembered
    /// by name to be offered again, and the groups of similar footage, worked out from the clips
    /// kept in the cache (no request; in the background).
    fn prepare_clips_finished(&mut self) -> Task<Message> {
        if self.batch.job_action() != Some(batch::Action::PrepareClips) {
            return Task::none();
        }
        let Some(dir) = self.directory.as_ref() else {
            return Task::none();
        };
        let name_of = |id: FileId| {
            dir.file_by_id(id)
                .and_then(|f| f.file_path().file_name())
                .map(|n| n.to_string_lossy().into_owned())
        };
        let left: Vec<String> = self
            .batch
            .not_reached()
            .into_iter()
            .filter_map(name_of)
            .collect();
        let files: Vec<(FileId, PathBuf)> = self
            .batch
            .job_files()
            .into_iter()
            .filter_map(|id| Some((id, dir.file_by_id(id)?.file_path().to_path_buf())))
            .collect();
        let found = left.len();
        let folder = dir.path().to_path_buf();
        self.batch.set_prepare_left(left, &folder, found);
        // The record of the last run carries the clips left, for the next time.
        self.app_db
            .set_batch_run(self.batch.last_run(batch::Action::PrepareClips));
        let Some(batch::Operation::PrepareClips(run)) = self.batch.job_operation().cloned() else {
            return Task::none();
        };
        Task::future(async move {
            let groups = tokio::task::spawn_blocking(move || run.group(&files))
                .await
                .unwrap_or_default();
            Message::Batch(batch::Message::Action(batch::ActionMessage::PrepareClips(
                batch::pipeline::Message::Groups(groups),
            )))
        })
    }

    /// The names the last Prepare clips run left in the open folder.
    fn left_names(&self) -> Vec<String> {
        self.directory
            .as_ref()
            .map(|d| self.batch.actions().prepare_left(d.path()).to_vec())
            .unwrap_or_default()
    }

    /// The clips of the open folder whose names are in `names`, in list order.
    fn left_clips(&self, names: &[String]) -> Vec<FileId> {
        let Some(dir) = self.directory.as_ref() else {
            return Vec::new();
        };
        let names: std::collections::HashSet<&std::ffi::OsStr> = names
            .iter()
            .map(|name| std::ffi::OsStr::new(name.as_str()))
            .collect();
        dir.all_files()
            .filter(|f| f.file_path().file_name().is_some_and(|n| names.contains(n)))
            .map(|f| f.id())
            .collect()
    }

    /// A job that ended behind a closed panel must not end unseen: when something went wrong (a
    /// file not done, a stop for a bad key or no credit, a cancel before the end, a clip whose
    /// description file was not written) the panel comes back with the result; otherwise a note
    /// says it finished.
    fn report_job_behind_closed_panel(&mut self) -> Task<Message> {
        if self.batch.is_active() {
            return Task::none();
        }
        let Some(progress) = self.batch.progress() else {
            return Task::none();
        };
        // A clip done with a note (its description file kept as it was, #388) is said too.
        if progress.failed > 0
            || self.batch.stopped().is_some()
            || progress.not_reached() > 0
            || !self.batch.done_with_note().is_empty()
        {
            return self.handle_batch(batch::Message::SetActive(true));
        }
        Self::notice(&fl!("batch-result-done", total = (progress.total as i64)))
    }

    /// Every queued deferred save, applied in order (there is normally one; see
    /// `pending_file_updates`'s doc comment for when a second can queue up).
    fn apply_pending_file_updates(&mut self) -> Task<Message> {
        let tasks: Vec<Task<Message>> = std::mem::take(&mut self.pending_file_updates)
            .into_iter()
            .map(|(id, snapshot)| self.apply_file_updated(id, snapshot))
            .collect();
        Task::batch(tasks)
    }

    /// The window or the folder closes now. The open clip could still be edited while that waited
    /// for its video: its waiting save, taken before those edits, gets them too. A clip stepped to
    /// since has no save waiting: it gets one.
    fn queue_late_edits(&mut self) {
        let Some((id, edits)) = self.file_workspace.get_snapshot() else {
            return;
        };
        let mut waiting = self.pending_file_updates.iter_mut().rev();
        match waiting.find(|(waits, _)| *waits == id) {
            Some((_, taken_before)) => *taken_before = edits,
            None => self.pending_file_updates.push((id, edits)),
        }
    }

    /// Called when media has unloaded. Runs whichever action was waiting on it — a batch, a
    /// deferred close, a deferred folder scan, or a plain file-switch save — then, for the plain
    /// case, opens the newly selected file.
    fn on_media_unloaded(&mut self) -> Task<Message> {
        // A redo waiting for this unload (#602) runs only if nothing else came first: a step to
        // another clip, a folder or a batch item makes it stale, and Ctrl+Y can be pressed again.
        // Those reopen what they need below. Batch mode turned on meanwhile, or an edit that
        // cleared the step, drops it too, and the clip's video comes back here. A redo that went
        // through moved on to another clip, whose refresh opens that one; a refused one stays on
        // this clip, whose video comes back.
        if std::mem::take(&mut self.redo_after_unload)
            && self.batch_item_waits_for_unload.is_none()
            && !self.closing
            && self.pending_scan.is_none()
            && self.pending_file_updates.is_empty()
            && self.navigation_targets.is_empty()
        {
            if !self.history.redo_renames_file() || self.batch.is_active() {
                return self.open_selected_video();
            }
            let open = self.file_workspace.file().map(File::id);
            let redone = self.redo_now();
            let selected = self
                .directory
                .as_ref()
                .and_then(|d| d.selected_file())
                .map(File::id);
            if selected != open {
                return redone;
            }
            return Task::batch([redone, self.open_selected_video()]);
        }
        if let Some(item) = self.batch_item_waits_for_unload.take() {
            let item_clip = item.id;
            let run = self.run_batch_item(item);
            // The editor may have moved to another clip while the video let go: that clip's
            // video was waiting for this unload too.
            let selected = self
                .directory
                .as_ref()
                .and_then(|d| d.selected_file())
                .filter(|f| {
                    f.id() != item_clip
                        && self.file_workspace.file().map(|open| open.id()) == Some(f.id())
                })
                .cloned()
                .filter(|_| !self.media_viewer.needs_unload_before_rename());
            let video = selected.map_or_else(Task::none, |file| {
                self.media_viewer.open(&file).map(Message::MediaViewer)
            });
            return Task::batch([run, video]);
        }
        // Closing wins over any scan/switch also waiting on this same unload: just save, and
        // let the caller (CloseRequested's window::close) proceed. Reopening the video (the
        // plain branch below) or starting a scan would be wasted work on a window that is going
        // away, and racing a fresh GStreamer pipeline init against process shutdown besides.
        // The flag stays set: a second `Unloaded` (a double click on ✕) reopens nothing either.
        // Not while a job runs: Run clicked meanwhile puts the close off until it ends (#764).
        if self.closing && !self.batch.is_running() {
            self.pending_scan = None;
            let _ = self.flush_ai_notes(); // No note: the window is going away.
            self.queue_late_edits();
            return self.apply_pending_file_updates();
        }
        if let Some(pair) = self.pending_scan.take() {
            self.queue_late_edits();
            let saved = self.apply_pending_file_updates();
            return Task::batch([saved, self.scan_folder(pair)]);
        }
        if self.pending_file_updates.is_empty() {
            // A batch item may have done the saves meanwhile: the open clip still needs its video.
            // It has it (or is loading it) when this is a second `Unloaded`. A clip selected but
            // not open yet can be the one the item is writing; opening it is up to its own step.
            let open = self.file_workspace.file().map(File::id);
            let selected = self.directory.as_ref().and_then(|d| d.selected_file());
            if open.is_some()
                && open == selected.map(File::id)
                && !self.media_viewer.needs_unload_before_rename()
            {
                return self.open_selected_video();
            }
            return Task::none();
        }
        // Save before opening media, not alongside it: when the selected file is the one being
        // saved (re-clicking it, renaming it in place), opening it first would lock it against
        // the rename, or point the player at the name it had before the save.
        let saved = self.apply_pending_file_updates();
        let Some(file) = self
            .directory
            .as_ref()
            .and_then(|d| d.selected_file())
            .cloned()
        else {
            return saved;
        };
        Task::batch([
            saved,
            self.media_viewer.open(&file).map(Message::MediaViewer),
        ])
    }

    /// Whether `markers` are the ones the video of `id` holds, as read: kept in the comment
    /// otherwise, they stay in the video until edited.
    fn markers_untouched_in_video(&self, id: FileId, markers: &[Marker]) -> bool {
        self.markers_in_video
            .get(&id)
            .is_some_and(|read| read.as_slice() == markers)
    }

    /// The edits of the open file `id` as its save writes them: with markers kept in the comment,
    /// as lines in it (they are out of it while the file is open).
    fn with_markers_in_comment(
        &self,
        id: FileId,
        mut edits: frename_core::FileSnapshot,
    ) -> frename_core::FileSnapshot {
        if frename_core::marker_storage() == frename_core::MarkerStorage::Comment {
            if let Some(markers) = edits
                .markers()
                .filter(|markers| !self.markers_untouched_in_video(id, markers))
            {
                let comment = frename_core::markers_into_comment(edits.comment(), markers);
                edits.set_comment(comment);
            }
        }
        edits
    }

    /// Give the open clip, when it is `id`, its own comment and points that could not be read
    /// before the editor entered some: a save in place leaves the clip open with what was typed.
    fn read_what_was_unread(&mut self, id: FileId, path: &Path) {
        let Some((open, edits)) = self.file_workspace.get_snapshot() else {
            return;
        };
        if open != id {
            return;
        }
        if let Some(full) = frename_core::FileTagger::completed_from_video(path, &edits) {
            self.file_workspace.reinitialize_tags_from_snapshot(full);
            self.file_workspace.sync_comment_editor();
        }
    }

    fn apply_file_updated(
        &mut self,
        id: FileId,
        snapshot: frename_core::FileSnapshot,
    ) -> Task<Message> {
        // Saved: the row is read back from disk below (#611).
        self.unsaved_after_undo.remove(&id);
        // Resolve the current on-disk path via the stable file ID.
        let Some(current_path) = self
            .directory
            .as_ref()
            .and_then(|d| d.file_by_id(id))
            .map(|f| f.file_path().to_path_buf())
        else {
            log::warn!("apply_file_updated: file id not found in directory");
            return Task::none();
        };

        // Markers first, while the file still has the path they were read from; they travel
        // with it through the rename. Kept in the comment, they go back into it as lines.
        let saved_state = snapshot.clone();
        let mut snapshot = snapshot;
        let mut moved_markers = None;
        let markers_saved = match (snapshot.markers(), frename_core::marker_storage()) {
            // Shown from the video and not touched: they stay where they are.
            (Some(markers), frename_core::MarkerStorage::Comment)
                if self.markers_untouched_in_video(id, markers) =>
            {
                self.unsaved_markers.remove(&id);
                Task::none()
            }
            // None shown because the clip's comment could not be read: its lines stay in it (#811).
            (Some([]), frename_core::MarkerStorage::Comment) if snapshot.comment_unknown() => {
                Task::none()
            }
            (Some(markers), frename_core::MarkerStorage::Comment) => {
                let wanted = markers.to_vec();
                let comment = frename_core::markers_into_comment(snapshot.comment(), markers);
                snapshot.set_comment(comment);
                moved_markers = Some(wanted);
                if self.markers_in_video.contains_key(&id) {
                    self.clear_from_video.insert(id);
                }
                Task::none()
            }
            (Some(markers), frename_core::MarkerStorage::InVideo) => {
                self.save_markers(id, &current_path, markers)
            }
            (None, _) => Task::none(),
        };
        // What the clip holds and could not be read is added to what was entered meanwhile, here
        // and in the clip while it is open: from now on its comment and points are known, for
        // the checks below, the undo and the next save (#811).
        self.read_what_was_unread(id, &current_path);
        let completed =
            |edits| frename_core::FileTagger::completed_from_video(&current_path, edits);
        let saved_state = completed(&saved_state).unwrap_or_else(|| saved_state.clone());
        if let Some(full) = completed(&snapshot) {
            snapshot = full;
        }
        let path_before = current_path.clone();
        let (report, snapshot_after_save) = snapshot.save_and_reparse(&current_path);
        let new_path = report.path;
        // A running job keeps some of its plan by path: the renamed clip keeps its place in it.
        if new_path != path_before {
            self.batch.path_changed(&path_before, &new_path);
        }
        // The save did not do what the tags/comment wanted: most likely a file with that name
        // already exists (issue #84), or the video is read-only or open elsewhere. The same
        // check the drag-out path already uses to detect this.
        let refused = drag_out::save_failed(&snapshot, &snapshot_after_save);
        let comment_lost = !refused
            && frename_core::recovery::comment_not_saved(
                &snapshot,
                &snapshot_after_save,
                &new_path,
            );
        // The comment file (or the video holding the comment) is read-only or locked: the clip
        // reads back with its old comment or in/out points (#425). The points are compared only
        // when the save put them into the comment (#442).
        let comment_or_points_lost = !refused
            && !comment_lost
            && frename_core::recovery::comment_or_points_not_saved(
                &snapshot,
                &snapshot_after_save,
                report.points_in_comment,
            );
        if comment_or_points_lost {
            self.points_not_written.insert(id);
        } else {
            self.points_not_written.remove(&id);
        }
        let refused_notice = if report.gone {
            // Another program renamed, moved or deleted the clip while it was open: nothing was
            // written, even what reads back as wanted (a cleared comment), and the reasons below
            // would send the editor looking elsewhere (#520). The clip's row keeps the edits.
            Self::long_notice(fl!("folder-clip-gone", name = short_file_name(&new_path)))
        } else if report.name_too_long {
            // The new name would leave a screenshot, subtitle or transcript behind under the old
            // name, one longer than a folder takes (#526). Shown over the next clip: it names
            // this one.
            Self::long_notice(fl!(
                "folder-not-saved-name-too-long",
                name = short_file_name(&new_path)
            ))
        } else if refused {
            // The marker description's own reading of the clip may be what holds the file.
            if self.marker_reading_clip() {
                Self::notice(&fl!("folder-not-saved-marker-ai"))
            } else {
                Self::notice(&fl!("folder-not-saved"))
            }
        } else if comment_lost {
            // Its text file could not be written (#416); the journal keeps a copy. It shows over
            // the next clip, so it names this one, by the name it has on disk now (a rename that
            // added tags is what made it long).
            Self::long_notice(fl!(
                "folder-comment-not-saved",
                name = short_file_name(&new_path)
            ))
        } else if comment_or_points_lost {
            // Like the note above, shown over the next clip and kept in the journal.
            Self::long_notice(fl!(
                "folder-comment-or-points-not-saved",
                name = short_file_name(&new_path)
            ))
        } else {
            Task::none()
        };
        // Markers shown from the video leave it only when the comment holds exactly them (one
        // the line format would merge or cut stays in the video); that the write took (compared
        // as read back, the comment may hold more) is enough to unmark the file.
        let comment_holds_markers = moved_markers.as_deref().is_some_and(|wanted| {
            frename_core::comment_holds_markers(snapshot_after_save.comment(), wanted)
        });
        let markers_written = moved_markers.is_some()
            && frename_core::comment_kept_markers(
                snapshot.comment(),
                snapshot_after_save.comment(),
            );
        let comment_in_video =
            frename_core::metadata_storage().comment == frename_core::CommentStorage::InVideo;
        let mut markers_notice = Task::none();
        if comment_holds_markers && !refused {
            self.move_markers_out_of_video(id, &new_path);
        }
        if markers_written {
            // Kept in the comment now: a failed write into the video no longer holds them.
            self.unsaved_markers.remove(&id);
        } else if comment_in_video {
            if let Some(wanted) = moved_markers {
                // A comment inside a video that could not be written: the markers are kept like
                // markers a video refused, so the file is marked, they are shown when the clip
                // opens again, and its next save writes them. (A `.comment.txt` got them as they
                // were edited.) A refused save already said so: its notice is dropped, the call
                // only records that this one was said.
                let notice =
                    self.keep_unsaved_markers(id, wanted, &marker_actions::markers_not_saved());
                // The note that the comment was lost covers the marker lines it held.
                if !refused && !report.gone && !comment_lost && !comment_or_points_lost {
                    markers_notice = notice;
                }
            }
        }
        // A drag out of the window waiting for this save learns whether it worked; markers the
        // file kept unsaved just above count as a failed save.
        self.drag_out_saved(id, &snapshot, &snapshot_after_save);
        // Also when only a part was written: newer than what an earlier run left (#849).
        frename_core::recovery::clip_written(&path_before, &new_path);
        // Applied and read back from the file: the journal's copy of these edits is no longer
        // needed. A refused save, markers that did not get written, or a comment or in/out
        // point that is not on disk keep it.
        if !refused
            && !report.gone
            && !self.unsaved_markers.contains_key(&id)
            && frename_core::recovery::saved_what_was_wanted(
                &snapshot,
                &snapshot_after_save,
                report.points_in_comment,
            )
        {
            self.journal_saved(id, &path_before, &new_path, &saved_state);
        }
        // A file menu action waiting for this save runs now, on the name the file has on disk.
        let file_action = self.file_action_after_save(id, refused || report.gone);

        // A clip that is gone reads back empty: its row keeps what the editor wanted, so going
        // back to it still shows the comment to copy out (the journal has no entry for a clip
        // that vanished before the edit, #520).
        let row = if report.gone {
            &saved_state
        } else {
            &snapshot_after_save
        };
        let _ = self
            .directory
            .as_mut()
            .map(|dir| dir.rename_file(id, &new_path, row));

        // Remember this as the folder's last viewed file (#98): every path here left a file that
        // was open, whether by switching to another one, closing frename, or switching folders.
        if let (Some(folder), Some(name)) = (
            self.directory.as_ref().map(|dir| dir.path().to_path_buf()),
            new_path.file_name().and_then(|n| n.to_str()),
        ) {
            FolderTagStore::set_last_viewed(&folder, name);
        }

        // Push NavigateFileCommand when we have a valid to_file_id (set by select_* after navigating).
        // Only from the save the move made: one that waited before it holds older edits, and the
        // undo of the move would give those back (#740).
        let moved = self
            .navigation_targets
            .iter()
            .position(|waiting| waiting.left == id && waiting.saves_before == 0)
            .map(|i| self.navigation_targets.remove(i));
        for waiting in &mut self.navigation_targets {
            if waiting.left == id {
                waiting.saves_before = waiting.saves_before.saturating_sub(1);
            }
        }
        if let Some(WaitingMove { to, mark, .. }) = moved {
            // A refused save never reached the file: undoing back to it must restore what is
            // really on disk (snapshot_after_save), not the picked-but-unsaved tags, or Ctrl+Z
            // would show them as if they had been saved. A clip that is gone has nothing on disk:
            // it gives back the edits, to copy out (#778).
            let snapshot_before = if refused && !report.gone {
                let mut on_disk = snapshot_after_save.clone();
                // The reparse does not read markers. The ones the video held may move into the
                // comment later; the undo gives them back from here (#747).
                on_disk.set_markers(snapshot.markers().map(<[Marker]>::to_vec));
                on_disk
            } else {
                snapshot
            };
            // At the move's mark: what was done on the clip moved to while this save waited
            // for its video is undone first, while that clip is still the open one.
            self.history.push_at_mark(
                mark,
                Box::new(NavigateFileCommand {
                    file_id: id,
                    to_file_id: to,
                    path_before,
                    path_after: new_path,
                    snapshot_before,
                    snapshot_after: snapshot_after_save,
                }),
            );
        }

        // The saved file may have just dropped out of a filtered list, shifting every row
        // below it up by one; re-run scroll-into-view so the cursor stays where the user sees it.
        if self
            .directory
            .as_ref()
            .is_some_and(|d| d.has_content_filter())
        {
            return Task::batch([
                markers_saved,
                refused_notice,
                markers_notice,
                file_action,
                Task::done(Message::ScrollFolderListToSelected),
            ]);
        }
        Task::batch([markers_saved, refused_notice, markers_notice, file_action])
    }

    fn handle_folder_message(&mut self, msg: folder::Message) -> Task<Message> {
        // The switch lives in the title bar, outside the layer that closes the workspace's menus
        // on a click elsewhere: pressing it closes those menus here. (The app closes them for
        // the bar's other presses, Settings among them, which it takes before they get here.)
        let popups = if matches!(msg, folder::Message::SetBatchMode(_)) {
            self.close_popups()
        } else {
            Task::none()
        };
        let task = self.handle_folder_message_inner(msg);
        Task::batch([popups, task])
    }

    /// Close the file menu and the recent folders' list, whichever is open: a press outside the
    /// workspace (the title bar) does what a click elsewhere in it does.
    pub fn close_popups(&mut self) -> Task<Message> {
        let _ = self.recent_folders.update(recent_folders::Message::Close);
        if self.file_menu.is_open() {
            self.handle_file_menu(file_menu::Message::Close)
        } else {
            Task::none()
        }
    }

    fn handle_folder_message_inner(&mut self, msg: folder::Message) -> Task<Message> {
        match msg {
            folder::Message::SelectFile(index) => self.select_file_on_click(index),
            folder::Message::PreviousFile => self.select_previous(),
            folder::Message::NextFile => self.select_next(),
            folder::Message::Scrolled {
                scroll_y,
                viewport_height,
            } => {
                self.folder_scroll_y = Some(scroll_y);
                self.folder_viewport_height = Some(viewport_height);
                Task::none()
            }
            // While a folder opens the list shows a spinner, not the rows: keep the rows' height.
            folder::Message::ListHeight(_) if self.loading || self.directory.is_none() => {
                Task::none()
            }
            folder::Message::ListHeight(height) => {
                self.folder_viewport_height = Some(height);
                Task::none()
            }
            folder::Message::BatchHeaderHeight(height) => self.batch_header_laid_out(height),
            folder::Message::ScrollToSelected => Task::done(Message::ScrollFolderListToSelected),
            folder::Message::OpenFolder => Task::done(Message::OpenFolderPicker),
            folder::Message::OpenFile => Task::done(Message::OpenFilePicker),
            folder::Message::ToggleRecentFolders => {
                self.handle_recent_folders(recent_folders::Message::Toggle)
            }
            folder::Message::SetUntaggedOnly(untagged_only) => {
                self.set_list_filter(|dir| dir.set_untagged_only(untagged_only))
            }
            folder::Message::SetSubtitledOnly(subtitled_only) => {
                self.set_list_filter(|dir| dir.set_subtitled_only(subtitled_only))
            }
            folder::Message::SetCommentedOnly(commented_only) => {
                self.set_list_filter(|dir| dir.set_commented_only(commented_only))
            }
            folder::Message::SetMarkedOnly(marked_only) => {
                self.set_list_filter(|dir| dir.set_marked_only(marked_only))
            }
            folder::Message::SetNameFilter(query) => self.set_file_name_filter(query),
            folder::Message::ToggleFilterMenu => {
                self.filter_menu_open = !self.filter_menu_open;
                Task::none()
            }
            folder::Message::CloseFilterMenu => {
                self.filter_menu_open = false;
                Task::none()
            }
            folder::Message::ShowAll => {
                self.filter_menu_open = false;
                Task::batch(
                    [
                        folder::Message::SetNameFilter(String::new()),
                        folder::Message::SetUntaggedOnly(false),
                        folder::Message::SetSubtitledOnly(false),
                        folder::Message::SetCommentedOnly(false),
                        folder::Message::SetMarkedOnly(false),
                    ]
                    .map(|m| Task::done(Message::Folder(m))),
                )
            }
            // Intercepted by the app, which owns the windows; no-op here.
            folder::Message::OpenSettings => Task::none(),
            folder::Message::StartRename(index) => self.start_rename(index),
            folder::Message::OpenFileMenu(index) => {
                let file = self
                    .directory
                    .as_ref()
                    .and_then(|dir| dir.files_in_order().nth(index))
                    .map(|file| file.id());
                file.map_or_else(Task::none, |id| {
                    Task::done(Message::FileMenu(file_menu::Message::Open(id)))
                })
            }
            folder::Message::RenameInput(text) => {
                if let Some(rename) = self.inline_rename.as_mut() {
                    rename.text = text;
                    rename.error = None;
                }
                Task::none()
            }
            folder::Message::SubmitRename => self.submit_rename(),
            folder::Message::SetBatchMode(on) => {
                if !on {
                    self.select_anchor = None;
                }
                // The open file starts checked: it is usually the one to act on.
                let open = self
                    .directory
                    .as_ref()
                    .and_then(|d| d.selected_file())
                    .map(|f| f.id());
                let activated = self.handle_batch(batch::Message::SetActive(on));
                match open {
                    Some(id) if on => Task::batch([
                        activated,
                        self.handle_batch(batch::Message::CheckAll(vec![id])),
                    ]),
                    _ => activated,
                }
            }
            folder::Message::ToggleChecked(id) => {
                Task::done(Message::Batch(batch::Message::Toggle(id)))
            }
            folder::Message::ToggleAllChecked => {
                let listed = self.listed_ids();
                let all_checked =
                    !listed.is_empty() && listed.iter().all(|id| self.batch.is_checked(*id));
                let msg = if all_checked {
                    batch::Message::CheckNone
                } else {
                    batch::Message::CheckAll(listed)
                };
                Task::done(Message::Batch(msg))
            }
            folder::Message::InvertChecks => {
                Task::done(Message::Batch(batch::Message::Invert(self.listed_ids())))
            }
        }
    }

    /// Switch fullscreen on or off (only when a video is shown). The view builds the lists anew
    /// then, at offset 0, so the offsets they had are carried to a task that puts them back.
    fn set_fullscreen(&mut self, on: bool) -> Task<Message> {
        // Fullscreen shows no list to go with an open one.
        let _ = self.recent_folders.update(recent_folders::Message::Close);
        if on && !self.media_viewer.is_previewable() {
            return Task::none();
        }
        self.media_fullscreen = on;
        if !self.media_viewer.is_previewable() {
            return Task::none();
        }
        let restore = Task::done(self.restore_lists_message());
        if !on {
            return restore;
        }
        // The fields under the video stay in the layout: one that kept the keys would take
        // Space and every letter typed in fullscreen, out of sight (#585). The comment's
        // typing so far is its own undo step, as when the box loses the keys any other way.
        self.end_comment_session();
        self.file_workspace.set_comment_focused(false);
        self.notes_focused = false;
        // A rename left open would hold `[`, `]` and the first Esc out of sight: drop it, as
        // Esc does.
        self.inline_rename = None;
        let unfocus = iced::advanced::widget::operate(
            iced::advanced::widget::operation::focusable::unfocus::<()>(),
        )
        .map(|()| Message::Noop);
        Task::batch([restore, unfocus])
    }

    /// The task message that puts the lists back at the offsets they have now.
    fn restore_lists_message(&self) -> Message {
        Message::RestoreListScrolls {
            markers_y: self.markers.scroll_y(),
            cues_y: self.media_viewer.cue_scroll_y(),
        }
    }

    /// Open the in-place rename editor on the row at `index` (selecting that file first when
    /// needed), with the name before the extension selected, as Windows Explorer does.
    fn start_rename(&mut self, index: usize) -> Task<Message> {
        // The double-click's held button now belongs to the editor's text, not to a drag.
        self.drag_out.release();
        let Some(dir) = self.directory.as_ref() else {
            return Task::none();
        };
        let Some(file) = dir.files_in_order().nth(index) else {
            return Task::none();
        };
        let id = file.id();
        let name = file
            .file_path()
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or_default()
            .to_string();
        let stem_chars = name
            .rfind('.')
            .map_or(name.as_str(), |dot| &name[..dot])
            .chars()
            .count();
        let select = if dir.selected_index() == Some(index) {
            Task::none()
        } else {
            self.select_file_at(index)
        };
        self.inline_rename = Some(folder::InlineRename {
            id,
            text: name,
            error: None,
        });
        let input = iced::widget::Id::from(folder::FOLDER_RENAME_INPUT_ID);
        self.end_comment_session();
        self.file_workspace.set_comment_focused(false);
        Task::batch([
            select,
            operation::focus(input.clone()),
            operation::select_range(input, 0, stem_chars),
        ])
    }

    /// Rename the file being edited in place to the typed name. A refused name keeps the
    /// editor open with the reason. The new name goes through the workspace like any other
    /// edit of the open file, so tags, in/out points, comment and sidecars stay consistent.
    fn submit_rename(&mut self) -> Task<Message> {
        let Some(rename) = self.inline_rename.clone() else {
            return Task::none();
        };
        let Some(file) = self
            .directory
            .as_ref()
            .and_then(|d| d.file_by_id(rename.id))
            .cloned()
        else {
            self.inline_rename = None;
            return Task::none();
        };
        // The editor only opens on the open file; anything else is a stale editor.
        let Some((_, current)) = self.file_workspace.get_snapshot().filter(|_| {
            self.file_workspace
                .file()
                .is_some_and(|f| f.id() == rename.id)
        }) else {
            self.inline_rename = None;
            return Task::none();
        };
        let current_name = file
            .file_path()
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or_default();
        let typed = rename.text.trim();
        if typed == current_name {
            self.inline_rename = None;
            return Task::none();
        }

        // The markers stay in the tag list: `reinitialize_tags_from_snapshot` keeps them.
        let mut snapshot = FileSnapshot::parse(typed);
        // The comment and in/out points are never part of the name: renaming keeps them.
        snapshot.take_comment_and_points(&current);
        let folder = file
            .file_path()
            .parent()
            .map(|p| p.to_path_buf())
            .unwrap_or_default();
        // The save writes the typed name as typed (`file_name_to_save`, #642), so that is the
        // name to check, not the one built from its parts (#647).
        let checked = check_new_file_name(&folder, current_name, typed);
        if let Err(reason) = checked {
            if let Some(rename) = self.inline_rename.as_mut() {
                rename.error = Some(reason);
            }
            return Task::none();
        }

        self.inline_rename = None;
        self.history.push(Box::new(RenameFileCommand {
            snapshot_before: current,
            snapshot_after: snapshot.clone(),
        }));
        self.file_workspace
            .reinitialize_tags_from_snapshot(snapshot);
        // Same-file refresh: persists the workspace snapshot (renaming on disk) without
        // reopening the media unless it must unload first.
        Task::done(Message::FileOpened(file))
    }

    /// Turn a list filter (untagged, subtitles, comments) on or off. The list changes shape,
    /// so bring the selected file back into view (it stays listed even when it does not match).
    fn set_list_filter(&mut self, apply: impl FnOnce(&mut Directory)) -> Task<Message> {
        let Some(dir) = self.directory.as_mut() else {
            return Task::none();
        };
        apply(dir);
        Task::done(Message::ScrollFolderListToSelected)
    }

    /// Narrow the file list by name. Like the untagged filter, the selected file stays listed,
    /// so the cursor keeps pointing at a real row while the query is being typed.
    fn set_file_name_filter(&mut self, query: String) -> Task<Message> {
        let Some(dir) = self.directory.as_mut() else {
            return Task::none();
        };
        dir.set_name_filter(query);
        Task::done(Message::ScrollFolderListToSelected)
    }

    fn select_file_at(&mut self, index: usize) -> Task<Message> {
        let Some(file) = self
            .directory
            .as_mut()
            .and_then(|dir| dir.select_index(index))
        else {
            self.pending_to_file_id = None;
            return Task::none();
        };
        self.pending_to_file_id = Some(file.id());
        Task::done(Message::FileOpened(file))
    }

    /// A file row was clicked: a plain click selects it alone and may start a drag out, as
    /// before; Ctrl+click or Shift+click instead build a multi-selection out of batch mode's
    /// checked set (see `ctrl_click_select`/`shift_click_select`). Either way the clicked file
    /// opens in the viewer, same as a plain click — it stays the file tags/comment edit.
    fn select_file_on_click(&mut self, index: usize) -> Task<Message> {
        if self.modifiers.shift() {
            return self.shift_click_select(index);
        }
        if self.modifiers.command() {
            return self.ctrl_click_select(index);
        }
        self.arm_drag_out(index);
        // The file open already stays as it is: opening it again reloads its video, so the two
        // clicks of a double-click (rename) would load it twice.
        if self.is_open_at(index) {
            return Task::none();
        }
        self.select_file_at(index)
    }

    /// Whether the file at `index` of the list is the one open in the file workspace.
    fn is_open_at(&self, index: usize) -> bool {
        let listed = self
            .directory
            .as_ref()
            .and_then(|dir| dir.files_in_order().nth(index))
            .map(|f| f.id());
        listed.is_some() && listed == self.file_workspace.file().map(|f| f.id())
    }

    /// Ctrl+click: with no multi-selection running yet, starts one with the previously open file
    /// plus the clicked one (just the clicked one when they are the same file); with one already
    /// running, toggles the clicked file in the checked set. Either way the clicked file becomes
    /// the anchor for the next Shift+click.
    fn ctrl_click_select(&mut self, index: usize) -> Task<Message> {
        let Some(dir) = self.directory.as_ref() else {
            return Task::none();
        };
        let Some(id) = dir.files_in_order().nth(index).map(|f| f.id()) else {
            return Task::none();
        };
        let previously_open = dir.selected_file().map(|f| f.id());
        let open = self.select_file_at(index);
        // The checks are locked while a job runs: the click only opens the clip.
        if self.batch.is_running() {
            return open;
        }
        let check = if self.batch.is_active() {
            self.handle_batch(batch::Message::Toggle(id))
        } else {
            let ids: Vec<FileId> = previously_open.into_iter().chain([id]).collect();
            self.handle_batch_many([
                batch::Message::SetActive(true),
                batch::Message::CheckAll(ids),
            ])
        };
        self.select_anchor = Some(id);
        Task::batch([open, check])
    }

    /// Shift+click: checks every file from the anchor (the last Ctrl-clicked file, or, when
    /// multi-selection has not started yet, the file open before this click) to the clicked one,
    /// inclusive, in the list's current order — replacing whatever was checked before. Does not
    /// move the anchor, so repeated Shift+clicks keep ranging from the same file.
    fn shift_click_select(&mut self, index: usize) -> Task<Message> {
        let Some(dir) = self.directory.as_ref() else {
            return Task::none();
        };
        let listed: Vec<FileId> = dir.files_in_order().map(|f| f.id()).collect();
        let Some(&clicked_id) = listed.get(index) else {
            return Task::none();
        };
        let anchor = self
            .select_anchor
            .or_else(|| dir.selected_file().map(|f| f.id()));
        let range: Vec<FileId> = match anchor.and_then(|a| listed.iter().position(|id| *id == a)) {
            // The anchor may no longer be listed under the current filter: fall back to just
            // the clicked file rather than ranging from a position that no longer means it.
            Some(anchor_index) => {
                let (lo, hi) = if anchor_index <= index {
                    (anchor_index, index)
                } else {
                    (index, anchor_index)
                };
                listed[lo..=hi].to_vec()
            }
            None => vec![clicked_id],
        };
        if self.select_anchor.is_none() {
            self.select_anchor = anchor.or(Some(clicked_id));
        }
        let open = self.select_file_at(index);
        if self.batch.is_running() {
            return open;
        }
        let check = self.handle_batch_many([
            batch::Message::SetActive(true),
            batch::Message::CheckNone,
            batch::Message::CheckAll(range),
        ]);
        Task::batch([open, check])
    }

    /// Apply several batch messages as one step, so the reads they trigger (AI/subtitle plans)
    /// run once for the result instead of once per message. `Run`/`Retry`/`OpenLog`/`OpenBilling`
    /// are `handle_batch`'s own special cases (starting a job, opening a file); never pass them
    /// here, or they reach `BatchState::update`, which does not handle them.
    fn handle_batch_many(
        &mut self,
        msgs: impl IntoIterator<Item = batch::Message>,
    ) -> Task<Message> {
        // Batch mode does not edit the open file, so its rename editor goes.
        self.inline_rename = None;
        for msg in msgs {
            self.batch.update(msg);
        }
        if !self.batch.is_active() {
            // Batch mode is off and its header is gone: the next header counts as grown by its
            // whole height, however batch mode comes back on (#694).
            self.folder_header_height = 0.0;
        }
        self.share_folder_tags();
        Task::batch([self.describe_ai_reads(), self.subtitle_reads()])
    }

    /// The arrow keys of the list step over the clip the job works on: `None` when the next clip
    /// is not it (the plain step), `Some(None)` when nothing lies beyond it, else the index to
    /// open instead.
    fn step_past_busy(&self, forward: bool) -> Option<Option<usize>> {
        let busy = self.busy_clip()?;
        let dir = self.directory.as_ref()?;
        let selected = dir
            .selected_file()
            .and_then(|selected| dir.files_in_order().position(|f| f.id() == selected.id()))?;
        let at = |index: Option<usize>| index.and_then(|i| dir.files_in_order().nth(i));
        let near = if forward {
            selected.checked_add(1)
        } else {
            selected.checked_sub(1)
        };
        if at(near)?.id() != busy {
            return None;
        }
        let far = near.and_then(|n| {
            if forward {
                n.checked_add(1)
            } else {
                n.checked_sub(1)
            }
        });
        Some(at(far).map(|_| far.unwrap_or_default()))
    }

    /// Open the clip at `index` as the arrow keys do, and bring its row into view.
    fn step_to(&mut self, index: usize) -> Task<Message> {
        Task::batch([
            self.select_file_at(index),
            Task::done(Message::ScrollFolderListToSelected),
        ])
    }

    fn select_previous(&mut self) -> Task<Message> {
        if let Some(over) = self.step_past_busy(false) {
            return over.map_or_else(Task::none, |index| self.step_to(index));
        }
        let Some(file) = self
            .directory
            .as_mut()
            .and_then(|dir| dir.select_previous())
        else {
            self.pending_to_file_id = None;
            return Task::none();
        };
        self.pending_to_file_id = Some(file.id());
        Task::batch([
            Task::done(Message::FileOpened(file)),
            Task::done(Message::ScrollFolderListToSelected),
        ])
    }

    fn select_next(&mut self) -> Task<Message> {
        if let Some(over) = self.step_past_busy(true) {
            return over.map_or_else(Task::none, |index| self.step_to(index));
        }
        let Some(file) = self.directory.as_mut().and_then(|dir| dir.select_next()) else {
            self.pending_to_file_id = None;
            return Task::none();
        };
        self.pending_to_file_id = Some(file.id());
        Task::batch([
            Task::done(Message::FileOpened(file)),
            Task::done(Message::ScrollFolderListToSelected),
        ])
    }

    /// A change to the folder's tag list that its tag file did not take (a write-protected card,
    /// a read-only share, a mistake in the file): it lasts only until the folder is opened again,
    /// so say so (#633).
    fn tags_not_saved(&self) -> Task<Message> {
        Self::long_notice(fl!("tags-not-saved", why = self.why_tags_not_saved()))
    }

    /// Why the tag file of the open folder did not take a change, for a note (#824).
    fn why_tags_not_saved(&self) -> String {
        tag_file_refused_because(self.directory.as_ref().map(|d| d.path()))
    }

    /// The note for a stored tag that could not be checked: its name cannot be in a file name
    /// (#421), from before such names were refused. It says what to do, so it stays long.
    fn tag_not_usable(&self, id: frename_core::TagId) -> Task<Message> {
        let name = self
            .file_workspace
            .tag_list()
            .get_tag(id)
            .map(|t| t.tag().to_string())
            .unwrap_or_default();
        Self::long_notice(fl!("tag-not-usable", tag = name))
    }

    /// `then` when the tag search has the keys, else nothing: for a shortcut that a text field
    /// took, which only the tag search shares with it (#480).
    fn if_tag_search_has_the_keys(then: Message) -> Task<Message> {
        operation::is_focused(iced::widget::Id::from(SEARCH_BAR_INPUT_ID)).map(move |searching| {
            if searching {
                then.clone()
            } else {
                Message::Noop
            }
        })
    }

    /// `Shift+Space`: toggles the tag under the tag cursor, then lets the search bar go.
    fn toggle_selected_tag(&mut self) -> Task<Message> {
        self.end_comment_session();
        // If search bar had focus, it may have inserted a space; strip it so Space doesn't add to the filter.
        let filter = self.file_workspace.tag_list().filter_query();
        if filter.ends_with(' ') {
            let trimmed = filter.trim_end();
            self.file_workspace.set_tag_filter(trimmed.to_string());
        }
        // Decide which tag to toggle:
        // - If selected tag is visible → toggle it (keep selection).
        // - Otherwise → toggle the first visible tag and move selection to it.
        let filtered = self
            .file_workspace
            .tag_list()
            .filtered_display_tag_ids()
            .to_vec();
        let selected_visible = self.visible_selected_tag();
        let id_to_toggle = selected_visible.or_else(|| filtered.first().copied());
        let mut notice = Task::none();
        if let Some(id) = id_to_toggle {
            let was_checked = self
                .file_workspace
                .tag_list()
                .get_tag(id)
                .is_some_and(|t| t.is_checked());
            if self.file_workspace.toggle_tag_by_id(id) {
                self.history.push(Box::new(ToggleTagCommand::new(
                    self.file_workspace.tag_list(),
                    id,
                    was_checked,
                )));
            } else {
                notice = self.tag_not_usable(id);
            }
            if selected_visible.is_none() {
                self.tag_panel.set_selected(Some(id));
            }
        }
        // The tag search kept the keys after typing: Ctrl+C, Delete, the arrows and
        // Space would go to its text. Let go of them (typing a letter takes them back).
        // Only the search bar: the rename field, the comment box and the marker fields
        // are typed in on purpose.
        let unfocus = iced::advanced::widget::operate(unfocus_only(iced::widget::Id::from(
            SEARCH_BAR_INPUT_ID,
        )))
        .map(|()| Message::Noop);
        Task::batch([notice, unfocus])
    }

    fn handle_tag_panel(&mut self, msg: tag_panel::Message) -> Task<Message> {
        // A change to the tags is its own undo step: what was typed in the comment box so far
        // is one before it (#479). Not for layout or hover messages, which come while typing.
        if matches!(
            msg,
            tag_panel::Message::CreateTag(_)
                | tag_panel::Message::ToggleTag(_)
                | tag_panel::Message::DeleteTag(_)
                | tag_panel::Message::SaveTag(_)
                | tag_panel::Message::ToggleStar(_)
                | tag_panel::Message::DragEnded
        ) {
            self.end_comment_session();
        }
        // Capture drag state before update() clears it on DragEnded.
        let drag_on_end = if let tag_panel::Message::DragEnded = &msg {
            Some((
                self.tag_panel.dragging_tag_id(),
                self.tag_panel.drop_target_index(),
            ))
        } else {
            None
        };
        self.tag_panel.update(&msg, self.file_workspace.tag_list());
        match msg {
            tag_panel::Message::SetFilter(query) => {
                self.file_workspace.set_tag_filter(query);
                // Do not clamp selection: keep the selected tag even when it becomes hidden by the
                // filter. Space will then toggle the first visible tag and move selection there.
                Task::done(Message::ScrollTagListToSelection)
            }
            tag_panel::Message::CreateTag(name) => {
                let name = name.trim().to_string();
                if !name.is_empty() {
                    match self.file_workspace.create_and_save_new_tag(name.clone()) {
                        Ok(id) => {
                            let color_index = self
                                .file_workspace
                                .tag_list()
                                .get_tag(id)
                                .map_or(0, |t| t.color_index());
                            self.history.push(Box::new(CreateTagCommand {
                                tag_id: id,
                                tag_name: name,
                                color_index,
                            }));
                            self.tag_panel.set_selected(Some(id));
                            self.clamp_selection_to_filtered();
                            return Task::done(Message::ScrollTagListToSelection);
                        }
                        Err(e) => {
                            log::error!("Failed to create tag: {}", e);
                            // A name that exists (a second click on Create) is not a refused save.
                            let exists = e
                                .downcast_ref::<std::io::Error>()
                                .is_some_and(|e| e.kind() == std::io::ErrorKind::AlreadyExists);
                            if !exists {
                                return self.tags_not_saved();
                            }
                        }
                    }
                }
                Task::none()
            }
            tag_panel::Message::TagListScrolled {
                scroll_y,
                viewport_height,
            } => {
                self.tag_list_scroll_y = Some(scroll_y);
                self.tag_list_viewport_height = Some(viewport_height);
                Task::none()
            }
            tag_panel::Message::ToggleTag(id) => {
                let was_checked = self
                    .file_workspace
                    .tag_list()
                    .get_tag(id)
                    .is_some_and(|t| t.is_checked());
                self.tag_panel.set_selected(Some(id));
                if !self.file_workspace.toggle_tag_by_id(id) {
                    return self.tag_not_usable(id);
                }
                self.history.push(Box::new(ToggleTagCommand::new(
                    self.file_workspace.tag_list(),
                    id,
                    was_checked,
                )));
                Task::none()
            }
            tag_panel::Message::SelectLeft => {
                self.move_selection_left();
                Task::done(Message::ScrollTagListToSelection)
            }
            tag_panel::Message::SelectRight => {
                self.move_selection_right();
                Task::done(Message::ScrollTagListToSelection)
            }
            tag_panel::Message::SelectUp => {
                self.move_selection_up();
                Task::done(Message::ScrollTagListToSelection)
            }
            tag_panel::Message::SelectDown => {
                self.move_selection_down();
                Task::done(Message::ScrollTagListToSelection)
            }
            tag_panel::Message::ToggleSelectedTag => {
                // A file name being typed keeps the keys: Shift+Space at a space of "USA Today"
                // must not toggle a tag. A rename open on another row does not hold the key,
                // so the focus of its field decides (as for `GoToStartWhileTyping`).
                if self.inline_rename.is_none() {
                    return self.toggle_selected_tag();
                }
                iced::widget::operation::is_focused(iced::widget::Id::from(
                    folder::FOLDER_RENAME_INPUT_ID,
                ))
                .map(|renaming| {
                    if renaming {
                        Message::Noop
                    } else {
                        Message::ToggleSelectedTagUnlessRenaming
                    }
                })
            }
            tag_panel::Message::DeleteTag(id) => {
                // Find the deleted tag's position in the filtered list before removal.
                let filtered_before = self
                    .file_workspace
                    .tag_list()
                    .filtered_display_tag_ids()
                    .to_vec();
                let deleted_pos = filtered_before.iter().position(|&fid| fid == id);

                let delete_data = self.file_workspace.tag_list().capture_delete_data(id);
                if let Err(e) = self.file_workspace.remove_stored_tag_by_id(id) {
                    log::error!("Failed to delete tag: {}", e);
                    return self.tags_not_saved();
                }
                if let Some((
                    name,
                    color,
                    was_stored,
                    was_starred,
                    was_checked,
                    sort_order,
                    selected_order,
                )) = delete_data
                {
                    self.history.push(Box::new(DeleteTagCommand {
                        tag_id: id,
                        tag_name: name,
                        color_index: color,
                        was_stored,
                        was_starred,
                        was_checked,
                        sort_order,
                        selected_order,
                    }));
                }

                // Select the neighbor: left (or first if deleted was first).
                if let Some(pos) = deleted_pos {
                    let filtered_after = self
                        .file_workspace
                        .tag_list()
                        .filtered_display_tag_ids()
                        .to_vec();
                    let new_i = if pos == 0 { 0 } else { pos - 1 };
                    self.tag_panel
                        .set_selected(filtered_after.get(new_i).copied());
                } else {
                    self.clamp_selection_to_filtered();
                }
                Task::none()
            }
            tag_panel::Message::DeleteSelectedTag => {
                if let Some(id) = self.visible_selected_tag() {
                    self.handle_tag_panel(tag_panel::Message::DeleteTag(id))
                } else {
                    Task::none()
                }
            }
            tag_panel::Message::SaveTag(id) => {
                match self.file_workspace.save_tag(id) {
                    Err(e) => {
                        log::error!("Failed to save tag to store: {}", e);
                        return self.tags_not_saved();
                    }
                    // Already saved: nothing changed, so there is nothing to undo.
                    Ok(false) => {}
                    Ok(true) => {
                        let color_index = self
                            .file_workspace
                            .tag_list()
                            .get_tag(id)
                            .map_or(0, |t| t.color_index());
                        self.history.push(Box::new(SaveTagCommand {
                            tag_id: id,
                            color_index,
                        }));
                    }
                }
                Task::none()
            }
            tag_panel::Message::ToggleStar(id) => {
                let was_starred = self
                    .file_workspace
                    .tag_list()
                    .get_tag(id)
                    .is_some_and(|t| t.is_starred());
                let result = if was_starred {
                    self.file_workspace.unstar_tag(id)
                } else {
                    self.file_workspace.star_tag(id)
                };
                match result {
                    Ok(()) => self.history.push(Box::new(StarTagCommand {
                        tag_id: id,
                        was_starred,
                    })),
                    Err(e) => {
                        log::error!("Failed to toggle star: {}", e);
                        return self.tags_not_saved();
                    }
                }
                Task::none()
            }
            tag_panel::Message::DragStarted(_) | tag_panel::Message::DragHoverCursor { .. } => {
                Task::none()
            }
            tag_panel::Message::DragEnded => {
                if let Some((Some(did), Some(display_idx))) = drag_on_end {
                    let tag_list = self.file_workspace.tag_list();
                    let display_ids = tag_list.filtered_display_tag_ids().to_vec();
                    // Map display index → checked index: count checked tags before display_idx.
                    let checked_idx = display_ids
                        .iter()
                        .take(display_idx)
                        .filter(|&&id| tag_list.get_tag(id).is_some_and(|t| t.is_checked()))
                        .count();
                    let from_index = self.file_workspace.tag_list().checked_index_of(did);
                    let saved = self.file_workspace.reorder_tag_to_index(did, checked_idx);
                    let to_index = self.file_workspace.tag_list().checked_index_of(did);
                    if let Some((fi, ti)) = from_index.zip(to_index).filter(|(f, t)| f != t) {
                        self.history.push(Box::new(ReorderTagCommand::new(
                            self.file_workspace.tag_list(),
                            did,
                            fi,
                            ti,
                        )));
                    }
                    if !saved {
                        return self.tags_not_saved();
                    }
                }
                Task::none()
            }
            tag_panel::Message::PanelBounds { .. } => Task::none(),
        }
    }

    fn handle_file_name_panel(&mut self, msg: file_name_panel::Message) -> Task<Message> {
        // As in `handle_tag_panel` (#479).
        if matches!(
            msg,
            file_name_panel::Message::RemoveTag(_)
                | file_name_panel::Message::ClearSegmentStart
                | file_name_panel::Message::ClearSegmentEnd
                | file_name_panel::Message::DragEnded
        ) {
            self.end_comment_session();
        }
        if let file_name_panel::Message::OpenFileMenu = msg {
            return self.file_workspace.file().map_or_else(Task::none, |file| {
                Task::done(Message::FileMenu(file_menu::Message::Open(file.id())))
            });
        }
        if let file_name_panel::Message::RemoveTag(id) = msg {
            let was_checked = self
                .file_workspace
                .tag_list()
                .get_tag(id)
                .is_some_and(|t| t.is_checked());
            if was_checked {
                self.file_workspace.toggle_tag_by_id(id);
                self.history.push(Box::new(ToggleTagCommand::new(
                    self.file_workspace.tag_list(),
                    id,
                    was_checked,
                )));
            }
            return Task::none();
        }
        if let file_name_panel::Message::ClearSegmentStart = msg {
            let old_secs = self.file_workspace.segment_start_secs();
            // Already clear (a second click before the × went away): no undo step (#392).
            if old_secs.is_none() {
                return Task::none();
            }
            self.file_workspace.set_segment_start_secs(None);
            self.history.push(Box::new(SetSegmentStartCommand {
                old_secs,
                new_secs: None,
            }));
            return Task::none();
        }
        if let file_name_panel::Message::ClearSegmentEnd = msg {
            let old_secs = self.file_workspace.segment_end_secs();
            // Already clear (a second click before the × went away): no undo step (#392).
            if old_secs.is_none() {
                return Task::none();
            }
            self.file_workspace.set_segment_end_secs(None);
            self.history.push(Box::new(SetSegmentEndCommand {
                old_secs,
                new_secs: None,
            }));
            return Task::none();
        }
        if let file_name_panel::Message::ApplySuggestedInOut = msg {
            return self.apply_suggested_in_out();
        }
        let suggested = file_name_panel::pending_tag_suggestions(self.file_workspace.tag_list());
        let add = match &msg {
            file_name_panel::Message::AddSuggestedTag(name) => Some(vec![name.clone()]),
            file_name_panel::Message::AddFirstSuggestedTag => {
                Some(suggested.iter().take(1).map(|t| t.name.clone()).collect())
            }
            file_name_panel::Message::AddAllSuggestedTags => {
                Some(suggested.iter().map(|t| t.name.clone()).collect())
            }
            _ => None,
        };
        if let Some(names) = add {
            return self.add_suggested_tags(&names);
        }
        let (dragged_id, drop_index) = if let file_name_panel::Message::DragEnded = &msg {
            (
                self.file_name_panel.dragging_tag_id(),
                self.file_name_panel.drop_target_index(),
            )
        } else {
            (None, None)
        };
        self.file_name_panel
            .update(msg, self.file_workspace.tag_list());
        let mut notice = Task::none();
        if let Some(id) = self.file_name_panel.take_dropped_dragged_tag_id() {
            let was_checked = self
                .file_workspace
                .tag_list()
                .get_tag(id)
                .is_some_and(|t| t.is_checked());
            if self.file_workspace.toggle_tag_by_id(id) {
                self.history.push(Box::new(ToggleTagCommand::new(
                    self.file_workspace.tag_list(),
                    id,
                    was_checked,
                )));
            } else {
                notice = self.tag_not_usable(id);
            }
        } else if let (Some(did), Some(idx)) = (dragged_id, drop_index) {
            let from_index = self.file_workspace.tag_list().checked_index_of(did);
            if !self.file_workspace.reorder_tag_to_index(did, idx) {
                notice = self.tags_not_saved();
            }
            // A click, or a drop past the end of the last chip, moves nothing: no undo step,
            // and Redo stays. The step records where the chip really ended up.
            let to_index = self.file_workspace.tag_list().checked_index_of(did);
            if let Some((fi, ti)) = from_index.zip(to_index).filter(|(f, t)| f != t) {
                self.history.push(Box::new(ReorderTagCommand::new(
                    self.file_workspace.tag_list(),
                    did,
                    fi,
                    ti,
                )));
            }
        }
        notice
    }

    /// The comment box lost the keys (or the file is about to change): what was typed in it
    /// since it got them is one undo step. Also called before any other change that records its
    /// own step while the box may still have the keys (`[`, `]`, a tag, a marker…), before that
    /// change is made: the comment step holds the whole clip, so it must end first, or undoing it
    /// would take the other change back too (#479). The next letter typed starts a new step.
    fn end_comment_session(&mut self) {
        let Some(snapshot_before) = self.comment_session.take() else {
            return;
        };
        let Some((_, snapshot_after)) = self.file_workspace.get_snapshot() else {
            return;
        };
        if snapshot_before.comment() != snapshot_after.comment() {
            self.history.push(Box::new(SetCommentCommand {
                snapshot_before,
                snapshot_after,
            }));
        }
    }

    fn handle_sync_panel(&mut self, msg: sync_panel::Message) -> Task<Message> {
        self.end_comment_session();
        let before = self.file_workspace.tag_list().order_state();
        let mut changed = true;
        let mut notice = Task::none();
        match msg {
            sync_panel::Message::SyncUp => {
                if let Err(e) = self.file_workspace.sync_selected_to_display() {
                    log::error!("SyncUp failed: {}", e);
                    changed = false;
                    notice = self.tags_not_saved();
                } else {
                    self.file_workspace.tag_list_mut().set_sync_locked(true);
                }
            }
            sync_panel::Message::SyncDown => {
                self.file_workspace.sync_display_to_selected();
                self.file_workspace.tag_list_mut().set_sync_locked(true);
            }
            sync_panel::Message::ToggleLock => {
                let tl = self.file_workspace.tag_list_mut();
                tl.set_sync_locked(!tl.sync_locked());
            }
        }
        let after = self.file_workspace.tag_list().order_state();
        if changed && !before.same_as(&after) {
            self.history
                .push(Box::new(SyncTagOrderCommand { before, after }));
        }
        notice
    }

    fn perform_undo(&mut self) -> Task<Message> {
        self.end_comment_session();
        // A redo waits for the video to let go (#602): the step on top is still that one.
        if !self.history.can_undo() || self.directory.is_none() || self.redo_after_unload {
            return Task::none();
        }
        let turns_a_video = self.history.undo_turns_a_video();
        let moved_a_tag = self.history.undo_moves_a_tag();
        let order_was_unsaved = self.file_workspace.tag_list().order_unsaved();
        let switches_file = self.history.undo_switches_file();
        let markers_only = self.history.undo_edits_open_video() && !turns_a_video;
        let leaves_unsaved = self
            .directory
            .as_ref()
            .and_then(|dir| self.history.undo_leaves_unsaved(dir));
        // Inner block: limits the lifetime of dir/tl borrows so we can use self after.
        let result: Result<(), UndoError> = {
            let dir = self.directory.as_mut().expect("checked above");
            let tl = self.file_workspace.tag_list_mut();
            let mut ctx = UndoContext {
                directory: dir,
                tag_list: tl,
            };
            self.history.undo(&mut ctx)
        };
        // The clip comes back with the edits it was left with. Those that are not on disk now
        // open as unsaved, and the journal keeps them (#611).
        if result.is_ok() {
            let back = switches_file
                .then(|| self.directory.as_ref()?.selected_file())
                .flatten()
                .map(File::id)
                .filter(|id| self.points_not_written.contains(id));
            self.unsaved_after_undo.extend(leaves_unsaved.or(back));
        }
        self.after_undo_redo(
            result,
            UndoKind {
                turns_a_video,
                markers_only,
                moved_a_tag,
                order_was_unsaved,
            },
            switches_file.then(|| fl!("undo-back-on-clip")),
        )
    }

    fn perform_redo(&mut self) -> Task<Message> {
        if !self.history.can_redo() || self.directory.is_none() || self.redo_after_unload {
            return Task::none();
        }
        // Redoing a move renames the clip left, which an undo of it opened again: on Windows the
        // player holds that file, so the step waits for the video to let go (#602).
        if self.history.redo_renames_file() && self.media_viewer.needs_unload_before_rename() {
            // A save of the clip left may still wait for its video: a second unload would go
            // into the reopen of this clip, and that save's unload would drop the redo anyway.
            if !self.pending_file_updates.is_empty() {
                return Task::none();
            }
            self.redo_after_unload = true;
            return Task::done(Message::MediaViewer(media_viewer::Message::Unload));
        }
        self.redo_now()
    }

    /// Open the selected clip's video, after an unload that left the player empty (#602, #760).
    fn open_selected_video(&mut self) -> Task<Message> {
        let Some(file) = self
            .directory
            .as_ref()
            .and_then(|d| d.selected_file())
            .cloned()
        else {
            return Task::none();
        };
        self.media_viewer.open(&file).map(Message::MediaViewer)
    }

    fn redo_now(&mut self) -> Task<Message> {
        let turns_a_video = self.history.redo_turns_a_video();
        let moved_a_tag = self.history.redo_moves_a_tag();
        let order_was_unsaved = self.file_workspace.tag_list().order_unsaved();
        let switches_file = self.history.redo_switches_file();
        let markers_only = self.history.redo_edits_open_video() && !turns_a_video;
        if let Some((id, edits)) = self.file_workspace.get_snapshot() {
            let edits = self.with_markers_in_comment(id, edits);
            self.history.redo_leaves(id, &edits);
        }
        let result: Result<(), UndoError> = {
            let dir = self.directory.as_mut().expect("checked above");
            let tl = self.file_workspace.tag_list_mut();
            let mut ctx = UndoContext {
                directory: dir,
                tag_list: tl,
            };
            self.history.redo(&mut ctx)
        };
        self.after_undo_redo(
            result,
            UndoKind {
                turns_a_video,
                markers_only,
                moved_a_tag,
                order_was_unsaved,
            },
            switches_file.then(|| fl!("redo-on-clip")),
        )
    }

    /// Refresh after an undo or redo step, or say why it failed. A step that turned a video
    /// reopens it when it is the one shown. A step that moved to another file says so with
    /// `file_notice`, so a stack shared by all files does not look like an undo that did nothing.
    fn after_undo_redo(
        &mut self,
        result: Result<(), UndoError>,
        kind: UndoKind,
        file_notice: Option<String>,
    ) -> Task<Message> {
        let UndoKind {
            turns_a_video,
            markers_only,
            moved_a_tag,
            order_was_unsaved,
        } = kind;
        let tag_list = self.file_workspace.tag_list();
        let order_refused = moved_a_tag && tag_list.order_refused()
            || !order_was_unsaved && tag_list.order_unsaved();
        self.file_workspace.sync_comment_editor();
        let comment_write = if result.is_ok() {
            self.write_markers_to_comment_now()
        } else {
            Task::none()
        };
        let task = match result {
            Ok(()) if file_notice.is_some() => Task::batch([
                self.refresh_after_undo_redo(),
                Self::notice(&file_notice.unwrap_or_default()),
            ]),
            // A turn changes no tags, name or selection, so the open file needs no refresh; one
            // would unload the video to save it while the reopen below is still opening it.
            Ok(()) if turns_a_video => self.follow_rotation(),
            // Markers live in the workspace already: a refresh would save the open clip, which
            // unloads the video to do so, and the player would reload (#304).
            Ok(()) if markers_only => Task::none(),
            // The order changed in the list, but the tag file did not take it: say so (#755, #761).
            Ok(()) if order_refused => {
                Task::batch([self.refresh_after_undo_redo(), self.tags_not_saved()])
            }
            Ok(()) => self.refresh_after_undo_redo(),
            Err(e) => {
                log::warn!("Undo/redo failed: {}", e);
                self.undo_failed_notice(&e)
            }
        };
        Task::batch([task, comment_write])
    }

    fn refresh_after_undo_redo(&self) -> Task<Message> {
        let file = self
            .directory
            .as_ref()
            .and_then(|d| d.selected_file())
            .cloned();
        match file {
            Some(f) => Task::done(Message::FileOpened(f)),
            None => Task::none(),
        }
    }

    /// The selected tag when the grid shows it. A tag search keeps a selection it hides (the
    /// editor may clear the search and come back to it), but Delete and Enter must not act on a
    /// tag nobody can see (#620).
    fn visible_selected_tag(&self) -> Option<frename_core::TagId> {
        let tag_list = self.file_workspace.tag_list();
        self.tag_panel
            .selected_tag_id()
            .filter(|id| tag_list.filtered_display_tag_ids().contains(id))
    }

    /// Clear selection if the selected tag is not in the current filtered list (selection must be visible).
    fn clamp_selection_to_filtered(&mut self) {
        if self.visible_selected_tag().is_none() && self.tag_panel.selected_tag_id().is_some() {
            self.tag_panel.set_selected(None);
        }
    }

    /// Left: move by -1, wrap last→first.
    fn move_selection_left(&mut self) {
        let filtered = self
            .file_workspace
            .tag_list()
            .filtered_display_tag_ids()
            .to_vec();
        if filtered.is_empty() {
            self.tag_panel.set_selected(None);
            return;
        }
        let cur = self
            .tag_panel
            .selected_tag_id()
            .and_then(|id| filtered.iter().position(|&fid| fid == id));
        let new_i = match cur {
            None | Some(0) => filtered.len() - 1,
            Some(i) => i - 1,
        };
        self.tag_panel.set_selected(filtered.get(new_i).copied());
    }

    /// Right: move by +1, wrap last→first.
    fn move_selection_right(&mut self) {
        let filtered = self
            .file_workspace
            .tag_list()
            .filtered_display_tag_ids()
            .to_vec();
        if filtered.is_empty() {
            self.tag_panel.set_selected(None);
            return;
        }
        let last = filtered.len() - 1;
        let cur = self
            .tag_panel
            .selected_tag_id()
            .and_then(|id| filtered.iter().position(|&fid| fid == id));
        let new_i = match cur {
            None => 0,
            Some(i) if i >= last => 0,
            Some(i) => i + 1,
        };
        self.tag_panel.set_selected(filtered.get(new_i).copied());
    }

    /// Up: one row up in the grid as it is drawn (its groups start rows of their own); the top
    /// row wraps to the last.
    fn move_selection_up(&mut self) {
        self.move_selection_by_row(Shape::up);
    }

    /// Down: one row down; the last row wraps to the top.
    fn move_selection_down(&mut self) {
        self.move_selection_by_row(Shape::down);
    }

    /// Move the tag cursor to the tag `step` finds from it in the grid's shape; with no cursor,
    /// to the first tag.
    fn move_selection_by_row(&mut self, step: fn(&Shape, usize) -> Option<usize>) {
        let tag_list = self.file_workspace.tag_list();
        let filtered = tag_list.filtered_display_tag_ids().to_vec();
        if filtered.is_empty() {
            self.tag_panel.set_selected(None);
            return;
        }
        let shape = Shape::of(tag_list, self.tag_panel.cols() as usize);
        let cur = self
            .tag_panel
            .selected_tag_id()
            .and_then(|id| filtered.iter().position(|&fid| fid == id));
        let new_i = cur.and_then(|i| step(&shape, i)).unwrap_or(0);
        self.tag_panel.set_selected(filtered.get(new_i).copied());
    }

    /// Scroll the tag list so the selected row is in view (scroll-into-view: only when selection would leave viewport).
    /// Uses tag panel row_height and cols so list (1 col) and grid (N cols) both work.
    /// When we haven't received on_scroll yet, use panel bounds height as viewport and assume scroll_y = 0.
    fn scroll_tag_list_to_selection(&self) -> Task<Message> {
        let selected_id = match self.tag_panel.selected_tag_id() {
            Some(id) => id,
            None => return Task::none(),
        };
        let tag_list = self.file_workspace.tag_list();
        let filtered = tag_list.filtered_display_tag_ids();
        let flat_index = match filtered.iter().position(|&id| id == selected_id) {
            Some(i) => i,
            None => return Task::none(),
        };
        let shape = Shape::of(tag_list, self.tag_panel.cols() as usize);
        let row_extent = self
            .tag_panel
            .row_content_height()
            .unwrap_or(self.tag_panel.row_height());
        let row_top = shape.row_top(shape.position(flat_index).0);
        let row_bottom = row_top + row_extent;

        let (current, vh) = match (
            self.tag_list_scroll_y,
            self.tag_list_viewport_height,
            self.tag_panel.panel_bounds(),
        ) {
            (Some(y), Some(h), _) => (y, h),
            (y_opt, _, Some(bounds)) => {
                let vh = self.tag_list_viewport_height.unwrap_or(bounds.height);
                let current = y_opt.unwrap_or(0.0);
                (current, vh)
            }
            _ => return Task::none(),
        };

        let target_y = if row_top < current {
            row_top
        } else if row_bottom > current + vh {
            (row_bottom - vh).max(0.0)
        } else {
            return Task::none();
        };

        let offset = iced::widget::scrollable::AbsoluteOffset {
            x: None,
            y: Some(target_y),
        };
        let scroll_op = operation::scroll_to(iced::widget::Id::new(TAG_LIST_SCROLLABLE_ID), offset)
            .map(|_: ()| Message::Noop);
        Task::batch([
            scroll_op,
            Task::done(Message::TagListScrollAdjusted(target_y)),
        ])
    }

    /// Where the file list must scroll to show the open file whole, or `None` when it shows.
    fn folder_scroll_target(&self) -> Option<f32> {
        let index = self.directory.as_ref()?.selected_index()?;
        let row_top = (index as f32) * folder::FOLDER_ROW_HEIGHT;
        let row_bottom = row_top + folder::FOLDER_ROW_HEIGHT;

        let current = self.folder_scroll_y.unwrap_or(0.0);
        let vh = self.folder_viewport_height.unwrap_or(f32::MAX);

        if row_top < current {
            Some(row_top)
        } else if row_bottom > current + vh {
            Some((row_bottom - vh).max(0.0))
        } else {
            None
        }
    }

    fn scroll_folder_list_to_selected(&self) -> Task<Message> {
        match self.folder_scroll_target() {
            Some(target_y) => self.scroll_folder_list_to(target_y),
            None => Task::none(),
        }
    }

    /// The batch header under the list was laid out `height` high: if it came or grew over the
    /// open file, which showed whole before, show it again; the rows stay where they are
    /// otherwise (#682, #694). The list's own height came in its report just before.
    fn batch_header_laid_out(&mut self, height: f32) -> Task<Message> {
        let grew = height - self.folder_header_height;
        self.folder_header_height = height;
        if !self.batch.is_active() || grew <= 0.0 {
            return Task::none();
        }
        let index = self.directory.as_ref().and_then(|d| d.selected_index());
        let target = index
            .zip(self.folder_viewport_height)
            .and_then(|(index, viewport)| {
                folder::header_reveal::target(
                    index as f32 * folder::FOLDER_ROW_HEIGHT,
                    folder::FOLDER_ROW_HEIGHT,
                    self.folder_scroll_y.unwrap_or(0.0),
                    viewport,
                    grew,
                )
            });
        match target {
            Some(target_y) => self.scroll_folder_list_to(target_y),
            None => Task::none(),
        }
    }

    fn scroll_folder_list_to(&self, target_y: f32) -> Task<Message> {
        let offset = iced::widget::scrollable::AbsoluteOffset {
            x: None,
            y: Some(target_y),
        };
        Task::batch([
            operation::scroll_to(
                iced::widget::Id::new(folder::FOLDER_LIST_SCROLLABLE_ID),
                offset,
            )
            .map(|_: ()| Message::Noop),
            Task::done(Message::FolderListScrollAdjusted(target_y)),
        ])
    }

    /// `main_window` is where the video keys count (not the settings window).
    pub fn subscription(&self, main_window: iced::window::Id) -> Subscription<Message> {
        // The spinner only turns while something waits (rows loading their comments, a folder
        // opening, a job's file in work, a marker being described), so an idle list does not
        // redraw.
        let loading_comments = self
            .directory
            .as_ref()
            .is_some_and(|d| d.loading_comment_count() > 0);
        let spinner = if loading_comments
            || self.loading
            || self.batch.is_running()
            || self.markers.any_describing()
            || self.batch.is_waiting_for_markers()
        {
            iced::time::every(crate::ui::tokens::SPINNER_TICK).map(|_| Message::SpinnerTick)
        } else {
            Subscription::none()
        };
        // A running AI job tells how far its file is from another thread: redraw to show it.
        let job_progress = if self.batch.is_running()
            && self.batch.job_action() == Some(batch::Action::DescribeAi)
        {
            iced::time::every(std::time::Duration::from_millis(200)).map(|_| Message::Noop)
        } else {
            Subscription::none()
        };
        // The recovery journal follows the open clip's edits, a second after they change.
        let journal = if self.file_workspace.file().is_some() {
            iced::time::every(std::time::Duration::from_secs(1)).map(|_| Message::JournalTick)
        } else {
            Subscription::none()
        };
        Subscription::batch([
            journal,
            self.media_viewer
                .subscription(main_window)
                .map(Message::MediaViewer),
            iced::event::listen_with(focus_may_move),
            job_progress,
            self.file_name_panel
                .subscription()
                .map(Message::FileNamePanel),
            self.tag_panel.subscription().map(Message::TagPanel),
            spinner,
            self.drag_out.subscription().map(Message::DragOut),
        ])
    }

    /// Frame of the loading spinner in the folder list.
    pub fn spinner_frame(&self) -> usize {
        self.spinner_frame
    }

    /// Batch mode: checked files, the chosen action and its job.
    pub fn batch(&self) -> &BatchState {
        &self.batch
    }

    /// Whether a batch job is running or waiting to start; closing the app must wait for it.
    pub fn is_batch_running(&self) -> bool {
        self.batch.is_running()
    }

    /// Whether a batch job runs, or has ended and its `BatchFinished` is still on the way.
    pub fn batch_end_is_due(&self) -> bool {
        self.batch.is_running() || self.batch_end_pending
    }

    /// Currently selected file (from directory selection).
    pub fn current_file(&self) -> Option<&File> {
        self.directory.as_ref().and_then(|d| d.selected_file())
    }

    /// The file being renamed in place in the folder list, if any.
    /// Whether the file list's filter menu is open.
    pub fn filter_menu_open(&self) -> bool {
        self.filter_menu_open
    }

    pub fn inline_rename(&self) -> Option<&folder::InlineRename> {
        self.inline_rename.as_ref()
    }

    pub fn directory(&self) -> Option<&Directory> {
        self.directory.as_ref()
    }

    pub fn is_loading(&self) -> bool {
        self.loading
    }

    /// File workspace: current file and its tag selection (for rename panel). Use this for display and tag toggles.
    pub fn file_workspace(&self) -> &FileWorkspace<FolderTagStore> {
        &self.file_workspace
    }

    /// True when tags have been copied (internal clipboard has data); used to decide whether
    /// Ctrl+V in the search bar should paste tags or pass through to text input.
    pub fn has_copied_tags(&self) -> bool {
        self.copied_tags.is_some()
    }

    pub fn has_previous_next(&self) -> (bool, bool) {
        // Steps are off while another folder opens (`held_while_opening_folder`).
        if self.opening_folder() {
            return (false, false);
        }
        self.directory
            .as_ref()
            .map(|d| d.has_previous_next())
            .unwrap_or((false, false))
    }

    pub fn media_viewer(&self) -> &MediaViewerState {
        &self.media_viewer
    }

    /// True when the media viewer is in fullscreen mode (F5).
    pub fn media_fullscreen(&self) -> bool {
        self.media_fullscreen
    }

    /// True when the tag search and grid are not drawn: the video is fullscreen (F5), or ⛶ gave
    /// the open clip's comment box the whole panel (with no clip open the grid shows anyway).
    fn tag_panel_hidden(&self) -> bool {
        self.media_fullscreen
            || (self.file_workspace.comment_expanded() && self.file_workspace.file().is_some())
    }

    /// True when a video is active and must be unloaded before rename or close.
    pub fn needs_media_unload(&self) -> bool {
        self.media_viewer.needs_unload_before_rename()
    }

    /// Save the open file's live edits before the window closes, so tags, comment and in/out
    /// set on the last clip of the session are not lost when the user closes frename without
    /// switching files or folders first. If the video needs unloading before the resulting
    /// rename, the save is deferred: the caller must still trigger the unload (`needs_media_unload`
    /// says whether to) and `on_media_unloaded` flushes it once that finishes.
    pub fn flush_open_file(&mut self) -> Task<Message> {
        // Set regardless of whether there is anything new to save below: an earlier deferred
        // save (from a file switch that hasn't unloaded yet) must not reopen the video once
        // `on_media_unloaded` runs — the window is closing.
        self.closing = true;
        let _ = self.flush_ai_notes(); // No note: the window is going away.
        self.pending_file_updates
            .extend(self.file_workspace.get_snapshot());
        if self.media_viewer.needs_unload_before_rename() {
            Task::none()
        } else {
            // The window closes at once, so a save that waited for the video is done here too: the
            // `Unloaded` it waited for can still be on its way.
            self.apply_pending_file_updates()
        }
    }

    /// Test helper: inject a pending deferred rename as if media is locked.
    /// Only available in test builds.
    #[cfg(test)]
    pub fn inject_pending_rename(&mut self, id: FileId, snapshot: FileSnapshot) {
        self.pending_file_updates.push((id, snapshot));
    }

    /// Test helper: check whether a deferred rename is pending.
    #[cfg(test)]
    pub fn has_pending_rename(&self) -> bool {
        !self.pending_file_updates.is_empty()
    }

    /// Test helper: the media viewer, to stand in for a real video.
    #[cfg(test)]
    pub fn media_viewer_mut(&mut self) -> &mut MediaViewerState {
        &mut self.media_viewer
    }

    /// The search over the side list: its text and whether its bar is open.
    pub fn side_search(&self) -> &crate::features::media_viewer::video::SideSearch {
        &self.side_search
    }

    /// State of the marker list (open row, color picker).
    pub fn markers(&self) -> &MarkersState {
        &self.markers
    }

    /// Markers whose write failed, by file; the folder list marks those files.
    pub fn unsaved_markers(&self) -> &HashMap<FileId, Vec<Marker>> {
        &self.unsaved_markers
    }

    pub fn tag_panel(&self) -> &TagPanelState {
        &self.tag_panel
    }

    pub fn file_name_panel(&self) -> &FileNamePanelState {
        &self.file_name_panel
    }

    /// The folders opened recently.
    pub fn recent_folders(&self) -> &RecentFoldersState {
        &self.recent_folders
    }

    /// The file context menu.
    pub fn file_menu(&self) -> &FileMenuState {
        &self.file_menu
    }

    pub fn sync_locked(&self) -> bool {
        self.file_workspace.tag_list().sync_locked()
    }

    pub fn left_width(&self) -> f32 {
        self.left_width
    }

    pub fn folder_width(&self) -> f32 {
        self.folder_width
    }
}

/// Why the tag file of `folder` did not take a change, as a note says it: a mistake from an edit by
/// hand is the editor's to fix, and has nothing to do with a file in use (#824).
fn tag_file_refused_because(folder: Option<&std::path::Path>) -> String {
    if folder.is_some_and(FolderTagStore::has_a_mistake) {
        fl!("tag-file-has-a-mistake")
    } else {
        fl!("tag-file-not-writable")
    }
}

/// The file name of `path` for a note, at most 40 characters as the reader sees them
/// (grapheme clusters, so a flag or an emoji sequence stays whole, #568): a longer one keeps its
/// start and its end around "…" (#416: the names that lose a comment are the longest).
fn short_file_name(path: &std::path::Path) -> String {
    use unicode_segmentation::UnicodeSegmentation;
    const MAX: usize = 40;
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let clusters: Vec<&str> = name.graphemes(true).collect();
    if clusters.len() <= MAX {
        return name;
    }
    let head = clusters[..MAX / 2].concat();
    let tail = clusters[clusters.len() - (MAX / 2 - 1)..].concat();
    format!("{head}…{tail}")
}

/// Why `typed` cannot replace `current` as a file name in `folder`, if it cannot. A rename
/// on Windows replaces an existing file of the same name, so a clash must be refused here.
fn check_new_file_name(
    folder: &std::path::Path,
    current: &str,
    typed: &str,
) -> Result<(), folder::RenameProblem> {
    if typed.is_empty() {
        return Err(folder::RenameProblem::Empty);
    }
    if frename_core::has_forbidden_file_name_char(typed) {
        return Err(folder::RenameProblem::BadCharacter);
    }
    if typed.ends_with('.') || typed.ends_with(' ') {
        return Err(folder::RenameProblem::Trailing);
    }
    // A change of case only is the same file on Windows, not a clash.
    if !typed.eq_ignore_ascii_case(current) && folder.join(typed).exists() {
        return Err(folder::RenameProblem::Exists);
    }
    Ok(())
}

/// Open `target` with the app the system uses for it (a text editor for the log, the browser
/// for a web address).
pub(crate) fn open_in_default_app(target: impl AsRef<std::ffi::OsStr>) {
    let target = target.as_ref();
    #[cfg(windows)]
    let result = std::process::Command::new("explorer").arg(target).spawn();
    #[cfg(not(windows))]
    let result = std::process::Command::new("xdg-open").arg(target).spawn();
    if let Err(e) = result {
        log::warn!("could not open {target:?}: {e}");
    }
}

/// A mouse press, Tab or Esc may move the keys into or out of the comment box: ask where they
/// are then, so the box's edge shows its focus (the edge is drawn outside the editor, which
/// scrolls inside it).
fn focus_may_move(
    event: iced::Event,
    _status: iced::event::Status,
    _window: iced::window::Id,
) -> Option<Message> {
    use iced::keyboard::{key::Named, Key};
    match event {
        iced::Event::Mouse(iced::mouse::Event::ButtonPressed(_)) => {
            Some(Message::CheckCommentFocus)
        }
        iced::Event::Keyboard(iced::keyboard::Event::KeyPressed {
            key: Key::Named(Named::Tab | Named::Escape),
            ..
        }) => Some(Message::CheckCommentFocus),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::SystemTime;

    use frename_core::{
        AppDatabase, AppStateStore, File, FileId, FileSnapshot, FolderTagStore, Initializable,
        LoggingAppStateStore,
    };
    use iced::keyboard::Modifiers;

    use super::{
        keep_or_send, Directory, FolderWorkspace, ItemResult, ItemStatus, Message, LINE_FIELDS,
        WRITING_FIELDS,
    };
    use crate::features::{batch, folder, recent_folders, tag_panel};

    #[test]
    fn saved_column_widths_are_kept_within_their_limits() {
        use crate::ui::tokens::{FILE_LIST_MAX_WIDTH, FILE_LIST_MIN_WIDTH, VIDEO_MIN_WIDTH};
        assert_eq!(
            super::column_widths(150.0, 120.0),
            (VIDEO_MIN_WIDTH, FILE_LIST_MIN_WIDTH)
        );
        assert_eq!(
            super::column_widths(500.0, 900.0),
            (500.0, FILE_LIST_MAX_WIDTH)
        );
        assert_eq!(super::column_widths(640.0, 300.0), (640.0, 300.0));
    }

    /// Lands the rescan a reopen of `clip` in `test_dir` started (`open_file` → `save_then_scan`):
    /// the video lets go if the scan waits for it, the folder comes in with that clip as its
    /// target, and the clip opens.
    fn land_rescan(workspace: &mut FolderWorkspace, test_dir: &TestDirectory, clip: &Path) {
        if workspace.pending_scan.is_some() {
            let _ = workspace.update(Message::MediaViewer(
                crate::features::media_viewer::Message::Unloaded,
            ));
        }
        let _ = workspace.update(Message::FolderLoaded {
            directory: test_dir.directory(),
            target_file: Some(clip.to_path_buf()),
        });
        flush_file_opened(workspace);
    }

    /// Simulates the iced runtime processing a FileOpened task: directory already has selection, so send FileOpened(selected_file).
    fn flush_file_opened(workspace: &mut FolderWorkspace) {
        if let Some(file) = workspace
            .directory()
            .and_then(|d| d.selected_file())
            .cloned()
        {
            let _ = workspace.update(Message::FileOpened(file));
        }
    }

    /// Test fixture: a directory with a given number of files. Use in folder workspace tests.
    ///
    /// The folder is created on disk, because opening it writes the folder's tag file. Fields are
    /// cloned rather than moved out so the fixture stays alive to delete the folder afterwards.
    pub struct TestDirectory {
        directory: Directory,
        path: PathBuf,
        /// The folder's own database, closed when the test ends; `None` when it shares the app
        /// database.
        own_db: Option<AppDatabase>,
    }

    impl TestDirectory {
        /// The folder's store is its own database file inside the test folder, so tests running
        /// at the same time never share session or tag-store rows (#107).
        pub fn new(file_count: usize) -> Self {
            let path = unique_test_folder();
            let db = AppDatabase::with_path(path.join("app.db"));
            Self::with_store(file_count, db.clone(), path, Some(db))
        }

        /// Like [`TestDirectory::new`], but the folder's store is the app database the player
        /// writes playback positions to, for a test that needs a rename to move one.
        pub fn sharing_app_database(file_count: usize) -> Self {
            Self::with_store(file_count, AppDatabase::new(), unique_test_folder(), None)
        }

        fn with_store(
            file_count: usize,
            db: AppDatabase,
            path: PathBuf,
            own_db: Option<AppDatabase>,
        ) -> Self {
            // Code under test also writes to the app database (playback positions, panel
            // widths); migrate it as `main` does at startup.
            LoggingAppStateStore::new(AppDatabase::new())
                .initialize()
                .unwrap();
            std::fs::create_dir_all(&path).expect("create test folder");
            let files: Vec<File> = (0..file_count)
                .map(|i| {
                    File::from_path(path.join(format!("file_{}.mp4", i)), SystemTime::UNIX_EPOCH)
                })
                .collect();
            let store = LoggingAppStateStore::new(db);
            store.initialize().unwrap();
            let directory = Directory::with_files(&path, files, store);
            Self {
                directory,
                path,
                own_db,
            }
        }

        /// The scanned directory, ready to hand to `Message::FolderLoaded`.
        pub fn directory(&self) -> Directory {
            self.directory.clone()
        }

        /// The file the workspace should open once the folder is loaded.
        pub fn target_file(&self) -> PathBuf {
            self.path.join("file_0.mp4")
        }

        /// The folder itself, for reading or seeding its `.frename` file directly.
        pub fn path(&self) -> &Path {
            &self.path
        }

        /// Path of a file in this folder, for asserting on renames.
        pub fn file_path(&self, name: &str) -> PathBuf {
            self.path.join(name)
        }
    }

    impl Drop for TestDirectory {
        fn drop(&mut self) {
            // Closed first, so SQLite lets go of the files and the folder can be removed whole.
            if let Some(db) = &self.own_db {
                db.close();
            }
            let _ = std::fs::remove_dir_all(&self.path);
        }
    }

    /// A workspace with an app database of its own, so tests running at the same time never
    /// share the last batch run, the panel widths or the recent folders, and none of them reads
    /// or writes the developer's `frename.db`.
    fn test_workspace() -> FolderWorkspace {
        FolderWorkspace::with_app_db(fresh_app_db())
    }

    /// A migrated app database in a folder of its own (swept like the test folders).
    fn fresh_app_db() -> AppDatabase {
        let dir = unique_test_folder();
        std::fs::create_dir_all(&dir).expect("create test folder");
        let db = AppDatabase::with_path(dir.join("workspace.db"));
        db.initialize().expect("migrate");
        db
    }

    /// A folder name no other test, and no concurrent test run, will pick.
    fn unique_test_folder() -> PathBuf {
        static COUNTER: AtomicUsize = AtomicUsize::new(0);
        static SWEPT: std::sync::Once = std::sync::Once::new();
        SWEPT.call_once(sweep_old_test_folders);
        let n = COUNTER.fetch_add(1, Ordering::Relaxed);
        let folder = std::env::temp_dir().join(format!("frename-test-{}-{n}", std::process::id()));
        // A folder an earlier run with this process id left under this name must not leak in.
        let _ = std::fs::remove_dir_all(&folder);
        folder
    }

    /// Removes `frename-test-*` leftovers of earlier test runs. Only ones untouched for an hour:
    /// another test run may be using newer ones right now.
    fn sweep_old_test_folders() {
        let Ok(entries) = std::fs::read_dir(std::env::temp_dir()) else {
            return;
        };
        let hour_ago = SystemTime::now() - std::time::Duration::from_secs(60 * 60);
        for entry in entries.flatten() {
            let is_ours = entry
                .file_name()
                .to_str()
                .is_some_and(|name| name.starts_with("frename-test-"));
            let old = entry
                .metadata()
                .and_then(|m| m.modified())
                .is_ok_and(|modified| modified < hour_ago);
            if is_ours && old {
                let path = entry.path();
                let _ = std::fs::remove_dir_all(&path).or_else(|_| std::fs::remove_file(&path));
            }
        }
    }

    /// Issue #107: a test's folder, its own database included, is gone when the test ends.
    #[test]
    fn a_test_folder_leaves_nothing_behind() {
        let test_dir = TestDirectory::new(1);
        let mut workspace = test_workspace();
        let _ = workspace.update(Message::FolderLoaded {
            directory: test_dir.directory(),
            target_file: Some(test_dir.target_file()),
        });
        flush_file_opened(&mut workspace);
        let path = test_dir.path().to_path_buf();
        assert!(path.join("app.db").exists(), "the folder's own database");

        drop(workspace);
        drop(test_dir);

        assert!(!path.exists(), "nothing left in temp");
    }

    #[test]
    fn open_folder_with_two_files_shows_two_in_folder_panel() {
        let test_dir = TestDirectory::new(2);
        let mut workspace = test_workspace();
        let _task = workspace.update(Message::FolderLoaded {
            directory: test_dir.directory(),
            target_file: Some(test_dir.target_file()),
        });
        flush_file_opened(&mut workspace);

        assert_eq!(
            workspace.directory().map(|d| d.files_in_order().count()),
            Some(2),
            "folder panel should show two files"
        );
    }

    /// Issue #98: opening a folder without a specific target file returns to the clip it last
    /// had open, stored in its own `.frename` file.
    #[test]
    fn opening_a_folder_with_no_target_selects_the_remembered_file() {
        let test_dir = TestDirectory::new(2);
        FolderTagStore::set_last_viewed(test_dir.path(), "file_1.mp4");
        let mut workspace = test_workspace();
        let _ = workspace.update(Message::FolderLoaded {
            directory: test_dir.directory(),
            target_file: None,
        });
        flush_file_opened(&mut workspace);
        assert_eq!(
            workspace
                .file_workspace()
                .file()
                .and_then(|f| f.file_path().file_name())
                .and_then(|n| n.to_str()),
            Some("file_1.mp4")
        );
    }

    /// Nothing remembered yet (a folder never opened before, or opened only before #98): the
    /// first file in the list opens, same as today's other folders.
    #[test]
    fn opening_a_folder_with_no_target_and_nothing_remembered_opens_the_first_file() {
        let test_dir = TestDirectory::new(2);
        let mut workspace = test_workspace();
        let _ = workspace.update(Message::FolderLoaded {
            directory: test_dir.directory(),
            target_file: None,
        });
        assert_eq!(
            workspace.directory().and_then(|d| d.selected_index()),
            Some(0)
        );
    }

    /// A specific file (a dropped file, "Open with") always wins over the remembered one.
    #[test]
    fn opening_a_specific_file_wins_over_the_remembered_one() {
        let test_dir = TestDirectory::new(2);
        FolderTagStore::set_last_viewed(test_dir.path(), "file_1.mp4");
        let mut workspace = test_workspace();
        let _ = workspace.update(Message::FolderLoaded {
            directory: test_dir.directory(),
            target_file: Some(test_dir.target_file()), // file_0.mp4
        });
        assert_eq!(
            workspace.directory().and_then(|d| d.selected_index()),
            Some(0)
        );
    }

    /// A specific target file that is gone (e.g. renamed since, including in the app-wide last
    /// session) falls back the same way an unset target does: by name without tags, then to the
    /// first file, rather than opening nothing.
    #[test]
    fn a_gone_specific_target_falls_back_like_an_unset_one() {
        let test_dir = TestDirectory::new(2);
        let mut workspace = test_workspace();
        let _ = workspace.update(Message::FolderLoaded {
            directory: test_dir.directory(),
            target_file: Some(test_dir.file_path("gone.mp4")),
        });
        assert_eq!(
            workspace.directory().and_then(|d| d.selected_index()),
            Some(0),
            "falls back to the first file"
        );
    }

    /// Leaving a file (switching to another one) remembers it as this folder's last viewed file.
    #[test]
    fn leaving_a_file_remembers_it_as_the_folder_s_last_viewed_file() {
        let test_dir = TestDirectory::new(2);
        let mut workspace = test_workspace();
        let _ = workspace.update(Message::FolderLoaded {
            directory: test_dir.directory(),
            target_file: Some(test_dir.target_file()), // file_0.mp4
        });
        flush_file_opened(&mut workspace);
        assert_eq!(
            FolderTagStore::get_last_viewed(test_dir.path()),
            "",
            "nothing remembered yet"
        );
        let file_0_id = file_id_at(&workspace, 0);

        let _ = workspace.update(Message::Folder(folder::Message::SelectFile(1)));
        flush_file_opened(&mut workspace);
        // Manually drive the FileUpdated that would fire from the iced runtime.
        let snapshot = FileSnapshot::new(Vec::<String>::new(), "file_0", ".mp4", "file_0.mp4");
        let _ = workspace.update(Message::FileUpdated {
            id: file_0_id,
            snapshot,
        });

        assert_eq!(
            FolderTagStore::get_last_viewed(test_dir.path()),
            "file_0.mp4"
        );
    }

    /// Issue #161: a clip left at 40 s and opened again looks up where it stopped, to continue
    /// there once it is open; one never played has nothing to continue.
    #[test]
    fn a_clip_opened_again_continues_where_playback_stopped() {
        use frename_core::AppStateStore;
        use std::time::Duration;
        let test_dir = TestDirectory::new(2);
        let mut workspace = test_workspace();
        let _ = workspace.update(Message::FolderLoaded {
            directory: test_dir.directory(),
            target_file: Some(test_dir.target_file()), // file_0.mp4
        });
        flush_file_opened(&mut workspace);
        assert_eq!(
            workspace.media_viewer().video_resume_lookup(),
            Some(None),
            "never played"
        );
        workspace
            .media_viewer_mut()
            .pretend_video_shown_at(Duration::from_secs(40));

        let _ = workspace.update(Message::Folder(folder::Message::SelectFile(1)));
        flush_file_opened(&mut workspace);
        assert_eq!(
            AppDatabase::new().get_playback_position(&test_dir.file_path("file_0.mp4")),
            Some(Duration::from_secs(40))
        );
        // file_1 played for a moment only: nothing worth continuing in it.
        workspace
            .media_viewer_mut()
            .pretend_video_shown_at(Duration::from_secs(1));

        let _ = workspace.update(Message::Folder(folder::Message::SelectFile(0)));
        flush_file_opened(&mut workspace);
        assert_eq!(
            workspace.media_viewer().video_resume_lookup(),
            Some(Some(Duration::from_secs(40)))
        );
        assert_eq!(
            AppDatabase::new().get_playback_position(&test_dir.file_path("file_1.mp4")),
            None
        );
    }

    /// Issue #161: the open clip saved in place under a new name (a tag toggled, its save
    /// waiting for the video to unload) reopens at the very moment it showed: no lookup, no
    /// 2 s lead, no note, and the moment kept follows the rename.
    #[test]
    fn the_open_clip_saved_under_a_new_name_reopens_at_the_same_moment() {
        use frename_core::AppStateStore;
        use std::time::Duration;
        let test_dir = TestDirectory::sharing_app_database(1);
        let mut workspace = test_workspace();
        let _ = workspace.update(Message::FolderLoaded {
            directory: test_dir.directory(),
            target_file: Some(test_dir.target_file()),
        });
        flush_file_opened(&mut workspace);
        workspace
            .media_viewer_mut()
            .pretend_video_shown_at(Duration::from_secs(40));
        let id = file_id_at(&workspace, 0);
        let tagged = FileSnapshot::new(vec!["pick".to_string()], "file_0", ".mp4", "file_0.mp4");
        workspace.inject_pending_rename(id, tagged);

        let _ = workspace.update(Message::MediaViewer(
            crate::features::media_viewer::Message::Unload,
        ));
        let _ = workspace.update(Message::MediaViewer(
            crate::features::media_viewer::Message::Unloaded,
        ));

        let renamed = test_dir.file_path("pick.file_0.mp4");
        assert_eq!(
            workspace
                .directory()
                .and_then(|d| d.file_by_id(id))
                .map(|f| f.file_path().to_path_buf()),
            Some(renamed.clone()),
            "saved under its new name"
        );
        assert_eq!(
            workspace.media_viewer().video_resume_lookup(),
            None,
            "no lookup"
        );
        assert_eq!(
            workspace.media_viewer().video_reopens_at(),
            Some(Duration::from_secs(40))
        );
        assert_eq!(workspace.media_viewer().notice(), None);
        assert_eq!(
            AppDatabase::new().get_playback_position(&renamed),
            Some(Duration::from_secs(40)),
            "the kept moment followed the rename"
        );
    }

    /// Issue #161: `Home` acts only on a video shown; with nothing shown it does nothing.
    #[test]
    fn home_acts_only_on_a_video_shown() {
        let test_dir = TestDirectory::new(1);
        let mut workspace = test_workspace();
        assert_eq!(
            workspace.update(Message::GoToStart).units(),
            0,
            "nothing shown"
        );
        let _ = workspace.update(Message::FolderLoaded {
            directory: test_dir.directory(),
            target_file: Some(test_dir.target_file()),
        });
        flush_file_opened(&mut workspace);
        assert_eq!(workspace.update(Message::GoToStart).units(), 1);
    }

    /// Issue #161 end to end through the workspace, on a real clip: a clip left at 10 s opens
    /// at 8 s once its video has loaded, with the note; `Home` goes to the start.
    #[cfg(any(target_os = "linux", windows))]
    #[test]
    fn a_clip_opens_where_playback_stopped_once_its_video_loads() {
        use crate::features::media_viewer::{self, video};
        use frename_core::AppStateStore;
        use std::time::Duration;
        let test_dir = TestDirectory::new(1);
        AppDatabase::new().set_playback_position(&test_dir.target_file(), Duration::from_secs(10));
        let mut workspace = test_workspace();
        let _ = workspace.update(Message::FolderLoaded {
            directory: test_dir.directory(),
            target_file: Some(test_dir.target_file()),
        });
        flush_file_opened(&mut workspace);

        let (clip, _) = video::real_clip();
        let generation = workspace.media_viewer().video_loads_started();
        let _ = workspace.update(Message::MediaViewer(media_viewer::Message::Video(
            video::video_loaded(clip, generation),
        )));
        assert_eq!(workspace.media_viewer().video_position_ms(), Some(8_000));
        assert!(workspace.media_viewer().resume_note_shown());

        // The task of `Home` is one message to the video; a test cannot run a task, so it is
        // delivered here.
        assert_eq!(workspace.update(Message::GoToStart).units(), 1);
        let _ = workspace.update(Message::MediaViewer(media_viewer::Message::Video(
            video::Message::GoToStart,
        )));
        assert_eq!(workspace.media_viewer().video_position_ms(), Some(0));
        assert_eq!(workspace.media_viewer().notice(), None);
    }

    /// Helper: get the FileId of the file at the given directory index.
    fn file_id_at(workspace: &FolderWorkspace, index: usize) -> FileId {
        workspace
            .directory()
            .and_then(|d| d.files_in_order().nth(index))
            .map(|f| f.id())
            .expect("file at index should exist")
    }

    #[test]
    fn a_click_on_the_open_file_does_not_open_it_again() {
        let test_dir = TestDirectory::new(2);
        let mut workspace = test_workspace();
        let _ = workspace.update(Message::FolderLoaded {
            directory: test_dir.directory(),
            target_file: Some(test_dir.target_file()),
        });
        flush_file_opened(&mut workspace);
        let open = workspace
            .directory()
            .and_then(|d| d.selected_index())
            .expect("a file is open");
        assert!(workspace.is_open_at(open));
        assert!(!workspace.is_open_at(1 - open));
    }

    #[test]
    fn tags_are_saved_after_selecting_another_file() {
        let test_dir = TestDirectory::new(2);
        let mut workspace = test_workspace();
        let _ = workspace.update(Message::FolderLoaded {
            directory: test_dir.directory(),
            target_file: Some(test_dir.target_file()),
        });
        flush_file_opened(&mut workspace);

        // Capture file_0's stable ID before any navigation.
        let file_0_id = file_id_at(&workspace, 0);

        let tag_name = "pick";
        let tag_list = workspace.file_workspace().tag_list();
        let tag_id = tag_list
            .filtered_display_tag_ids()
            .iter()
            .find(|id| {
                tag_list
                    .get_tag(**id)
                    .map(|t| t.tag() == tag_name)
                    .unwrap_or(false)
            })
            .copied()
            .expect("pick is a built-in tag");
        let _ = workspace.update(Message::TagPanel(tag_panel::Message::ToggleTag(tag_id)));

        let _ = workspace.update(Message::Folder(folder::Message::SelectFile(1)));
        flush_file_opened(&mut workspace);

        // Manually drive the FileUpdated that would fire from the iced runtime.
        let snapshot =
            FileSnapshot::new(vec![tag_name.to_string()], "file_0", ".mp4", "file_0.mp4");
        let _ = workspace.update(Message::FileUpdated {
            id: file_0_id,
            snapshot,
        });

        let _ = workspace.update(Message::Folder(folder::Message::SelectFile(0)));
        flush_file_opened(&mut workspace);

        assert!(
            workspace
                .file_workspace()
                .file()
                .unwrap()
                .snapshot()
                .has_tag(tag_name),
            "tags should be saved after selecting another file"
        );
    }

    #[test]
    fn pasting_tags_keeps_the_in_out_points() {
        let test_dir = TestDirectory::new(1);
        let mut workspace = test_workspace();
        let _ = workspace.update(Message::FolderLoaded {
            directory: test_dir.directory(),
            target_file: Some(test_dir.target_file()),
        });
        flush_file_opened(&mut workspace);
        let _ = workspace.update(Message::MediaViewer(
            crate::features::media_viewer::Message::SegmentStartMarked(3.0),
        ));
        let _ = workspace.update(Message::CopyTags);
        // A tag ticked after the copy, so the paste really changes the tags and rebuilds the
        // snapshot (a paste of the same tags changes nothing: #381).
        let tag_id = workspace
            .file_workspace()
            .tag_list()
            .filtered_display_tag_ids()[0];
        let _ = workspace.update(Message::TagPanel(tag_panel::Message::ToggleTag(tag_id)));
        let _ = workspace.update(Message::PasteTags);
        assert!(
            workspace
                .file_workspace()
                .tag_list()
                .get_tag(tag_id)
                .is_some_and(|t| !t.is_checked()),
            "the paste was a real one: the tag ticked after the copy is gone"
        );
        assert_eq!(
            workspace.file_workspace().segment_start_secs(),
            Some(3.0),
            "in/out points are not tags: a paste keeps them"
        );
    }

    /// #421: a tag stored before names were checked, that a file name cannot hold, is not put on
    /// the clip by a click; the refused click adds no undo step and keeps the redo stack, and the
    /// AI does not offer it as a chip that would do nothing.
    #[test]
    fn a_stored_tag_a_file_name_cannot_hold_is_refused_without_an_undo_step() {
        use crate::features::file_name_panel as panel;
        let test_dir = TestDirectory::new(1);
        std::fs::write(
            test_dir.path().join(".frename"),
            "version = 3\n\ntags = [\n  \
             { id = \"00000000-0000-0000-0000-0000000000a1\", name = \"v1.2\", color = 1 },\n  \
             { id = \"00000000-0000-0000-0000-0000000000a2\", name = \"pick\", color = 2 },\n]\n",
        )
        .unwrap();
        let mut workspace = test_workspace();
        let _ = workspace.update(Message::FolderLoaded {
            directory: test_dir.directory(),
            target_file: Some(test_dir.target_file()),
        });
        flush_file_opened(&mut workspace);
        let id = |w: &FolderWorkspace, name: &str| {
            w.file_workspace()
                .tag_list()
                .tag_id_by_name(name)
                .expect(name)
        };
        let checked = |w: &FolderWorkspace, name: &str| {
            let list = w.file_workspace().tag_list();
            list.get_tag(id(w, name))
                .is_some_and(|tag| tag.is_checked())
        };
        let (bad, pick) = (id(&workspace, "v1.2"), id(&workspace, "pick"));

        let _ = workspace.update(Message::TagPanel(tag_panel::Message::ToggleTag(pick)));
        let _ = workspace.update(Message::Undo);
        assert!(!checked(&workspace, "pick") && workspace.history.can_redo());

        let _ = workspace.update(Message::TagPanel(tag_panel::Message::ToggleTag(bad)));
        assert!(!checked(&workspace, "v1.2"), "the click is refused");
        assert!(
            workspace.history.can_redo(),
            "a refused click is no undo step"
        );
        let _ = workspace.update(Message::Redo);
        assert!(
            checked(&workspace, "pick"),
            "redo still puts the earlier tag back"
        );

        workspace
            .file_workspace
            .tag_list_mut()
            .set_comment("AI: A walk.\nSuggested tags: v1.2 (90%) · pick (50%)".to_string());
        let _ = workspace.update(Message::TagPanel(tag_panel::Message::ToggleTag(pick)));
        let offered: Vec<_> = panel::pending_tag_suggestions(workspace.file_workspace().tag_list())
            .into_iter()
            .map(|tag| tag.name)
            .collect();
        assert_eq!(
            offered,
            ["pick"],
            "the refused tag is not offered as a chip"
        );
    }

    /// Issue #173: the In/Out the AI suggests is set only when the editor applies it, as one
    /// undo step, and is no longer offered once the points match it.
    #[test]
    fn the_ai_suggested_tags_are_added_only_on_request_and_undone_in_one_step() {
        use crate::features::file_name_panel::{self as panel, Message as P};
        let test_dir = TestDirectory::new(1);
        let mut workspace = test_workspace();
        let _ = workspace.update(Message::FolderLoaded {
            directory: test_dir.directory(),
            target_file: Some(test_dir.target_file()),
        });
        flush_file_opened(&mut workspace);
        let list = workspace.file_workspace.tag_list_mut();
        for name in ["night", "beach"] {
            // A saved tag of the folder, not on this clip.
            list.set_checked_by_name(name, true);
            list.set_checked_by_name(name, false);
        }
        list.set_comment(
            "Mine\n\nAI: A walk.\nSuggested tags: night (90%) · beach (70%) · gone (50%)\n\
             Tag ideas: kayak race · beach"
                .to_string(),
        );
        let checked = |w: &FolderWorkspace, name: &str| {
            let list = w.file_workspace().tag_list();
            list.tag_id_by_name(name)
                .and_then(|id| list.get_tag(id))
                .is_some_and(|tag| tag.is_checked())
        };
        let offered = |w: &FolderWorkspace| {
            panel::pending_tag_suggestions(w.file_workspace().tag_list())
                .into_iter()
                .map(|tag| tag.name)
                .collect::<Vec<_>>()
        };
        assert_eq!(
            offered(&workspace),
            ["night", "beach"],
            "only the folder's tags, most likely first"
        );
        assert_eq!(
            panel::tag_ideas(workspace.file_workspace().tag_list()),
            ["kayak race"],
            "an idea the folder has as a tag is no idea any more"
        );
        assert!(!checked(&workspace, "night"), "nothing is added by itself");

        let _ = workspace.update(Message::FileNamePanel(P::AddFirstSuggestedTag));
        assert!(checked(&workspace, "night") && !checked(&workspace, "beach"));
        assert_eq!(
            offered(&workspace),
            ["beach"],
            "an added tag is not offered"
        );
        let _ = workspace.update(Message::Undo);
        assert!(!checked(&workspace, "night"));

        let _ = workspace.update(Message::FileNamePanel(P::AddAllSuggestedTags));
        assert!(checked(&workspace, "night") && checked(&workspace, "beach"));
        assert!(offered(&workspace).is_empty());
        let _ = workspace.update(Message::Undo);
        assert!(
            !checked(&workspace, "night") && !checked(&workspace, "beach"),
            "one undo takes both back"
        );
        let _ = workspace.update(Message::Redo);
        assert!(checked(&workspace, "night") && checked(&workspace, "beach"));
        let _ = workspace.update(Message::Undo);

        let _ = workspace.update(Message::FileNamePanel(P::AddSuggestedTag(
            "gone".to_string(),
        )));
        assert!(
            workspace
                .file_workspace()
                .tag_list()
                .tag_id_by_name("gone")
                .is_none(),
            "a tag the folder does not have is never made"
        );

        let _ = workspace.update(Message::Batch(batch::Message::SetActive(true)));
        let _ = workspace.update(Message::FileNamePanel(P::AddAllSuggestedTags));
        assert!(
            !checked(&workspace, "night"),
            "batch mode does not edit the open file"
        );
    }

    /// #839: a clip named with "Night" while the folder's tag is "night" has that tag: the AI's
    /// suggestion of it is not offered, and a tag the folder has is no idea, whatever the capitals.
    #[test]
    fn an_ai_tag_the_clip_has_in_other_capitals_is_not_offered() {
        use crate::features::file_name_panel::{self as panel, Message as P};
        let test_dir = TestDirectory::new(1);
        let mut workspace = test_workspace();
        let _ = workspace.update(Message::FolderLoaded {
            directory: test_dir.directory(),
            target_file: Some(test_dir.target_file()),
        });
        flush_file_opened(&mut workspace);
        let list = workspace.file_workspace.tag_list_mut();
        list.set_checked_by_name("night", true);
        list.set_checked_by_name("night", false);
        let mut snapshot = frename_core::FileSnapshot::parse("Night.clip.mp4");
        snapshot.set_comment(
            "AI: A walk.\nSuggested tags: night (90%)\nTag ideas: Night · kayak race".to_string(),
        );
        list.reinitialize_from_snapshot(snapshot);

        let list = workspace.file_workspace().tag_list();
        assert!(panel::pending_tag_suggestions(list).is_empty());
        assert_eq!(panel::tag_ideas(list), ["kayak race"]);
        for add in [
            P::AddFirstSuggestedTag,
            P::AddSuggestedTag("night".to_string()),
        ] {
            let _ = workspace.update(Message::FileNamePanel(add));
            assert_eq!(
                workspace.file_workspace().tag_list().file_snapshot().tags(),
                ["Night"],
                "no second one is added"
            );
        }
    }

    /// #845: a suggestion is about the folder's tag. The editor takes the clip's own "Night" off,
    /// so the clip has the tag no more, and the folder's "night" is offered at once.
    #[test]
    fn an_ai_tag_taken_off_in_other_capitals_is_offered_again() {
        use crate::features::file_name_panel::{self as panel, Message as P};
        let test_dir = TestDirectory::new(1);
        let mut workspace = test_workspace();
        let _ = workspace.update(Message::FolderLoaded {
            directory: test_dir.directory(),
            target_file: Some(test_dir.target_file()),
        });
        flush_file_opened(&mut workspace);
        let list = workspace.file_workspace.tag_list_mut();
        list.set_checked_by_name("night", true);
        list.set_checked_by_name("night", false);
        let mut snapshot = frename_core::FileSnapshot::parse("Night.clip.mp4");
        snapshot.set_comment("AI: A walk.\nSuggested tags: Night (90%)".to_string());
        list.reinitialize_from_snapshot(snapshot);
        let own = list.tag_id_by_name("Night").expect("the clip's own tag");

        let _ = workspace.update(Message::TagPanel(tag_panel::Message::ToggleTag(own)));
        let list = workspace.file_workspace().tag_list();
        assert!(list.file_snapshot().tags().is_empty(), "taken off");
        assert_eq!(panel::pending_tag_suggestions(list).len(), 1);

        let _ = workspace.update(Message::FileNamePanel(P::AddFirstSuggestedTag));
        assert_eq!(
            workspace.file_workspace().tag_list().file_snapshot().tags(),
            ["night"],
            "the folder's own spelling is added"
        );
    }

    /// #845: a folder can hold "Night" and "night" (made before #494). When the AI suggests both,
    /// one is offered, the more likely, and adding all adds one.
    #[test]
    fn an_ai_tag_suggested_in_two_spellings_is_offered_and_added_once() {
        use crate::features::file_name_panel::{self as panel, Message as P};
        let test_dir = TestDirectory::new(1);
        std::fs::write(
            test_dir.path().join(".frename"),
            "version = 3\n\ntags = [\n  \
             { id = \"00000000-0000-0000-0000-0000000000a1\", name = \"night\", color = 1 },\n  \
             { id = \"00000000-0000-0000-0000-0000000000a2\", name = \"Night\", color = 2 },\n  \
             { id = \"00000000-0000-0000-0000-0000000000a3\", name = \"beach\", color = 3 },\n]\n",
        )
        .unwrap();
        let mut workspace = test_workspace();
        let _ = workspace.update(Message::FolderLoaded {
            directory: test_dir.directory(),
            target_file: Some(test_dir.target_file()),
        });
        flush_file_opened(&mut workspace);
        workspace.file_workspace.tag_list_mut().set_comment(
            "AI: A walk.\nSuggested tags: Night (90%) · night (80%) · beach (50%)".to_string(),
        );

        let offered: Vec<_> = panel::pending_tag_suggestions(workspace.file_workspace().tag_list())
            .into_iter()
            .map(|tag| tag.name)
            .collect();
        assert_eq!(offered, ["Night", "beach"]);

        let _ = workspace.update(Message::FileNamePanel(P::AddAllSuggestedTags));
        let snapshot = workspace.file_workspace().tag_list().file_snapshot();
        let mut tags = snapshot.tags().to_vec();
        tags.sort();
        assert_eq!(tags, ["Night", "beach"]);
    }

    #[test]
    fn the_ai_suggested_in_out_is_applied_as_one_undo_step() {
        let test_dir = TestDirectory::new(1);
        let mut workspace = test_workspace();
        let _ = workspace.update(Message::FolderLoaded {
            directory: test_dir.directory(),
            target_file: Some(test_dir.target_file()),
        });
        flush_file_opened(&mut workspace);
        workspace
            .file_workspace
            .tag_list_mut()
            .set_comment("AI: A walk.\nSuggested In/Out: 00:00:03.200 – 00:00:11.800".to_string());
        let _ = workspace.update(Message::MediaViewer(
            crate::features::media_viewer::Message::SegmentStartMarked(1.0),
        ));
        let points = |w: &FolderWorkspace| {
            (
                w.file_workspace().segment_start_secs(),
                w.file_workspace().segment_end_secs(),
            )
        };
        assert_eq!(
            points(&workspace),
            (Some(1.0), None),
            "nothing set by itself"
        );
        assert!(crate::features::file_name_panel::suggested_in_out(
            workspace.file_workspace().tag_list()
        )
        .is_some());

        let _ = workspace.update(Message::FileNamePanel(
            crate::features::file_name_panel::Message::ApplySuggestedInOut,
        ));
        assert_eq!(points(&workspace), (Some(3.0), Some(12.0)));
        assert!(
            crate::features::file_name_panel::suggested_in_out(
                workspace.file_workspace().tag_list()
            )
            .is_none(),
            "applied: nothing left to offer"
        );

        let _ = workspace.update(Message::Undo);
        assert_eq!(
            points(&workspace),
            (Some(1.0), None),
            "one undo brings back both points"
        );
        let _ = workspace.update(Message::Redo);
        assert_eq!(points(&workspace), (Some(3.0), Some(12.0)));
    }

    /// Issue #83: pasting tags built a fresh snapshot and dropped the open file's comment,
    /// which then looked wiped in the comment box and the "commented" filter until the next save.
    #[test]
    fn pasting_tags_keeps_the_comment() {
        let test_dir = TestDirectory::new(1);
        let mut workspace = test_workspace();
        let _ = workspace.update(Message::FolderLoaded {
            directory: test_dir.directory(),
            target_file: Some(test_dir.target_file()),
        });
        flush_file_opened(&mut workspace);
        workspace
            .file_workspace
            .tag_list_mut()
            .set_comment("keep this note".to_string());
        let _ = workspace.update(Message::CopyTags);
        // A tag ticked after the copy, so the paste really changes the tags and rebuilds the
        // snapshot (a paste of the same tags changes nothing: #381).
        let tag_id = workspace
            .file_workspace()
            .tag_list()
            .filtered_display_tag_ids()[0];
        let _ = workspace.update(Message::TagPanel(tag_panel::Message::ToggleTag(tag_id)));
        let _ = workspace.update(Message::PasteTags);
        assert!(
            workspace
                .file_workspace()
                .tag_list()
                .get_tag(tag_id)
                .is_some_and(|t| !t.is_checked()),
            "the paste was a real one: the tag ticked after the copy is gone"
        );
        assert_eq!(
            workspace
                .file_workspace()
                .get_snapshot()
                .unwrap()
                .1
                .comment(),
            "keep this note",
            "the comment is not a tag: a paste keeps it"
        );
    }

    /// #811: a paste and a rename keep that the clip's comment could not be read, or the save
    /// would write the empty one over it.
    #[test]
    fn a_paste_and_a_rename_keep_what_was_not_read() {
        let test_dir = TestDirectory::new(1);
        let mut workspace = test_workspace();
        let _ = workspace.update(Message::FolderLoaded {
            directory: test_dir.directory(),
            target_file: Some(test_dir.target_file()),
        });
        flush_file_opened(&mut workspace);
        let unread = frename_core::Unread {
            comment: true,
            points: true,
            markers: true,
        };
        let snapshot = |workspace: &FolderWorkspace| {
            workspace.file_workspace().get_snapshot().expect("open").1
        };
        let mut not_read = snapshot(&workspace);
        not_read.set_unread(unread);
        workspace
            .file_workspace
            .reinitialize_tags_from_snapshot(not_read);

        workspace.copied_tags = Some(vec!["pick".to_string()]);
        let _ = workspace.update(Message::PasteTags);
        assert_eq!(snapshot(&workspace).tags(), ["pick"]);
        assert_eq!(snapshot(&workspace).unread(), unread, "pasted");

        let _ = workspace.update(Message::Folder(folder::Message::StartRename(0)));
        let _ = workspace.update(Message::Folder(folder::Message::RenameInput(
            "beach.mp4".to_string(),
        )));
        let _ = workspace.update(Message::Folder(folder::Message::SubmitRename));
        assert_eq!(snapshot(&workspace).name_without_extension(), "beach");
        assert_eq!(snapshot(&workspace).unread(), unread, "renamed");
    }

    /// #813: with markers kept in the comment, the open clip knows whether its video could be asked
    /// for some: a recovery must not take out what was never shown.
    #[test]
    fn a_clip_whose_video_cannot_be_read_has_its_markers_unread() {
        let _storage = comment_file_storage(frename_core::MarkerStorage::Comment);
        let markers_unread = |workspace: &FolderWorkspace| {
            let (_, open) = workspace.file_workspace().get_snapshot().expect("open");
            assert_eq!(open.markers(), Some(&[][..]));
            open.unread().markers
        };
        let test_dir = TestDirectory::new(1);
        // Not on disk, so nothing can be read from it.
        let mut workspace = test_workspace();
        let _ = workspace.update(Message::FolderLoaded {
            directory: test_dir.directory(),
            target_file: Some(test_dir.target_file()),
        });
        flush_file_opened(&mut workspace);
        assert!(markers_unread(&workspace));

        assert!(!markers_unread(&marker_workspace(&test_dir, 1)));
    }

    /// #811: a comment typed on a clip whose own could not be read goes below it, in the file and in
    /// the clip that stays open.
    #[test]
    fn a_comment_typed_over_an_unread_one_joins_it_in_the_open_clip() {
        let test_dir = TestDirectory::new(2);
        let mut workspace = test_workspace();
        let _ = workspace.update(Message::FolderLoaded {
            directory: test_dir.directory(),
            target_file: Some(test_dir.target_file()),
        });
        flush_file_opened(&mut workspace);
        let shown = |workspace: &FolderWorkspace| {
            let (_, snapshot) = workspace
                .file_workspace()
                .get_snapshot()
                .expect("open clip");
            snapshot
        };
        let mut held = shown(&workspace);
        held.set_comment("In the video".to_string());
        frename_core::FileTagger::save(&held, &test_dir.target_file());
        let id = file_id_at(&workspace, 0);
        let mut typed = shown(&workspace);
        typed.set_unread(frename_core::Unread {
            comment: true,
            points: true,
            markers: true,
        });
        typed.set_comment("Typed".to_string());
        workspace
            .file_workspace
            .reinitialize_tags_from_snapshot(typed.clone());

        // A save in place.
        let _ = workspace.update(Message::FileUpdated {
            id,
            snapshot: typed,
        });

        assert_eq!(shown(&workspace).comment(), "In the video\n\nTyped");
        let unread = shown(&workspace).unread();
        assert!(!unread.comment && !unread.points);
        let row = workspace
            .directory()
            .and_then(|dir| dir.file_by_id(id))
            .expect("row");
        assert_eq!(row.comment(), "In the video\n\nTyped");
        assert!(!workspace.open_file_unsaved(id));
    }

    /// #811: with markers kept in the comment, a clip whose comment could not be read shows none.
    /// Tagging it does not take that for deleted markers, nor for ones that were not saved.
    #[test]
    fn tagging_an_unread_clip_leaves_the_marker_lines_in_its_comment() {
        let _storage = frename_core::use_storage_on_this_thread(
            frename_core::MetadataStorage {
                comment: frename_core::CommentStorage::InVideo,
                in_out: frename_core::InOutStorage::InVideo,
            },
            frename_core::MarkerStorage::Comment,
        );
        let test_dir = TestDirectory::new(1);
        let mut workspace = marker_workspace(&test_dir, 1);
        let (id, shown) = workspace.file_workspace().get_snapshot().expect("open");
        let mut held = shown.clone();
        held.set_comment("Note\n0:01 — Goat".to_string());
        frename_core::FileTagger::save(&held, &test_dir.target_file());
        let mut tagged = shown;
        tagged.set_unread(frename_core::Unread {
            comment: true,
            points: true,
            markers: true,
        });
        tagged.set_tags(["pick"]);
        assert_eq!(tagged.markers(), Some(&[][..]));

        let _ = workspace.update(Message::FileUpdated {
            id,
            snapshot: tagged,
        });

        let row = workspace
            .directory()
            .and_then(|dir| dir.file_by_id(id))
            .expect("row");
        assert_eq!(row.comment(), "Note\n0:01 — Goat");
        assert!(!workspace.unsaved_markers.contains_key(&id));
    }

    /// When a video file is "loading" its GStreamer pipeline holds a file handle, so rename
    /// must be deferred.  Opening an .mp4 sets `video.loading = true`, which makes
    /// `needs_unload_before_rename()` return true on the next file switch — the rename is
    /// stored in `pending_file_updates` and only fires after `MediaViewer::Unloaded`.
    #[test]
    fn deferred_rename_fires_after_media_unloaded() {
        let test_dir = TestDirectory::new(2);
        let mut workspace = test_workspace();
        // Load folder; file_0 is selected and the video pipeline starts loading.
        let _ = workspace.update(Message::FolderLoaded {
            directory: test_dir.directory(),
            target_file: Some(test_dir.target_file()),
        });
        flush_file_opened(&mut workspace);
        // After opening file_0.mp4: video.loading = true → needs_unload_before_rename() = true.

        // Toggle a tag on file_0 so there is something to defer.
        let tag_list = workspace.file_workspace().tag_list();
        let tag_id = tag_list
            .filtered_display_tag_ids()
            .iter()
            .find(|id| {
                tag_list
                    .get_tag(**id)
                    .map(|t| t.tag() == "pick")
                    .unwrap_or(false)
            })
            .copied()
            .expect("pick is a built-in tag");
        let _ = workspace.update(Message::TagPanel(tag_panel::Message::ToggleTag(tag_id)));

        // Navigate to file_1; because media is "loading", rename is deferred.
        let _ = workspace.update(Message::Folder(folder::Message::SelectFile(1)));
        flush_file_opened(&mut workspace);

        // The rename of file_0 must now be pending.
        assert!(
            workspace.has_pending_rename(),
            "rename must be deferred while video is loading/active"
        );

        // on_media_unloaded consumes the pending snapshot and emits FileUpdated + open next.
        // In tests we drive these manually since there is no iced runtime.
        let _ = workspace.update(Message::MediaViewer(
            crate::features::media_viewer::Message::Unloaded,
        ));

        // Pending must now be consumed.
        assert!(
            !workspace.has_pending_rename(),
            "pending rename must be consumed after Unloaded"
        );

        // Drive the FileUpdated that on_media_unloaded emitted (manually re-emit here using the stable ID).
        let file_0_id = file_id_at(&workspace, 0);
        let _ = workspace.update(Message::FileUpdated {
            id: file_0_id,
            snapshot: frename_core::FileSnapshot::new(
                vec!["pick".to_string()],
                "file_0",
                ".mp4",
                "file_0.mp4",
            ),
        });

        // Navigate back to file_0 and verify its snapshot reflects the deferred rename.
        let _ = workspace.update(Message::Folder(folder::Message::SelectFile(0)));
        flush_file_opened(&mut workspace);

        assert!(
            workspace
                .file_workspace()
                .file()
                .unwrap()
                .snapshot()
                .has_tag("pick"),
            "pick tag must survive the deferred rename on file_0"
        );
    }

    /// When the pending rename is consumed by `on_media_unloaded`, the pending field is cleared
    /// so a second `Unloaded` event does not cause a double rename.
    #[test]
    fn pending_rename_is_consumed_on_media_unloaded() {
        let test_dir = TestDirectory::new(2);

        let mut workspace = test_workspace();
        let _ = workspace.update(Message::FolderLoaded {
            directory: test_dir.directory(),
            target_file: Some(test_dir.target_file()),
        });
        flush_file_opened(&mut workspace);
        // file_0.mp4 is loading → needs_unload_before_rename() = true.

        // Navigate to file_1; the rename of file_0 is deferred.
        let _ = workspace.update(Message::Folder(folder::Message::SelectFile(1)));
        flush_file_opened(&mut workspace);
        assert!(workspace.has_pending_rename(), "rename must be pending");

        // First Unloaded: consumes the pending.
        let _ = workspace.update(Message::MediaViewer(
            crate::features::media_viewer::Message::Unloaded,
        ));
        assert!(
            !workspace.has_pending_rename(),
            "pending must be None after Unloaded"
        );

        // Second Unloaded: must be a no-op (nothing to consume).
        let _ = workspace.update(Message::MediaViewer(
            crate::features::media_viewer::Message::Unloaded,
        ));
        assert!(
            !workspace.has_pending_rename(),
            "still None after second Unloaded"
        );
    }

    /// Regression test for issue #21: closing the window used to only unload the video and
    /// never save the open file's pending tags/comment/in-out, so the last clip of a session
    /// silently lost them. `flush_open_file` must capture them for save before the app decides
    /// whether to unload and close.
    #[test]
    fn closing_the_window_saves_the_open_files_pending_edits() {
        let test_dir = TestDirectory::new(1);
        let mut workspace = test_workspace();
        let _ = workspace.update(Message::FolderLoaded {
            directory: test_dir.directory(),
            target_file: Some(test_dir.target_file()),
        });
        flush_file_opened(&mut workspace);
        let file_0_id = file_id_at(&workspace, 0);
        // file_0.mp4 is "loading" → needs_unload_before_rename() = true, same as a real open file.

        let tag_list = workspace.file_workspace().tag_list();
        let tag_id = tag_list
            .filtered_display_tag_ids()
            .iter()
            .find(|id| {
                tag_list
                    .get_tag(**id)
                    .map(|t| t.tag() == "pick")
                    .unwrap_or(false)
            })
            .copied()
            .expect("pick is a built-in tag");
        let _ = workspace.update(Message::TagPanel(tag_panel::Message::ToggleTag(tag_id)));

        // What the app does on CloseRequested, before deciding whether to unload and close.
        let _ = workspace.flush_open_file();
        assert!(
            workspace.has_pending_rename(),
            "the open file's edit must be captured for save, not dropped, when closing"
        );

        // on_media_unloaded (fired for real on MediaViewer::Unloaded) applies the save.
        let _ = workspace.update(Message::MediaViewer(
            crate::features::media_viewer::Message::Unloaded,
        ));

        assert!(
            workspace
                .directory()
                .and_then(|d| d.file_by_id(file_0_id))
                .is_some_and(|f| f.snapshot().has_tag("pick")),
            "the tag toggled just before closing must be saved, not lost"
        );
    }

    /// While another folder opens, an open queued by a step just before is dropped, and no
    /// batch run starts on the folder being left: neither while the folder waits for the video
    /// to let go, which a job would take so the scan never started, nor while it scans (#513).
    #[test]
    fn a_queued_open_or_a_batch_run_waits_for_the_folder_that_opens() {
        let a = TestDirectory::new(2);
        let b = TestDirectory::new(1);
        let mut workspace = test_workspace();
        let _ = workspace.update(Message::FolderLoaded {
            directory: a.directory(),
            target_file: Some(a.target_file()),
        });
        flush_file_opened(&mut workspace);
        let old_clip = workspace
            .directory()
            .and_then(|d| d.files_in_order().nth(1).cloned())
            .expect("a second clip");
        let ids: Vec<FileId> = workspace
            .directory()
            .expect("folder")
            .files_in_order()
            .map(|f| f.id())
            .collect();
        let _ = workspace.update(Message::Batch(batch::Message::SetActive(true)));
        let _ = workspace.update(Message::Batch(batch::Message::SelectAction(
            batch::Action::FixTags,
        )));
        let _ = workspace.update(Message::Batch(batch::Message::CheckAll(ids)));

        // The video must let go before the scan: the folder waits for the unload.
        workspace.media_viewer_mut().pretend_video_loading(true);
        let _ = workspace.update(Message::ScanFolder(frename_core::FolderAndFile::new(
            b.path().to_path_buf(),
            None::<PathBuf>,
        )));
        assert!(!workspace.is_loading(), "the scan waits for the unload");
        let try_both = |workspace: &mut FolderWorkspace, phase: &str| {
            let _ = workspace.update(Message::Batch(batch::Message::Run));
            assert!(!workspace.is_batch_running(), "a job started ({phase})");
            // A run of the open clip alone (the comment box) is held by `start_batch` too.
            let _ = workspace.update(Message::RunOnOpenClip(batch::Action::FixTags));
            assert!(
                !workspace.is_batch_running(),
                "a one-clip job started ({phase})"
            );
            let _ = workspace.update(Message::FileOpened(old_clip.clone()));
            assert!(
                workspace
                    .file_workspace()
                    .file()
                    .is_none_or(|open| open.id() != old_clip.id()),
                "the old clip opened ({phase})"
            );
        };
        try_both(&mut workspace, "waiting for the unload");
        // The clip still open may refresh itself (an inline rename's commit): that queues its
        // save, which the unload applies before the scan.
        let open_clip = workspace.file_workspace().file().cloned().expect("open");
        assert!(!workspace.is_blocked(&Message::FileOpened(open_clip)));

        // The unload comes: the scan starts, it was not stranded.
        workspace.media_viewer_mut().pretend_video_loading(false);
        let _ = workspace.update(Message::MediaViewer(
            crate::features::media_viewer::Message::Unloaded,
        ));
        assert!(workspace.is_loading(), "the scan started");
        try_both(&mut workspace, "scanning");
    }

    /// While another folder opens, the list still holds the folder being left: no step may open
    /// one of its clips, whose edits the landing folder would drop unsaved (#507).
    #[test]
    fn no_clip_of_the_folder_being_left_opens_while_another_loads() {
        let a = TestDirectory::new(2);
        let b = TestDirectory::new(1);
        let mut workspace = test_workspace();
        let _ = workspace.update(Message::FolderLoaded {
            directory: a.directory(),
            target_file: Some(a.target_file()),
        });
        flush_file_opened(&mut workspace);
        assert_eq!(workspace.has_previous_next(), (false, true));

        let _ = workspace.update(Message::ScanFolder(frename_core::FolderAndFile::new(
            b.path().to_path_buf(),
            None::<PathBuf>,
        )));
        let _ = workspace.update(Message::MediaViewer(
            crate::features::media_viewer::Message::Unloaded,
        ));
        assert!(workspace.is_loading());
        assert_eq!(workspace.has_previous_next(), (false, false));
        let selected = |workspace: &FolderWorkspace| {
            workspace
                .directory()
                .and_then(|d| d.selected_file())
                .map(|f| f.id())
        };
        let before = selected(&workspace);
        for step in [
            folder::Message::NextFile,
            folder::Message::PreviousFile,
            folder::Message::SelectFile(1),
            folder::Message::StartRename(1),
        ] {
            let label = format!("{step:?}");
            let _ = workspace.update(Message::Folder(step));
            assert_eq!(
                selected(&workspace),
                before,
                "{label} moved in the old folder"
            );
            assert!(
                workspace.file_workspace().file().is_none(),
                "{label} opened a clip"
            );
        }
        // Its history is the folder being left's: an undo or redo would open one of its clips.
        for step in [
            Message::Undo,
            Message::Redo,
            Message::UndoUnlessTyping,
            Message::RedoUnlessTyping,
        ] {
            assert!(workspace.is_blocked(&step), "{step:?} goes through");
        }
        // A path of the folder being left is opened by scanning its folder, not from the old list.
        let _ = workspace.update(Message::OpenPath(a.file_path("file_1.mp4")));
        assert_eq!(selected(&workspace), before, "opened from the old list");
        assert!(workspace.file_workspace().file().is_none());

        // Once the new folder is in, steps work again.
        let _ = workspace.update(Message::FolderLoaded {
            directory: b.directory(),
            target_file: Some(b.target_file()),
        });
        flush_file_opened(&mut workspace);
        assert!(!workspace.is_loading());
        assert!(workspace.file_workspace().file().is_some());
    }

    /// Regression test for issue #21: opening a different folder without switching files first
    /// used to reset the file workspace and drop `pending_file_updates`, losing the open file's
    /// edits. `begin_scan_folder` must save them (deferred past a needed unload, same as a file
    /// switch) before the scan replaces the directory.
    #[test]
    fn opening_a_new_folder_saves_the_open_files_pending_edits() {
        let test_dir = TestDirectory::new(1);
        let mut workspace = test_workspace();
        let _ = workspace.update(Message::FolderLoaded {
            directory: test_dir.directory(),
            target_file: Some(test_dir.target_file()),
        });
        flush_file_opened(&mut workspace);
        let file_0_id = file_id_at(&workspace, 0);

        let tag_list = workspace.file_workspace().tag_list();
        let tag_id = tag_list
            .filtered_display_tag_ids()
            .iter()
            .find(|id| {
                tag_list
                    .get_tag(**id)
                    .map(|t| t.tag() == "pick")
                    .unwrap_or(false)
            })
            .copied()
            .expect("pick is a built-in tag");
        let _ = workspace.update(Message::TagPanel(tag_panel::Message::ToggleTag(tag_id)));

        // Open a different folder directly (📂, drag-drop, `frename <folder>`, …) without
        // switching files first. The scan itself never resolves in this test (no async
        // executor), so `workspace.directory()` still refers to the original folder below —
        // exactly what lets us check the save happened before it would be replaced.
        let other_folder = std::env::temp_dir().join("frename-test-other-folder-issue-21");
        let _ = workspace.update(Message::ScanFolder(frename_core::FolderAndFile::new(
            other_folder,
            None::<PathBuf>,
        )));
        assert!(
            workspace.has_pending_rename(),
            "the open file's edit must be captured before the scan replaces the directory"
        );

        let _ = workspace.update(Message::MediaViewer(
            crate::features::media_viewer::Message::Unloaded,
        ));

        assert!(
            workspace
                .directory()
                .and_then(|d| d.file_by_id(file_0_id))
                .is_some_and(|f| f.snapshot().has_tag("pick")),
            "the tag toggled just before opening another folder must be saved, not lost"
        );
    }

    /// Regression test: a save deferred by a file switch (file_0's rename, waiting for its
    /// video to unload) used to be silently overwritten if closing (or opening another folder)
    /// captured and queued a second save before that same `Unloaded` fired — `flush_open_file`
    /// and `save_then_scan` used to assign `pending_file_updates` directly instead of pushing,
    /// so only the second, later entry survived. Both entries must now be applied once
    /// `Unloaded` fires, in the order they were queued.
    #[test]
    fn a_second_deferred_save_does_not_drop_an_earlier_one() {
        let test_dir = TestDirectory::new(2);
        let mut workspace = test_workspace();
        let _ = workspace.update(Message::FolderLoaded {
            directory: test_dir.directory(),
            target_file: Some(test_dir.target_file()),
        });
        flush_file_opened(&mut workspace);
        let file_0_id = file_id_at(&workspace, 0);
        // file_0.mp4 is "loading" → needs_unload_before_rename() = true.

        let tag_list = workspace.file_workspace().tag_list();
        let tag_id = tag_list
            .filtered_display_tag_ids()
            .iter()
            .find(|id| {
                tag_list
                    .get_tag(**id)
                    .map(|t| t.tag() == "pick")
                    .unwrap_or(false)
            })
            .copied()
            .expect("pick is a built-in tag");
        let _ = workspace.update(Message::TagPanel(tag_panel::Message::ToggleTag(tag_id)));

        // Switch to file_1: file_0's rename (with "pick") is deferred into pending_file_updates,
        // since its video is still "loading". Its own Unload is dispatched but not driven here —
        // media_viewer still reflects file_0's video, so needs_unload_before_rename() stays true.
        let _ = workspace.update(Message::Folder(folder::Message::SelectFile(1)));
        flush_file_opened(&mut workspace);
        assert!(
            workspace.has_pending_rename(),
            "file_0's rename must be deferred while its video is still loading"
        );

        // Close right now, before that Unload's Unloaded ever fires (a fast double-action, or
        // simply a user who closes immediately after clicking another file).
        let _ = workspace.flush_open_file();

        // The single Unloaded that eventually fires must apply both queued saves, not just the
        // second one.
        let _ = workspace.update(Message::MediaViewer(
            crate::features::media_viewer::Message::Unloaded,
        ));

        assert!(
            workspace
                .directory()
                .and_then(|d| d.file_by_id(file_0_id))
                .is_some_and(|f| f.snapshot().has_tag("pick")),
            "file_0's tag, deferred before the close queued its own save, must not be dropped"
        );
    }

    /// file_0 open with "pick" checked, then file_1 open: file_0's save waits for its video.
    fn workspace_with_a_waiting_save(test_dir: &TestDirectory) -> (FolderWorkspace, FileId) {
        let mut workspace = test_workspace();
        let _ = workspace.update(Message::FolderLoaded {
            directory: test_dir.directory(),
            target_file: Some(test_dir.target_file()),
        });
        flush_file_opened(&mut workspace);
        let file_0_id = file_id_at(&workspace, 0);
        toggle_tag(&mut workspace, "pick");
        let _ = workspace.update(Message::Folder(folder::Message::SelectFile(1)));
        flush_file_opened(&mut workspace);
        assert!(workspace.has_pending_rename(), "setup: the save is waiting");
        (workspace, file_0_id)
    }

    fn toggle_tag(workspace: &mut FolderWorkspace, name: &str) {
        let list = workspace.file_workspace().tag_list();
        let id = list.tag_id_by_name(name).expect("a built-in tag");
        let _ = workspace.update(Message::TagPanel(tag_panel::Message::ToggleTag(id)));
    }

    /// The video is closed; the player's `Unloaded` that says so is still on its way.
    fn close_the_video(workspace: &mut FolderWorkspace) {
        workspace.media_viewer_mut().pretend_video_loading(false);
        assert!(
            !workspace.needs_media_unload(),
            "setup: the video is closed"
        );
    }

    fn tags_of(workspace: &FolderWorkspace, id: FileId) -> Vec<String> {
        let directory = workspace.directory().expect("a folder");
        let file = directory.file_by_id(id).expect("the clip");
        file.snapshot().tags().to_vec()
    }

    /// Closing frename just after a step to the next clip, when the video has closed but its
    /// `Unloaded` is still on its way: the window closes at once, so the save that waited for the
    /// video must be done by then (#754).
    #[test]
    fn a_close_right_after_the_video_let_go_saves_the_clip_just_left() {
        let test_dir = TestDirectory::new(2);
        let (mut workspace, file_0_id) = workspace_with_a_waiting_save(&test_dir);
        close_the_video(&mut workspace);
        let _ = workspace.flush_open_file();
        assert!(!workspace.needs_media_unload(), "the window closes now");
        assert_eq!(tags_of(&workspace, file_0_id), ["pick"]);
    }

    /// The same moment, but the clip was opened again and tagged: its newer save must not be
    /// written over by the older one, whatever comes next (#754).
    #[test]
    fn a_save_does_not_overtake_an_older_one_of_the_clip() {
        let close: fn(&mut FolderWorkspace) = |workspace| {
            let _ = workspace.flush_open_file();
        };
        let next_clip: fn(&mut FolderWorkspace) = |workspace| {
            let (id, snapshot) = workspace.file_workspace().get_snapshot().expect("open");
            let waiting = workspace.pending_file_updates.len();
            let _ = workspace.update(Message::Folder(folder::Message::SelectFile(1)));
            flush_file_opened(workspace);
            // A save that does not wait is next in the app's queue, before `Unloaded`.
            if workspace.pending_file_updates.len() == waiting {
                let _ = workspace.update(Message::FileUpdated { id, snapshot });
            }
        };
        for (what, step) in [("close", close), ("next clip", next_clip)] {
            let test_dir = TestDirectory::new(2);
            let (mut workspace, file_0_id) = workspace_with_a_waiting_save(&test_dir);
            let _ = workspace.update(Message::Folder(folder::Message::SelectFile(0)));
            flush_file_opened(&mut workspace);
            toggle_tag(&mut workspace, "skip");
            close_the_video(&mut workspace);
            step(&mut workspace);
            unload(&mut workspace);
            let mut tags = tags_of(&workspace, file_0_id);
            tags.sort();
            assert_eq!(tags, ["pick", "skip"], "{what}");
        }
    }

    /// A batch item that starts on the clip just left, before the player's `Unloaded`, does the
    /// saves that waited for it. The clip open now still gets its video (#760).
    #[test]
    fn a_batch_item_that_takes_the_waiting_saves_does_not_leave_the_player_blank() {
        for steps in [1, 2] {
            let test_dir = TestDirectory::new(4);
            let mut workspace = batch_workspace(&test_dir);
            let _ = workspace.update(Message::Batch(batch::Message::Run));
            unload(&mut workspace);
            assert!(workspace.file_workspace().file().is_none(), "setup: runs");
            for clip in [1, 2] {
                let _ = workspace.update(Message::Folder(folder::Message::SelectFile(clip)));
                flush_file_opened(&mut workspace);
            }
            close_the_video(&mut workspace);
            if steps == 2 {
                let _ = workspace.update(Message::Folder(folder::Message::SelectFile(3)));
                flush_file_opened(&mut workspace);
            }
            assert!(workspace.has_pending_rename(), "setup: a save waits");
            let id = file_id_at(&workspace, 0);
            let result = Box::new(ItemResult::new(ItemStatus::Skipped, None));
            let _ = workspace.update(Message::BatchItemDone { id, result });
            assert!(!workspace.has_pending_rename(), "setup: the job saved");
            unload(&mut workspace);
            assert!(workspace.needs_media_unload(), "steps: {steps}");
            let loads = workspace.media_viewer().video_loads_started();
            unload(&mut workspace);
            let again = workspace.media_viewer().video_loads_started();
            assert_eq!(again, loads, "an extra `Unloaded` opens nothing");
        }
    }

    /// The same moment, but the clip just left was clicked again and is not open yet when the item
    /// starts on it: the player must not open the file the item is writing (#760).
    #[test]
    fn the_player_does_not_open_a_clip_a_batch_item_is_writing() {
        let test_dir = TestDirectory::new(3);
        let mut workspace = batch_workspace(&test_dir);
        let _ = workspace.update(Message::Batch(batch::Message::Run));
        unload(&mut workspace);
        for clip in [1, 2] {
            let _ = workspace.update(Message::Folder(folder::Message::SelectFile(clip)));
            flush_file_opened(&mut workspace);
        }
        close_the_video(&mut workspace);
        let _ = workspace.update(Message::Folder(folder::Message::SelectFile(1)));
        let id = file_id_at(&workspace, 0);
        let result = Box::new(ItemResult::new(ItemStatus::Skipped, None));
        let _ = workspace.update(Message::BatchItemDone { id, result });
        assert_eq!(workspace.busy_clip(), Some(file_id_at(&workspace, 1)));
        unload(&mut workspace);
        assert!(!workspace.needs_media_unload(), "the item has the file");
    }

    /// Going back to a clip while its save waits: the video closes, and the save runs, between the
    /// click and its `FileOpened`. The clip opens as saved, under the name it has now, and not as
    /// it was at the click, or the next save would write that over the edits (#771).
    #[test]
    fn a_clip_saved_between_the_click_and_its_opening_opens_as_saved() {
        let test_dir = TestDirectory::new(2);
        let (mut workspace, file_0_id) = workspace_with_a_waiting_save(&test_dir);
        let _ = workspace.update(Message::Folder(folder::Message::SelectFile(0)));
        let directory = workspace.directory().expect("a folder");
        let clicked = directory.file_by_id(file_0_id).expect("file_0").clone();
        close_the_video(&mut workspace);
        unload(&mut workspace);
        assert_eq!(tags_of(&workspace, file_0_id), ["pick"], "setup: saved");
        let saved_path = |workspace: &FolderWorkspace| {
            let directory = workspace.directory().expect("a folder");
            let file = directory.file_by_id(file_0_id).expect("file_0");
            file.file_path().to_path_buf()
        };
        let path = saved_path(&workspace);

        let _ = workspace.update(Message::FileOpened(clicked));
        let open = workspace.file_workspace().file().expect("open");
        assert_eq!(open.file_path(), path);
        close_the_video(&mut workspace);
        let _ = workspace.flush_open_file();
        assert_eq!(tags_of(&workspace, file_0_id), ["pick"]);
        assert_eq!(saved_path(&workspace), path);
    }

    /// Closing frename opens no video again, also when the player says twice that it has closed (a
    /// double click on ✕): the process would live on until that video is open (#760).
    #[test]
    fn closing_twice_does_not_open_the_video_again() {
        let test_dir = TestDirectory::new(2);
        let (mut workspace, _) = workspace_with_a_waiting_save(&test_dir);
        let loads = workspace.media_viewer().video_loads_started();
        let _ = workspace.flush_open_file();
        let _ = workspace.flush_open_file();
        close_the_video(&mut workspace);
        unload(&mut workspace);
        unload(&mut workspace);
        assert_eq!(workspace.media_viewer().video_loads_started(), loads);
    }

    /// The clip can still be edited until its video has let go (seconds on a slow drive): what
    /// changes after a close of the window is saved too, and so are the notes for the AI (#774).
    #[test]
    fn edits_made_while_a_close_waits_for_the_video_are_saved() {
        use crate::features::batch::describe_ai::Message as AiMessage;
        use iced::widget::text_editor::{Action, Edit};
        let test_dir = TestDirectory::new(1);
        let mut workspace = workspace_for_moves(&test_dir);
        let first = file_id_at(&workspace, 0);
        let _ = workspace.flush_open_file();
        toggle_tag(&mut workspace, "pick");
        let _ = workspace.update(Message::Batch(batch::Message::Action(
            batch::ActionMessage::DescribeAi(AiMessage::NotesAction(Action::Edit(Edit::Insert(
                'a',
            )))),
        )));
        close_the_video(&mut workspace);
        unload(&mut workspace);
        assert_eq!(tags_of(&workspace, first), ["pick"]);
        assert_eq!(FolderTagStore::get_ai_notes(test_dir.path()), "a");
    }

    /// The same for a clip stepped to while the window was closing (#774).
    #[test]
    fn edits_of_a_clip_stepped_to_while_a_close_waits_are_saved() {
        let test_dir = TestDirectory::new(2);
        let mut workspace = workspace_for_moves(&test_dir);
        let second = file_id_at(&workspace, 1);
        let _ = workspace.flush_open_file();
        let _ = workspace.update(Message::Folder(folder::Message::NextFile));
        flush_file_opened(&mut workspace);
        toggle_tag(&mut workspace, "pick");
        close_the_video(&mut workspace);
        unload(&mut workspace);
        assert_eq!(tags_of(&workspace, second), ["pick"]);
    }

    /// The same while another folder waits for the video before it opens (#774).
    #[test]
    fn edits_made_while_a_folder_waits_for_the_video_are_saved() {
        let test_dir = TestDirectory::new(1);
        let mut workspace = workspace_for_moves(&test_dir);
        let first = file_id_at(&workspace, 0);
        let other = std::env::temp_dir().join("frename-test-late-edit-other-folder");
        let pair = frename_core::FolderAndFile::new(other, None::<PathBuf>);
        let _ = workspace.update(Message::ScanFolder(pair));
        toggle_tag(&mut workspace, "pick");
        close_the_video(&mut workspace);
        unload(&mut workspace);
        assert_eq!(tags_of(&workspace, first), ["pick"]);
    }

    /// Run clicked while a close waits for the video puts the close off until the job ends
    /// (`src/app/state.rs`). Until then the clips the editor steps to get their video (#764).
    #[test]
    fn a_job_that_puts_the_close_off_does_not_leave_the_player_blank() {
        let test_dir = TestDirectory::new(4);
        let mut workspace = batch_workspace(&test_dir);
        for clip in [1, 2] {
            let _ = workspace.update(Message::Folder(folder::Message::SelectFile(clip)));
            flush_file_opened(&mut workspace);
        }
        let _ = workspace.flush_open_file();
        let _ = workspace.update(Message::Batch(batch::Message::Run));
        assert!(workspace.is_batch_running(), "setup");
        close_the_video(&mut workspace);
        unload(&mut workspace);
        for clip in [3, 2] {
            let _ = workspace.update(Message::Folder(folder::Message::SelectFile(clip)));
            flush_file_opened(&mut workspace);
        }
        close_the_video(&mut workspace);
        unload(&mut workspace);
        assert!(
            workspace.needs_media_unload(),
            "the open clip has its video"
        );
    }

    /// A folder opened while another one still waits for the clip's save keeps that save (#754):
    /// the scan forgets the old folder's clips, so it must come after it. The last folder wins.
    #[test]
    fn a_second_folder_opened_while_a_save_waits_keeps_the_save() {
        for video_closed in [false, true] {
            let test_dir = TestDirectory::new(2);
            let (mut workspace, file_0_id) = workspace_with_a_waiting_save(&test_dir);
            let saved = |workspace: &FolderWorkspace| tags_of(workspace, file_0_id) == ["pick"];
            let (first, second) = (TestDirectory::new(1), TestDirectory::new(1));
            for folder in [&first, &second] {
                std::fs::write(folder.target_file(), []).expect("a clip on disk");
            }
            let _ = workspace.update(Message::OpenPath(first.target_file()));
            assert!(!saved(&workspace), "setup: waits");
            if video_closed {
                close_the_video(&mut workspace);
            }
            let _ = workspace.update(Message::OpenPath(second.target_file()));
            assert_eq!(saved(&workspace), video_closed, "waits for the video only");
            unload(&mut workspace);
            assert!(saved(&workspace), "video closed: {video_closed}");
            assert_eq!(
                workspace.scanning.as_deref(),
                second.target_file().parent(),
                "video closed: {video_closed}"
            );
        }
    }

    /// Ctrl+Z right after moving to another clip, while the clip just left still waits for its
    /// video to unload before its save (and the `NavigateFileCommand` that comes with it): the
    /// top step is still the left clip's tag toggle, and undoing it then acts on the tag list
    /// of the clip now open, not on the clip it was made on. Undo and Redo wait for the save.
    #[test]
    fn undo_while_the_left_clips_save_waits_does_not_edit_the_next_clip() {
        let test_dir = TestDirectory::new(2);
        let mut workspace = test_workspace();
        let _ = workspace.update(Message::FolderLoaded {
            directory: test_dir.directory(),
            target_file: Some(test_dir.target_file()),
        });
        flush_file_opened(&mut workspace);
        let file_0_id = file_id_at(&workspace, 0);
        let file_1_id = file_id_at(&workspace, 1);
        let pick = |w: &FolderWorkspace| {
            w.file_workspace()
                .tag_list()
                .tag_id_by_name("pick")
                .expect("pick is a built-in tag")
        };
        let pick_checked = |w: &FolderWorkspace| {
            let list = w.file_workspace().tag_list();
            list.get_tag(pick(w)).is_some_and(|t| t.is_checked())
        };

        // file_1 gets "pick" first: visit it, check the tag, come back to file_0.
        let _ = workspace.update(Message::Folder(folder::Message::SelectFile(1)));
        flush_file_opened(&mut workspace);
        unload(&mut workspace);
        let id = pick(&workspace);
        let _ = workspace.update(Message::TagPanel(tag_panel::Message::ToggleTag(id)));
        let _ = workspace.update(Message::Folder(folder::Message::SelectFile(0)));
        flush_file_opened(&mut workspace);
        unload(&mut workspace);
        assert!(
            workspace
                .directory()
                .and_then(|d| d.file_by_id(file_1_id))
                .is_some_and(|f| f.snapshot().has_tag("pick")),
            "setup: file_1 has pick"
        );

        // On file_0: check "pick", move to file_1. file_0's save waits for its video.
        let id = pick(&workspace);
        let _ = workspace.update(Message::TagPanel(tag_panel::Message::ToggleTag(id)));
        let _ = workspace.update(Message::Folder(folder::Message::SelectFile(1)));
        flush_file_opened(&mut workspace);
        assert!(workspace.has_pending_rename(), "file_0's save waits");
        assert!(pick_checked(&workspace), "file_1 opens with its pick");

        // Ctrl+Z (and Ctrl+Y) before the video has let go.
        let _ = workspace.update(Message::Undo);
        assert!(
            pick_checked(&workspace),
            "undoing file_0's toggle must not uncheck pick on file_1, the clip now open"
        );
        let _ = workspace.update(Message::Redo);
        assert!(pick_checked(&workspace), "nor may a redo act meanwhile");

        unload(&mut workspace);
        assert!(
            workspace
                .directory()
                .and_then(|d| d.file_by_id(file_0_id))
                .is_some_and(|f| f.snapshot().has_tag("pick")),
            "file_0 is saved with pick"
        );
        // Once saved, the move is a step: Undo and Redo no longer wait.
        assert!(
            workspace.navigation_targets.is_empty(),
            "no move waits for its save"
        );
        assert!(workspace.history.can_undo());
    }

    /// A tag checked on the clip moved to while the save of the clip left still waits for its
    /// video: the move is recorded when that save runs, after the tag. Its step still goes
    /// under the tag's, so the first Ctrl+Z unchecks the tag on the clip it was checked on, and
    /// the second goes back to the clip left (#487).
    #[test]
    fn a_tag_checked_while_the_left_clips_save_waits_is_undone_first() {
        let test_dir = TestDirectory::new(2);
        let mut workspace = test_workspace();
        let _ = workspace.update(Message::FolderLoaded {
            directory: test_dir.directory(),
            target_file: Some(test_dir.target_file()),
        });
        flush_file_opened(&mut workspace);
        let pick = |w: &FolderWorkspace| {
            w.file_workspace()
                .tag_list()
                .tag_id_by_name("pick")
                .expect("pick is a built-in tag")
        };
        let pick_checked = |w: &FolderWorkspace| {
            let list = w.file_workspace().tag_list();
            list.get_tag(pick(w)).is_some_and(|t| t.is_checked())
        };

        let _ = workspace.update(Message::Folder(folder::Message::SelectFile(1)));
        flush_file_opened(&mut workspace);
        assert!(workspace.has_pending_rename(), "file_0's save waits");
        let id = pick(&workspace);
        let _ = workspace.update(Message::TagPanel(tag_panel::Message::ToggleTag(id)));
        assert!(pick_checked(&workspace), "pick checked on file_1");
        unload(&mut workspace);

        let _ = workspace.update(Message::Undo);
        assert_eq!(
            workspace.directory().unwrap().selected_index(),
            Some(1),
            "the first undo stays on file_1"
        );
        assert!(!pick_checked(&workspace), "and unchecks its pick");
        let _ = workspace.update(Message::Undo);
        assert_eq!(
            workspace.directory().unwrap().selected_index(),
            Some(0),
            "the second goes back to file_0"
        );
    }

    /// #490: a batch job that ends while the save of the clip just left waits clears the
    /// history, but the move still goes under a change made on the new clip after it.
    #[test]
    fn a_job_ending_while_the_left_clips_save_waits_keeps_the_moves_place() {
        let test_dir = TestDirectory::new(2);
        let mut workspace = test_workspace();
        let _ = workspace.update(Message::FolderLoaded {
            directory: test_dir.directory(),
            target_file: Some(test_dir.target_file()),
        });
        flush_file_opened(&mut workspace);
        let pick = |w: &FolderWorkspace| {
            w.file_workspace()
                .tag_list()
                .tag_id_by_name("pick")
                .expect("pick is a built-in tag")
        };
        let pick_checked = |w: &FolderWorkspace| {
            let list = w.file_workspace().tag_list();
            list.get_tag(pick(w)).is_some_and(|t| t.is_checked())
        };
        // Steps before the move, so the mark it takes is not 0.
        for _ in 0..2 {
            let id = pick(&workspace);
            let _ = workspace.update(Message::TagPanel(tag_panel::Message::ToggleTag(id)));
        }

        let _ = workspace.update(Message::Folder(folder::Message::SelectFile(1)));
        flush_file_opened(&mut workspace);
        assert!(workspace.has_pending_rename(), "file_0's save waits");
        let _ = workspace.update(Message::BatchFinished);
        let id = pick(&workspace);
        let _ = workspace.update(Message::TagPanel(tag_panel::Message::ToggleTag(id)));
        assert!(pick_checked(&workspace), "pick checked on file_1");
        unload(&mut workspace);

        let _ = workspace.update(Message::Undo);
        assert_eq!(
            workspace.directory().unwrap().selected_index(),
            Some(1),
            "the first undo stays on file_1"
        );
        assert!(!pick_checked(&workspace), "and unchecks its pick");
    }

    /// Regression test: closing the window while a video is loaded used to reopen it (a fresh
    /// GStreamer pipeline load) right after saving, because `on_media_unloaded`'s generic
    /// epilogue always reopens the directory's selected file. Closing must only save and let
    /// the window close, not reload media it is about to tear down anyway.
    #[test]
    fn closing_does_not_reopen_the_video() {
        let test_dir = TestDirectory::new(1);
        let mut workspace = test_workspace();
        let _ = workspace.update(Message::FolderLoaded {
            directory: test_dir.directory(),
            target_file: Some(test_dir.target_file()),
        });
        flush_file_opened(&mut workspace);
        let loads_before = workspace.media_viewer().video_loads_started();

        let _ = workspace.flush_open_file();
        let _ = workspace.update(Message::MediaViewer(
            crate::features::media_viewer::Message::Unloaded,
        ));

        assert_eq!(
            workspace.media_viewer().video_loads_started(),
            loads_before,
            "closing must not reopen the video after saving"
        );
    }

    /// A file whose comment the scan left loading is loaded when it is opened, before the
    /// workspace shows it: its comment must be there from the start, not pop up afterwards.
    #[test]
    fn a_file_is_opened_with_its_comment_already_loaded() {
        let test_dir = TestDirectory::new(2);
        let mut directory = test_dir.directory();
        let (id, path, mut snapshot) = {
            let file = directory.files_in_order().next().expect("a file");
            (
                file.id(),
                file.file_path().to_path_buf(),
                file.snapshot().clone(),
            )
        };
        snapshot.set_comment_loading(true);
        directory.rename_file(id, &path, &snapshot);
        assert_eq!(directory.loading_comment_count(), 1);

        let mut workspace = test_workspace();
        let _ = workspace.update(Message::FolderLoaded {
            directory,
            target_file: Some(path.clone()),
        });
        flush_file_opened(&mut workspace);

        let opened = workspace
            .file_workspace()
            .get_snapshot()
            .expect("open file")
            .1;
        assert!(!opened.comment_loading(), "read before it is shown");
        assert_eq!(
            workspace.directory().expect("dir").loading_comment_count(),
            0
        );
    }

    /// Loads a folder and turns batch mode on with every file checked.
    fn batch_workspace(test_dir: &TestDirectory) -> FolderWorkspace {
        let mut workspace = test_workspace();
        let _ = workspace.update(Message::FolderLoaded {
            directory: test_dir.directory(),
            target_file: Some(test_dir.target_file()),
        });
        flush_file_opened(&mut workspace);
        let ids: Vec<FileId> = workspace
            .directory()
            .expect("dir")
            .files_in_order()
            .map(|f| f.id())
            .collect();
        let _ = workspace.update(Message::Batch(batch::Message::SetActive(true)));
        let _ = workspace.update(Message::Batch(batch::Message::CheckAll(ids)));
        workspace
    }

    /// A workspace with a folder of 20 files, ten rows showing, `open` the open file.
    fn list_of_twenty(open: usize) -> (TestDirectory, FolderWorkspace) {
        let test_dir = TestDirectory::new(20);
        let mut workspace = test_workspace();
        let _ = workspace.update(Message::FolderLoaded {
            directory: test_dir.directory(),
            target_file: Some(test_dir.target_file()),
        });
        flush_file_opened(&mut workspace);
        let _ = workspace.update(Message::Folder(folder::Message::SelectFile(open)));
        flush_file_opened(&mut workspace);
        let _ = workspace.update(Message::Folder(folder::Message::Scrolled {
            scroll_y: 0.0,
            viewport_height: 10.0 * folder::FOLDER_ROW_HEIGHT,
        }));
        (test_dir, workspace)
    }

    /// What the view reports when the batch header is laid out `header` high under the rows:
    /// the rows' area first (it comes first in the tree), then the header.
    fn header_laid_out(workspace: &mut FolderWorkspace, header: f32) -> iced::Task<Message> {
        let h = folder::FOLDER_ROW_HEIGHT;
        let _ = workspace.update(Message::Folder(folder::Message::ListHeight(
            10.0 * h - header,
        )));
        workspace.update(Message::Folder(folder::Message::BatchHeaderHeight(header)))
    }

    /// #682: once batch mode's header is laid out under the list, the list scrolls only when the
    /// header covers the open file, and just enough to show it.
    #[test]
    fn the_batch_header_scrolls_the_list_only_when_it_covers_the_open_file() {
        for (index, scrolls) in [(9, true), (4, false), (12, false)] {
            let (_dir, mut workspace) = list_of_twenty(index);
            let _ = workspace.update(Message::Folder(folder::Message::SetBatchMode(true)));
            let task = header_laid_out(&mut workspace, 32.0);
            assert_eq!(task.units() > 0, scrolls, "row {index}");
            // Laid out again at the same height: nothing more.
            let task = header_laid_out(&mut workspace, 32.0);
            assert_eq!(task.units(), 0, "row {index}: the header did not grow");
        }
    }

    /// #694: the list's height comes from the layout, so Down in batch mode stops with the open
    /// file above the header; a header that wraps onto a second line over the open file shows
    /// it again; batch mode off and on again reveals as the first time.
    #[test]
    fn scrolls_to_the_open_file_know_the_rows_height_under_the_batch_header() {
        let h = folder::FOLDER_ROW_HEIGHT;
        let (_dir, mut workspace) = list_of_twenty(8);
        let _ = workspace.update(Message::Folder(folder::Message::SetBatchMode(true)));
        assert_eq!(
            header_laid_out(&mut workspace, 32.0).units(),
            0,
            "row 8 shows"
        );

        // Down to row 9: the last row before the header, so its lower 32 px are under it.
        let _ = workspace.update(Message::Folder(folder::Message::NextFile));
        flush_file_opened(&mut workspace);
        assert_eq!(
            workspace.directory().and_then(|d| d.selected_index()),
            Some(9)
        );
        assert_eq!(workspace.folder_scroll_target(), Some(32.0));
        let _ = workspace.update(Message::FolderListScrollAdjusted(32.0));

        // The count wraps: the header grows by 20 px over row 9, which showed whole.
        assert!(
            header_laid_out(&mut workspace, 52.0).units() > 0,
            "row 9 is covered"
        );
        // The editor scrolls back so row 9 is cut; a header of the same height moves nothing.
        let _ = workspace.update(Message::Folder(folder::Message::Scrolled {
            scroll_y: 32.0,
            viewport_height: 10.0 * h - 52.0,
        }));
        assert_eq!(
            header_laid_out(&mut workspace, 52.0).units(),
            0,
            "did not grow"
        );

        // Off and on again: the new header grows from nothing.
        let _ = workspace.update(Message::Folder(folder::Message::SetBatchMode(false)));
        let _ = workspace.update(Message::Folder(folder::Message::Scrolled {
            scroll_y: 0.0,
            viewport_height: 10.0 * h,
        }));
        let _ = workspace.update(Message::Folder(folder::Message::ListHeight(10.0 * h)));
        let _ = workspace.update(Message::Folder(folder::Message::SetBatchMode(true)));
        assert!(
            header_laid_out(&mut workspace, 32.0).units() > 0,
            "row 9, new header"
        );

        // A folder opening shows a spinner in the rows' place: its taller area is not the rows'.
        workspace.loading = true;
        let _ = workspace.update(Message::Folder(folder::Message::ListHeight(20.0 * h)));
        assert_eq!(workspace.folder_viewport_height, Some(10.0 * h - 32.0));
    }

    /// Turning batch mode on checks the open file, and only it.
    #[test]
    fn batch_mode_starts_with_the_open_file_checked() {
        let test_dir = TestDirectory::new(2);
        let mut workspace = test_workspace();
        let _ = workspace.update(Message::FolderLoaded {
            directory: test_dir.directory(),
            target_file: Some(test_dir.target_file()),
        });
        flush_file_opened(&mut workspace);
        let dir = workspace.directory().expect("dir");
        let open = dir.selected_file().expect("open file").id();
        let other = dir
            .files_in_order()
            .map(|f| f.id())
            .find(|id| *id != open)
            .expect("second file");

        let _ = workspace.update(Message::Folder(folder::Message::SetBatchMode(true)));
        assert!(workspace.batch.is_active());
        assert!(workspace.batch.is_checked(open));
        assert!(!workspace.batch.is_checked(other));
    }

    /// A job runs in the background (#249): the clip it works on is closed and cannot be opened
    /// until its item ends; another clip opens and edits meanwhile. The clip that was closed
    /// comes back when the job ends.
    #[test]
    fn a_batch_job_busies_only_the_clip_in_work_and_reopens_it_when_done() {
        let test_dir = TestDirectory::new(2);
        let mut workspace = batch_workspace(&test_dir);

        let _ = workspace.update(Message::Batch(batch::Message::Run));
        assert!(workspace.is_batch_running());
        assert!(
            workspace.file_workspace().file().is_some(),
            "waits for the video to unload"
        );
        let _ = workspace.update(Message::MediaViewer(
            crate::features::media_viewer::Message::Unloaded,
        ));
        assert!(
            workspace.file_workspace().file().is_none(),
            "the clip in work is closed"
        );

        assert!(
            workspace.is_blocked(&Message::Folder(folder::Message::SelectFile(0))),
            "the clip in work cannot be opened"
        );

        let second = file_id_at(&workspace, 1);
        let _ = workspace.update(Message::Folder(folder::Message::SelectFile(1)));
        flush_file_opened(&mut workspace);
        assert_eq!(
            workspace.file_workspace().file().map(|f| f.id()),
            Some(second),
            "another clip opens while the job runs"
        );

        let skipped = || ItemResult::new(ItemStatus::Skipped, None);
        let _ = workspace.update(Message::BatchItemDone {
            id: file_id_at(&workspace, 0),
            result: Box::new(skipped()),
        });
        assert!(workspace.is_batch_running());
        assert!(
            workspace.batch_item_waits_for_unload.is_some(),
            "the next item is the clip that plays: it waits for the video to let go"
        );
        let _ = workspace.update(Message::MediaViewer(
            crate::features::media_viewer::Message::Unloaded,
        ));
        assert!(workspace.file_workspace().file().is_none());
        let _ = workspace.update(Message::BatchItemDone {
            id: second,
            result: Box::new(skipped()),
        });
        assert!(!workspace.is_batch_running(), "ended after the last file");
        assert_eq!(workspace.batch().progress().map(|p| p.skipped), Some(2));

        let _ = workspace.update(Message::BatchFinished);
        flush_file_opened(&mut workspace);
        assert!(
            workspace.file_workspace().file().is_some(),
            "the clip is open again"
        );
    }

    /// While a job runs the folder stays as it is, but the editor works on: the batch panel can
    /// be closed, and a clip that is not in work can be edited.
    #[test]
    fn a_running_job_locks_the_folder_but_not_the_editor() {
        let test_dir = TestDirectory::new(3);
        let mut workspace = batch_workspace(&test_dir);
        let _ = workspace.update(Message::Batch(batch::Message::Run));
        let _ = workspace.update(Message::MediaViewer(
            crate::features::media_viewer::Message::Unloaded,
        ));
        assert!(workspace.is_blocked(&Message::OpenFolderPicker));
        assert!(workspace.is_blocked(&Message::Undo));
        assert!(!workspace.is_blocked(&Message::Folder(folder::Message::SetBatchMode(false))));

        let _ = workspace.update(Message::Folder(folder::Message::SetBatchMode(false)));
        assert!(!workspace.batch().is_active(), "the panel closes");
        assert!(workspace.is_batch_running(), "the job goes on behind it");

        let _ = workspace.update(Message::Folder(folder::Message::SelectFile(2)));
        flush_file_opened(&mut workspace);
        assert!(
            !workspace.is_blocked(&Message::RemoveTag),
            "the open clip is not in work"
        );
        assert!(workspace.is_blocked(&Message::Folder(folder::Message::SelectFile(0))));
    }

    /// While the job waits for the video to let go of the clip, no other clip opens: the unload
    /// would meet the switch half way and the clip's edits would be saved over what the job wrote.
    #[test]
    fn no_clip_opens_while_the_job_waits_for_the_video_to_unload() {
        let test_dir = TestDirectory::new(2);
        let mut workspace = batch_workspace(&test_dir);
        let _ = workspace.update(Message::Batch(batch::Message::Run));
        assert!(workspace.batch_item_waits_for_unload.is_some());
        let select = Message::Folder(folder::Message::SelectFile(1));
        assert!(workspace.is_blocked(&select));
        assert!(workspace.is_blocked(&Message::Folder(folder::Message::NextFile)));
        let _ = workspace.update(Message::MediaViewer(
            crate::features::media_viewer::Message::Unloaded,
        ));
        assert!(workspace.batch_item_waits_for_unload.is_none());
        assert!(
            !workspace.is_blocked(&select),
            "the other clip opens once the item runs"
        );
    }

    /// An edit of a clip that waits for the disk is saved before the job's item for that clip
    /// starts, or the unload would later save it over what the item wrote.
    #[test]
    fn a_pending_save_of_the_clip_in_work_is_applied_before_its_item_runs() {
        let test_dir = TestDirectory::new(2);
        let mut workspace = batch_workspace(&test_dir);
        let first = file_id_at(&workspace, 0);
        let snapshot = workspace
            .directory()
            .and_then(|d| d.file_by_id(first))
            .map(|f| f.snapshot().clone())
            .expect("snapshot");
        // The open clip is the second one; the first one's edit waits for its video to unload.
        let _ = workspace.update(Message::Folder(folder::Message::SelectFile(1)));
        flush_file_opened(&mut workspace);
        workspace.inject_pending_rename(first, snapshot);
        assert!(workspace.has_pending_rename());
        let item = super::BatchItem {
            id: first,
            operation: workspace.batch().operation().expect("an operation"),
            cancel: Default::default(),
            progress: Default::default(),
        };
        let _ = workspace.run_batch_item(item);
        assert!(!workspace.has_pending_rename(), "saved before the item");
    }

    /// A double-click on the clip in work renames nothing and selects nothing: its first click
    /// was held, so the second must be too, or the list and the editor would show two clips.
    #[test]
    fn a_rename_of_the_clip_in_work_is_held_while_another_clip_is_open() {
        let test_dir = TestDirectory::new(3);
        let mut workspace = batch_workspace(&test_dir);
        let _ = workspace.update(Message::Batch(batch::Message::Run));
        let _ = workspace.update(Message::MediaViewer(
            crate::features::media_viewer::Message::Unloaded,
        ));
        let _ = workspace.update(Message::Folder(folder::Message::SelectFile(2)));
        flush_file_opened(&mut workspace);
        let open = workspace.file_workspace().file().map(|f| f.id());
        let rename = Message::Folder(folder::Message::StartRename(0));
        assert!(workspace.is_blocked(&rename));
        let _ = workspace.update(rename);
        assert_eq!(
            workspace
                .directory()
                .and_then(|d| d.selected_file())
                .map(|f| f.id()),
            open,
            "the selection stays on the open clip"
        );
    }

    /// Cancel while the video lets go of the clip: the item is not reached and the clip's video
    /// comes back.
    #[test]
    fn cancel_before_the_item_starts_leaves_the_clip_untouched() {
        let test_dir = TestDirectory::new(2);
        let mut workspace = batch_workspace(&test_dir);
        let _ = workspace.update(Message::Batch(batch::Message::Run));
        assert!(workspace.batch_item_waits_for_unload.is_some());
        let _ = workspace.update(Message::Batch(batch::Message::Cancel));
        let _ = workspace.update(Message::MediaViewer(
            crate::features::media_viewer::Message::Unloaded,
        ));
        assert!(!workspace.is_batch_running(), "the job ended");
        let first = file_id_at(&workspace, 0);
        assert_eq!(
            workspace.batch().status(first),
            Some(ItemStatus::Pending),
            "not reached"
        );
        assert!(workspace.file_workspace().file().is_some(), "still open");
    }

    /// The editor moved to another clip while the job waited for the video of the previous one to
    /// let go: the unload that starts the item also opens the new clip's video.
    #[test]
    fn the_clip_the_editor_moved_to_gets_its_video_when_the_waited_for_unload_comes() {
        let test_dir = TestDirectory::new(3);
        let mut workspace = batch_workspace(&test_dir);
        let _ = workspace.update(Message::Folder(folder::Message::SelectFile(1)));
        flush_file_opened(&mut workspace);
        let _ = workspace.update(Message::MediaViewer(
            crate::features::media_viewer::Message::Unloaded,
        ));
        let _ = workspace.update(Message::Batch(batch::Message::Run));
        assert!(workspace.batch_item_waits_for_unload.is_none());
        let _ = workspace.update(Message::Folder(folder::Message::SelectFile(2)));
        flush_file_opened(&mut workspace);
        let third = file_id_at(&workspace, 2);
        let _ = workspace.update(Message::BatchItemDone {
            id: file_id_at(&workspace, 0),
            result: Box::new(ItemResult::new(ItemStatus::Skipped, None)),
        });
        assert!(
            workspace.batch_item_waits_for_unload.is_some(),
            "the item for the clip left behind waits for its save and its video"
        );
        let loads = workspace.media_viewer().video_loads_started();
        // The unload that was sent has been done by the player.
        workspace.media_viewer_mut().pretend_video_loading(false);
        let _ = workspace.update(Message::MediaViewer(
            crate::features::media_viewer::Message::Unloaded,
        ));
        assert_eq!(
            workspace.file_workspace().file().map(|f| f.id()),
            Some(third)
        );
        assert_eq!(
            workspace.media_viewer().video_loads_started(),
            loads + 1,
            "the clip the editor is on plays"
        );
    }

    /// The arrow keys also step back over the clip in work, and stop when nothing lies beyond.
    #[test]
    fn the_arrow_keys_step_back_over_the_clip_in_work_and_stop_at_the_end() {
        let test_dir = TestDirectory::new(3);
        let mut workspace = batch_workspace(&test_dir);
        let _ = workspace.update(Message::Batch(batch::Message::Run));
        let _ = workspace.update(Message::MediaViewer(
            crate::features::media_viewer::Message::Unloaded,
        ));
        let _ = workspace.update(Message::BatchItemDone {
            id: file_id_at(&workspace, 0),
            result: Box::new(ItemResult::new(ItemStatus::Skipped, None)),
        });
        // The job is on file 1. From file 2, the previous clip is it: step to file 0.
        let _ = workspace.update(Message::Folder(folder::Message::SelectFile(2)));
        flush_file_opened(&mut workspace);
        assert_eq!(workspace.step_past_busy(false), Some(Some(0)));
        assert_eq!(workspace.step_past_busy(true), None, "nothing after file 2");
        // From file 0, forward is the clip in work: step to file 2.
        let _ = workspace.update(Message::Folder(folder::Message::SelectFile(0)));
        flush_file_opened(&mut workspace);
        assert_eq!(workspace.step_past_busy(true), Some(Some(2)));
    }

    /// A job that ends behind a closed panel does not end unseen: when something went wrong, or
    /// it was stopped, the panel comes back with the result.
    #[test]
    fn a_job_that_stopped_behind_a_closed_panel_brings_the_panel_back() {
        let test_dir = TestDirectory::new(2);
        let mut workspace = batch_workspace(&test_dir);
        let _ = workspace.update(Message::Batch(batch::Message::Run));
        let _ = workspace.update(Message::MediaViewer(
            crate::features::media_viewer::Message::Unloaded,
        ));
        let _ = workspace.update(Message::Folder(folder::Message::SetBatchMode(false)));
        let failed = || ItemResult::new(ItemStatus::Failed, None);
        let _ = workspace.update(Message::BatchItemDone {
            id: file_id_at(&workspace, 0),
            result: Box::new(failed()),
        });
        let _ = workspace.update(Message::BatchItemDone {
            id: file_id_at(&workspace, 1),
            result: Box::new(failed()),
        });
        assert!(!workspace.is_batch_running());
        assert!(!workspace.batch().is_active());
        let _ = workspace.update(Message::BatchFinished);
        assert!(workspace.batch().is_active(), "the result shows");
    }

    /// An action of the open clip starts without the panel: the job runs on that clip alone, and
    /// the checks of the panel come back as they were.
    #[test]
    fn a_run_of_one_clip_checks_only_it_and_gives_the_checks_back() {
        let test_dir = TestDirectory::new(3);
        let mut workspace = test_workspace();
        let _ = workspace.update(Message::FolderLoaded {
            directory: test_dir.directory(),
            target_file: Some(test_dir.target_file()),
        });
        flush_file_opened(&mut workspace);
        let open = workspace
            .file_workspace()
            .file()
            .map(|f| f.id())
            .expect("open");
        let other = (0..3)
            .map(|i| file_id_at(&workspace, i))
            .find(|id| *id != open)
            .expect("another clip");
        let _ = workspace.update(Message::Batch(batch::Message::CheckAll(vec![other])));

        let _ = workspace.update(Message::RunOnOpenClip(batch::Action::FixTags));
        assert!(workspace.is_batch_running());
        assert_eq!(workspace.batch().progress().map(|p| p.total), Some(1));
        assert_eq!(workspace.batch().current(), Some(open));
        assert!(!workspace.batch().is_active(), "no panel opened");
        assert!(workspace.batch().is_checked(other), "the checks are back");
        assert!(!workspace.batch().is_checked(open));
    }

    /// An action asked for while a job runs waits, and starts when the job's end is handled.
    #[test]
    fn a_run_asked_for_during_a_job_waits_its_turn() {
        let test_dir = TestDirectory::new(3);
        let mut workspace = test_workspace();
        let _ = workspace.update(Message::FolderLoaded {
            directory: test_dir.directory(),
            target_file: Some(test_dir.target_file()),
        });
        flush_file_opened(&mut workspace);
        let first = workspace
            .file_workspace()
            .file()
            .map(|f| f.id())
            .expect("open");
        let _ = workspace.update(Message::RunOnOpenClip(batch::Action::FixTags));
        let _ = workspace.update(Message::MediaViewer(
            crate::features::media_viewer::Message::Unloaded,
        ));
        assert_eq!(workspace.batch().current(), Some(first));

        let second = (0..3)
            .map(|i| file_id_at(&workspace, i))
            .find(|id| *id != first)
            .expect("another clip");
        let index = (0..3)
            .find(|i| file_id_at(&workspace, *i) == second)
            .expect("its row");
        let _ = workspace.update(Message::Folder(folder::Message::SelectFile(index)));
        flush_file_opened(&mut workspace);
        let _ = workspace.update(Message::RunOnOpenClip(batch::Action::FixTags));
        assert_eq!(
            workspace.clip_actions().subtitles,
            crate::features::file_workspace::ClipAction::Idle
        );
        assert_eq!(
            workspace.clip_action(batch::Action::FixTags, second),
            crate::features::file_workspace::ClipAction::Queued
        );

        let _ = workspace.update(Message::BatchItemDone {
            id: first,
            result: Box::new(ItemResult::new(ItemStatus::Skipped, None)),
        });
        assert!(
            !workspace.is_batch_running(),
            "it waits for the end to be reported"
        );
        assert_eq!(
            workspace.clip_action(batch::Action::FixTags, second),
            crate::features::file_workspace::ClipAction::Queued
        );
        let _ = workspace.update(Message::BatchFinished);
        assert_eq!(workspace.batch().current(), Some(second), "its turn");
        assert_eq!(workspace.batch().progress().map(|p| p.total), Some(1));
    }

    /// A run that waits for its turn is listed, and pressing its button again (or Remove in the
    /// list) takes it back: it does not start when the job ends.
    #[test]
    fn a_waiting_run_is_listed_and_can_be_withdrawn() {
        let test_dir = TestDirectory::new(3);
        let mut workspace = test_workspace();
        let _ = workspace.update(Message::FolderLoaded {
            directory: test_dir.directory(),
            target_file: Some(test_dir.target_file()),
        });
        flush_file_opened(&mut workspace);
        let first = workspace
            .file_workspace()
            .file()
            .map(|f| f.id())
            .expect("open");
        let _ = workspace.update(Message::RunOnOpenClip(batch::Action::FixTags));
        let _ = workspace.update(Message::MediaViewer(
            crate::features::media_viewer::Message::Unloaded,
        ));
        let index = (0..3)
            .find(|i| file_id_at(&workspace, *i) != first)
            .expect("another row");
        let second = file_id_at(&workspace, index);
        let _ = workspace.update(Message::Folder(folder::Message::SelectFile(index)));
        flush_file_opened(&mut workspace);
        let _ = workspace.update(Message::RunOnOpenClip(batch::Action::FixTags));
        assert_eq!(
            workspace.waiting_runs(),
            vec![(batch::Action::FixTags, second)]
        );

        // The same button again takes the run back.
        let _ = workspace.update(Message::RunOnOpenClip(batch::Action::FixTags));
        assert!(workspace.waiting_runs().is_empty());
        assert_eq!(
            workspace.clip_action(batch::Action::FixTags, second),
            crate::features::file_workspace::ClipAction::Idle
        );

        // Asked for again, then removed from the list: the job's end starts nothing.
        let _ = workspace.update(Message::RunOnOpenClip(batch::Action::FixTags));
        assert_eq!(workspace.waiting_runs().len(), 1);
        let _ = workspace.update(Message::Batch(batch::Message::Withdraw(
            batch::Action::FixTags,
            second,
        )));
        assert!(workspace.waiting_runs().is_empty());
        let _ = workspace.update(Message::BatchItemDone {
            id: first,
            result: Box::new(ItemResult::new(ItemStatus::Skipped, None)),
        });
        let _ = workspace.update(Message::BatchFinished);
        assert!(!workspace.is_batch_running(), "nothing was left to start");
    }

    /// A run whose key and clip length are still being read waits, shows as running and holds the
    /// checks meanwhile.
    #[test]
    fn a_run_waiting_for_its_reads_holds_the_checks_and_shows_as_running() {
        let test_dir = TestDirectory::new(2);
        let mut workspace = test_workspace();
        let _ = workspace.update(Message::FolderLoaded {
            directory: test_dir.directory(),
            target_file: Some(test_dir.target_file()),
        });
        flush_file_opened(&mut workspace);
        let open = workspace
            .file_workspace()
            .file()
            .map(|f| f.id())
            .expect("open");
        let _ = workspace.update(Message::RunOnOpenClip(batch::Action::DescribeAi));
        // The key and the length are still being read: it waits, and holds the checks.
        assert!(!workspace.is_batch_running());
        assert_eq!(
            workspace.clip_action(batch::Action::DescribeAi, open),
            crate::features::file_workspace::ClipAction::Running
        );
        assert!(workspace.is_blocked(&Message::Batch(batch::Message::CheckNone)));
    }

    /// "Suggest tags" on the open clip (#250) is a description run that suggests the folder's tags
    /// whatever Settings say. Its button shows the run (so does the describe button: it is the same
    /// run), a second press takes it back, and a run that cannot start (no key) leaves nothing
    /// behind. A description already waiting in the line becomes a "Suggest tags" run.
    #[test]
    fn suggest_tags_on_the_open_clip_is_a_run_that_can_be_withdrawn() {
        use crate::features::file_workspace::ClipAction;
        let test_dir = TestDirectory::new(2);
        let mut workspace = test_workspace();
        let _ = workspace.update(Message::FolderLoaded {
            directory: test_dir.directory(),
            target_file: Some(test_dir.target_file()),
        });
        flush_file_opened(&mut workspace);
        let open = workspace
            .file_workspace()
            .file()
            .map(|f| f.id())
            .expect("open");

        let list = workspace.file_workspace.tag_list_mut();
        list.set_checked_by_name("night", true);
        list.set_checked_by_name("night", false);

        let _ = workspace.update(Message::SuggestTagsOnOpenClip);
        assert_eq!(workspace.suggest_tags_state(open), ClipAction::Running);
        assert_eq!(
            workspace.clip_action(batch::Action::DescribeAi, open),
            ClipAction::Running
        );
        assert_eq!(
            workspace.clip_actions().suggest_tags,
            ClipAction::Running,
            "the button of the clip shows it"
        );

        // Pressed again: the button takes the run back.
        let _ = workspace.update(Message::SuggestTagsOnOpenClip);
        assert_eq!(workspace.suggest_tags_state(open), ClipAction::Idle);
        assert_eq!(
            workspace.clip_action(batch::Action::DescribeAi, open),
            ClipAction::Idle
        );

        // Asked for again, but the key is missing: it ends, and nothing stays marked.
        let _ = workspace.update(Message::SuggestTagsOnOpenClip);
        let which = frename_core::ai::key_of(workspace.batch().actions().ai_model_and_language().0);
        let _ = workspace.update(Message::Batch(batch::Message::Action(
            batch::ActionMessage::DescribeAi(batch::describe_ai::Message::KeyState(
                which,
                frename_core::ai::key::KeyState::Missing,
            )),
        )));
        assert!(!workspace.is_batch_running());
        assert_eq!(workspace.suggest_tags_state(open), ClipAction::Idle);
    }

    /// A "Suggest tags" asked for while a plain description waits in the line makes that run the
    /// "Suggest tags" run; and a folder that changes meanwhile leaves no flag behind for the next
    /// ordinary description job.
    #[test]
    fn suggest_tags_joins_a_waiting_description_and_leaves_no_flag_behind() {
        use crate::features::file_workspace::ClipAction;
        let tags_requested = |w: &FolderWorkspace| match w.batch().operation() {
            Some(batch::Operation::DescribeAi(run)) => run.tags_requested,
            _ => false,
        };
        let test_dir = TestDirectory::new(2);
        let mut workspace = test_workspace();
        let _ = workspace.update(Message::FolderLoaded {
            directory: test_dir.directory(),
            target_file: Some(test_dir.target_file()),
        });
        flush_file_opened(&mut workspace);
        let open = workspace
            .file_workspace()
            .file()
            .map(|f| f.id())
            .expect("open");
        let list = workspace.file_workspace.tag_list_mut();
        list.set_checked_by_name("night", true);
        list.set_checked_by_name("night", false);

        // A plain description is asked for, then the tags: it is the same run.
        let _ = workspace.update(Message::RunOnOpenClip(batch::Action::DescribeAi));
        assert_eq!(workspace.suggest_tags_state(open), ClipAction::Idle);
        let _ = workspace.update(Message::SuggestTagsOnOpenClip);
        assert_eq!(workspace.suggest_tags_state(open), ClipAction::Running);
        assert!(tags_requested(&workspace), "the run that prepares suggests");

        // The folder changes while it prepares: nothing is left for the next job.
        workspace.forget_solo();
        assert_eq!(workspace.suggest_tags_state(open), ClipAction::Idle);
        assert!(!tags_requested(&workspace), "no flag stays for a later job");
    }

    /// A run that cannot start (no key) ends its preparing: the panel's selection and checks come
    /// back, and nothing is held any more.
    #[test]
    fn a_run_without_a_key_gives_the_panels_selection_back() {
        let test_dir = TestDirectory::new(2);
        let mut workspace = test_workspace();
        let _ = workspace.update(Message::FolderLoaded {
            directory: test_dir.directory(),
            target_file: Some(test_dir.target_file()),
        });
        flush_file_opened(&mut workspace);
        let open = workspace
            .file_workspace()
            .file()
            .map(|f| f.id())
            .expect("open");
        let other = (0..2)
            .map(|i| file_id_at(&workspace, i))
            .find(|id| *id != open)
            .expect("another clip");
        let _ = workspace.update(Message::Batch(batch::Message::SelectAction(
            batch::Action::Rotate,
        )));
        let _ = workspace.update(Message::Batch(batch::Message::CheckAll(vec![other])));

        let _ = workspace.update(Message::RunOnOpenClip(batch::Action::DescribeAi));
        assert!(workspace.is_blocked(&Message::Batch(batch::Message::CheckNone)));
        let which = frename_core::ai::key_of(workspace.batch().actions().ai_model_and_language().0);
        let _ = workspace.update(Message::Batch(batch::Message::Action(
            batch::ActionMessage::DescribeAi(batch::describe_ai::Message::KeyState(
                which,
                frename_core::ai::key::KeyState::Missing,
            )),
        )));
        assert!(!workspace.is_batch_running(), "nothing was started");
        assert!(!workspace.is_blocked(&Message::Batch(batch::Message::CheckNone)));
        assert_eq!(workspace.batch().action(), batch::Action::Rotate);
        assert!(workspace.batch().is_checked(other));
        assert!(!workspace.batch().is_checked(open));
        assert_eq!(
            workspace.clip_action(batch::Action::DescribeAi, open),
            crate::features::file_workspace::ClipAction::Idle
        );
    }

    /// A Prepare clips run that stopped remembers the clips it did not reach, by name, and
    /// offers exactly those again; a run that reached them all remembers none.
    #[test]
    fn a_stopped_prepare_run_offers_the_clips_it_left() {
        let test_dir = TestDirectory::new(3);
        let mut workspace = batch_workspace(&test_dir);
        let _ = workspace.update(Message::Batch(batch::Message::SelectAction(
            batch::Action::PrepareClips,
        )));
        // The subtitles step needs a plan read from real headers; this test is about the left clips.
        let _ = workspace.update(Message::Batch(batch::Message::Action(
            batch::ActionMessage::PrepareClips(batch::pipeline::Message::SetSubtitles(false)),
        )));
        // The clip lengths the description step asked for come in.
        let probes = (0..3)
            .map(|i| {
                (
                    file_id_at(&workspace, i),
                    batch::describe_ai::Probe {
                        duration_s: Some(60.0),
                        subtitle_bytes: 0,
                    },
                )
            })
            .collect();
        let _ = workspace.update(Message::Batch(batch::Message::Action(
            batch::ActionMessage::DescribeAi(batch::describe_ai::Message::Probed(probes)),
        )));
        let _ = workspace.update(Message::Batch(batch::Message::Run));
        assert!(workspace.is_batch_running());
        let _ = workspace.update(Message::MediaViewer(
            crate::features::media_viewer::Message::Unloaded,
        ));
        let _ = workspace.update(Message::Batch(batch::Message::Cancel));
        let first = file_id_at(&workspace, 0);
        let _ = workspace.update(Message::BatchItemDone {
            id: first,
            result: Box::new(ItemResult::new(ItemStatus::Done, None)),
        });
        let _ = workspace.update(Message::BatchFinished);

        let left: Vec<String> = (1..3)
            .map(|i| {
                workspace
                    .directory()
                    .and_then(|d| d.files_in_order().nth(i))
                    .and_then(|f| f.file_path().file_name())
                    .map(|n| n.to_string_lossy().into_owned())
                    .expect("a name")
            })
            .collect();
        assert_eq!(workspace.left_names(), left);

        // The next time, with the checks changed, Check them checks exactly those.
        let _ = workspace.update(Message::Batch(batch::Message::CheckNone));
        let _ = workspace.update(Message::Batch(batch::Message::Action(
            batch::ActionMessage::CheckLeft,
        )));
        assert!(!workspace.batch().is_checked(first));
        assert!(workspace.batch().is_checked(file_id_at(&workspace, 1)));
        assert!(workspace.batch().is_checked(file_id_at(&workspace, 2)));
    }

    /// What the job holds back says so, instead of doing nothing.
    #[test]
    fn what_a_job_holds_back_tells_the_editor_why() {
        let test_dir = TestDirectory::new(3);
        let mut workspace = batch_workspace(&test_dir);
        let _ = workspace.update(Message::Batch(batch::Message::Run));
        let _ = workspace.update(Message::MediaViewer(
            crate::features::media_viewer::Message::Unloaded,
        ));
        let on_busy = Message::Folder(folder::Message::SelectFile(0));
        let clip = workspace.blocked_notice(&on_busy).expect("told");
        assert!(!clip.is_empty());
        let folder_note = workspace
            .blocked_notice(&Message::OpenFolderPicker)
            .expect("told");
        assert_ne!(clip, folder_note);
        assert_eq!(
            workspace.blocked_notice(&Message::Folder(folder::Message::SelectFile(1))),
            None,
            "an open clip is not held"
        );
    }

    /// The arrow keys of the list step over the clip in work instead of stopping at it.
    #[test]
    fn the_arrow_keys_step_over_the_clip_in_work() {
        let test_dir = TestDirectory::new(3);
        let mut workspace = batch_workspace(&test_dir);
        let _ = workspace.update(Message::Batch(batch::Message::Run));
        let _ = workspace.update(Message::MediaViewer(
            crate::features::media_viewer::Message::Unloaded,
        ));
        // The job is on file 0 (selected). Next is file 1: no skipping needed.
        assert_eq!(workspace.step_past_busy(true), None);
        let busy_second = file_id_at(&workspace, 1);
        let _ = workspace.update(Message::BatchItemDone {
            id: file_id_at(&workspace, 0),
            result: Box::new(ItemResult::new(ItemStatus::Skipped, None)),
        });
        assert_eq!(workspace.batch().current(), Some(busy_second));
        // File 0 is selected again; the next clip is the one in work: go to file 2.
        assert_eq!(workspace.step_past_busy(true), Some(Some(2)));
        assert_eq!(workspace.step_past_busy(false), None);
    }

    /// The open clip is the one in work: what edits it waits for the item to end.
    #[test]
    fn what_edits_the_clip_in_work_waits() {
        let test_dir = TestDirectory::new(2);
        let mut workspace = batch_workspace(&test_dir);
        let _ = workspace.update(Message::Batch(batch::Message::Run));
        // Not unloaded yet: the video still plays the clip the job has begun.
        let _ = workspace.update(Message::Folder(folder::Message::SetBatchMode(false)));
        assert!(workspace.open_clip_is_busy());
        assert!(workspace.is_blocked(&Message::RemoveTag));
        assert!(workspace.is_blocked(&Message::ToggleMediaFullscreen));
    }

    /// A cancelled job stops after the file in work and leaves the rest untouched.
    #[test]
    fn a_cancelled_batch_job_stops_after_the_file_in_work() {
        let test_dir = TestDirectory::new(3);
        let mut workspace = batch_workspace(&test_dir);
        let _ = workspace.update(Message::Batch(batch::Message::Run));
        let _ = workspace.update(Message::MediaViewer(
            crate::features::media_viewer::Message::Unloaded,
        ));

        let _ = workspace.update(Message::Batch(batch::Message::Cancel));
        let first = file_id_at(&workspace, 0);
        let done = ItemResult::new(ItemStatus::Done, None);
        let _ = workspace.update(Message::BatchItemDone {
            id: first,
            result: Box::new(done),
        });
        assert!(!workspace.is_batch_running());
        let progress = workspace.batch().progress().expect("report");
        assert_eq!((progress.finished, progress.total), (1, 3));
    }

    /// Typing the first character of a comment checks the commented tag; clearing the comment
    /// unchecks it; unchecking it by hand while the comment stays is respected.
    #[test]
    fn the_commented_tag_follows_a_comment_appearing_and_disappearing() {
        use iced::widget::text_editor::{Action, Edit};
        let test_dir = TestDirectory::new(1);
        let mut workspace = test_workspace();
        let _ = workspace.update(Message::FolderLoaded {
            directory: test_dir.directory(),
            target_file: Some(test_dir.target_file()),
        });
        flush_file_opened(&mut workspace);
        let tags = |w: &FolderWorkspace| {
            w.file_workspace()
                .tag_list()
                .file_snapshot()
                .tags()
                .to_vec()
        };

        let _ = workspace.update(Message::CommentAction(Action::Edit(Edit::Insert('g'))));
        assert_eq!(tags(&workspace), ["Commented"]);

        let id = workspace
            .file_workspace()
            .tag_list()
            .checked_tag_id_at(0)
            .expect("tag");
        let _ = workspace.update(Message::TagPanel(tag_panel::Message::ToggleTag(id)));
        let _ = workspace.update(Message::CommentAction(Action::Edit(Edit::Insert('o'))));
        assert!(
            tags(&workspace).is_empty(),
            "editing a comment leaves the tag to the user"
        );

        let _ = workspace.update(Message::CommentAction(Action::SelectAll));
        let _ = workspace.update(Message::CommentAction(Action::Edit(Edit::Delete)));
        let _ = workspace.update(Message::CommentAction(Action::Edit(Edit::Insert('x'))));
        assert_eq!(
            tags(&workspace),
            ["Commented"],
            "a new comment after clearing checks it again"
        );
    }

    /// Issue #125: a comment cleared in the box, then leaving the clip and coming back, showed
    /// the old comment again.
    #[test]
    fn a_cleared_comment_is_still_cleared_after_leaving_the_clip_and_coming_back() {
        use iced::widget::text_editor::{Action, Edit};
        let test_dir = TestDirectory::new(2);
        let mut workspace = test_workspace();
        let _ = workspace.update(Message::FolderLoaded {
            directory: test_dir.directory(),
            target_file: Some(test_dir.target_file()),
        });
        flush_file_opened(&mut workspace);
        let first = file_id_at(&workspace, 0);
        let leave_and_return = |workspace: &mut FolderWorkspace| {
            let _ = workspace.update(Message::Folder(folder::Message::SelectFile(1)));
            flush_file_opened(workspace);
            let _ = workspace.update(Message::MediaViewer(
                crate::features::media_viewer::Message::Unloaded,
            ));
            let _ = workspace.update(Message::Folder(folder::Message::SelectFile(0)));
            flush_file_opened(workspace);
            let _ = workspace.update(Message::MediaViewer(
                crate::features::media_viewer::Message::Unloaded,
            ));
        };
        let comment_of = |w: &FolderWorkspace| {
            w.directory()
                .and_then(|d| d.file_by_id(first))
                .map(|f| f.comment().to_string())
                .unwrap_or_default()
        };
        let shown = |w: &FolderWorkspace| w.file_workspace().tag_list().comment().to_string();

        let _ = workspace.update(Message::CommentAction(Action::Edit(Edit::Insert('o'))));
        let _ = workspace.update(Message::CommentAction(Action::Edit(Edit::Insert('k'))));
        leave_and_return(&mut workspace);
        assert_eq!(comment_of(&workspace), "ok", "the comment was saved");
        assert_eq!(
            shown(&workspace),
            "ok",
            "and shown when the clip is opened again"
        );

        let _ = workspace.update(Message::CommentAction(Action::SelectAll));
        let _ = workspace.update(Message::CommentAction(Action::Edit(Edit::Delete)));
        leave_and_return(&mut workspace);
        assert_eq!(comment_of(&workspace), "", "the cleared comment was saved");
        assert_eq!(
            shown(&workspace),
            "",
            "and the box is empty when it is opened again"
        );
    }

    /// The same, when the way back comes before the first clip's video has unloaded: its save is
    /// still waiting, so the clip must not open with the comment it had before the edit.
    #[test]
    fn a_comment_cleared_just_before_leaving_is_not_shown_again_while_its_save_waits() {
        use iced::widget::text_editor::{Action, Edit};
        let test_dir = TestDirectory::new(2);
        let mut workspace = test_workspace();
        let _ = workspace.update(Message::FolderLoaded {
            directory: test_dir.directory(),
            target_file: Some(test_dir.target_file()),
        });
        flush_file_opened(&mut workspace);
        let _ = workspace.update(Message::CommentAction(Action::Edit(Edit::Insert('o'))));
        let _ = workspace.update(Message::Folder(folder::Message::SelectFile(1)));
        flush_file_opened(&mut workspace);
        let _ = workspace.update(Message::MediaViewer(
            crate::features::media_viewer::Message::Unloaded,
        ));
        let _ = workspace.update(Message::Folder(folder::Message::SelectFile(0)));
        flush_file_opened(&mut workspace);
        let _ = workspace.update(Message::MediaViewer(
            crate::features::media_viewer::Message::Unloaded,
        ));
        assert_eq!(workspace.file_workspace().tag_list().comment(), "o");

        let _ = workspace.update(Message::CommentAction(Action::SelectAll));
        let _ = workspace.update(Message::CommentAction(Action::Edit(Edit::Delete)));
        // Away and straight back: no Unloaded in between.
        reopen_first_clip(&mut workspace);
        let _ = workspace.update(Message::MediaViewer(
            crate::features::media_viewer::Message::Unloaded,
        ));
        assert_eq!(
            workspace.file_workspace().tag_list().comment(),
            "",
            "the box shows the cleared comment"
        );
    }

    /// Batch mode shows batch actions instead of the open file, so tag edits do not reach it.
    #[test]
    fn batch_mode_does_not_edit_the_open_file() {
        let test_dir = TestDirectory::new(1);
        let mut workspace = batch_workspace(&test_dir);
        let tag_list = workspace.file_workspace().tag_list();
        let tag_id = tag_list
            .filtered_display_tag_ids()
            .iter()
            .find(|id| {
                tag_list
                    .get_tag(**id)
                    .map(|t| t.tag() == "pick")
                    .unwrap_or(false)
            })
            .copied()
            .expect("pick is a built-in tag");
        let _ = workspace.update(Message::TagPanel(tag_panel::Message::ToggleTag(tag_id)));
        let checked = workspace
            .file_workspace()
            .tag_list()
            .get_tag(tag_id)
            .map(|t| t.is_checked());
        assert_eq!(checked, Some(false));
    }

    /// Re-saving the selected file after an unload (re-clicking it, renaming it in place) must
    /// rename it before its media is opened again, so the player gets the new name rather
    /// than the one the file no longer has.
    #[test]
    fn unload_saves_the_selected_file_before_reopening_it() {
        let test_dir = TestDirectory::new(2);
        let mut workspace = test_workspace();
        let _ = workspace.update(Message::FolderLoaded {
            directory: test_dir.directory(),
            target_file: Some(test_dir.target_file()),
        });
        flush_file_opened(&mut workspace);

        let file = workspace.current_file().cloned().expect("a file is open");
        let mut snapshot = file.snapshot().clone();
        snapshot.set_tags(["Goat"]);
        workspace.inject_pending_rename(file.id(), snapshot);
        let _ = workspace.update(Message::MediaViewer(
            crate::features::media_viewer::Message::Unloaded,
        ));

        let selected = workspace
            .directory()
            .and_then(|d| d.selected_file())
            .expect("still selected");
        let name = selected
            .file_path()
            .file_name()
            .and_then(|n| n.to_str())
            .expect("name");
        assert!(
            name.starts_with("Goat."),
            "saved before reopening, got {name}"
        );
    }

    /// With the untagged filter on, a file leaves the list only once the cursor has left it,
    /// and the row it frees is taken by the file the cursor moved to — the selection does not
    /// jump to another row while the list shrinks.
    #[test]
    fn untagged_filter_keeps_the_cursor_row_when_a_file_is_tagged() {
        let test_dir = TestDirectory::new(3);
        let mut workspace = test_workspace();
        let _ = workspace.update(Message::FolderLoaded {
            directory: test_dir.directory(),
            target_file: Some(test_dir.target_file()),
        });
        flush_file_opened(&mut workspace);
        let _ = workspace.update(Message::Folder(folder::Message::SetUntaggedOnly(true)));

        let file_0_id = file_id_at(&workspace, 0);

        // Move to file_1; the deferred save then writes file_0's tags.
        let _ = workspace.update(Message::Folder(folder::Message::NextFile));
        flush_file_opened(&mut workspace);
        let snapshot =
            FileSnapshot::new(vec!["Comedy".to_string()], "file_0", ".mp4", "file_0.mp4");
        let _ = workspace.update(Message::FileUpdated {
            id: file_0_id,
            snapshot,
        });

        let dir = workspace.directory().expect("directory should be loaded");
        assert_eq!(
            dir.files_in_order().count(),
            2,
            "the file that got tags must leave the untagged list"
        );
        assert_eq!(
            dir.selected_index(),
            Some(0),
            "the cursor must keep the row freed by the tagged file"
        );
    }

    /// The file search narrows the list, and the file under the cursor stays listed so the
    /// selection keeps pointing at a real row while the query is typed.
    #[test]
    fn file_search_narrows_the_list() {
        let test_dir = TestDirectory::new(3);
        let mut workspace = test_workspace();
        let _ = workspace.update(Message::FolderLoaded {
            directory: test_dir.directory(),
            target_file: Some(test_dir.target_file()),
        });
        flush_file_opened(&mut workspace);

        let _ = workspace.update(Message::Folder(folder::Message::SetNameFilter(
            "file_2".to_string(),
        )));
        let dir = workspace.directory().expect("directory should be loaded");
        assert_eq!(
            dir.files_in_order().count(),
            2,
            "the match plus the selected file stay listed"
        );

        let _ = workspace.update(Message::Folder(folder::Message::SetNameFilter(
            String::new(),
        )));
        let dir = workspace.directory().expect("directory should be loaded");
        assert_eq!(
            dir.files_in_order().count(),
            3,
            "clearing the query restores the list"
        );
    }

    /// Verify that `save_and_reparse` (called by FileUpdated) updates the file path in the
    /// directory when tags change the file name.
    #[test]
    fn file_updated_renames_file_path_in_directory() {
        let test_dir = TestDirectory::new(2);
        let mut workspace = test_workspace();
        let _ = workspace.update(Message::FolderLoaded {
            directory: test_dir.directory(),
            target_file: Some(test_dir.target_file()),
        });
        flush_file_opened(&mut workspace);

        // Capture file_0's stable ID before navigation.
        let file_0_id = file_id_at(&workspace, 0);

        // Navigate to file_1.
        let _ = workspace.update(Message::Folder(folder::Message::SelectFile(1)));
        flush_file_opened(&mut workspace);

        // Apply FileUpdated with a snapshot that changes the name: "Comedy.file_0.mp4".
        let snapshot = frename_core::FileSnapshot::new(
            vec!["Comedy".to_string()],
            "file_0",
            ".mp4",
            "file_0.mp4",
        );
        let _ = workspace.update(Message::FileUpdated {
            id: file_0_id,
            snapshot,
        });

        // The directory should now track the file under its new path.
        let dir = workspace.directory().expect("directory should be loaded");
        let new_path = test_dir.file_path("Comedy.file_0.mp4");
        let file_renamed = dir
            .files_in_order()
            .any(|f| f.file_path() == new_path.as_path());
        assert!(
            file_renamed,
            "directory must track the renamed path Comedy.file_0.mp4"
        );
    }

    /// Issue #84: a save that would rename one file onto the name another already has must be
    /// refused, not silently overwrite it. `InMemoryFileTagger` mirrors `ProductionFileTagger`'s
    /// guard for exactly this (both check real files on disk for the target name).
    #[test]
    fn a_rename_onto_an_existing_files_name_is_refused() {
        let test_dir = TestDirectory::new(2);
        // TestDirectory's own files are virtual (never written to disk); write file_1 for real,
        // so the guard (which checks real files) has something on disk to find.
        std::fs::write(test_dir.file_path("file_1.mp4"), []).expect("write file_1");
        let mut workspace = test_workspace();
        let _ = workspace.update(Message::FolderLoaded {
            directory: test_dir.directory(),
            target_file: Some(test_dir.target_file()),
        });
        flush_file_opened(&mut workspace);
        let file_0_id = file_id_at(&workspace, 0);

        // Computes to "file_1.mp4" — the name the other real file on disk already has.
        let snapshot = FileSnapshot::new(Vec::<String>::new(), "file_1", ".mp4", "file_0.mp4");
        let _ = workspace.update(Message::FileUpdated {
            id: file_0_id,
            snapshot,
        });

        let dir = workspace.directory().expect("directory should be loaded");
        let file_0 = dir.file_by_id(file_0_id).expect("file_0 still tracked");
        assert_eq!(
            file_0.file_path(),
            test_dir.file_path("file_0.mp4").as_path(),
            "refused: file_0 must not take file_1's name"
        );
        assert!(
            test_dir.file_path("file_1.mp4").exists(),
            "the other file must survive untouched"
        );
    }

    #[test]
    fn new_file_names_follow_windows_rules() {
        let folder = frename_core::test_support::fresh_dir("rename");
        std::fs::write(folder.join("taken.mp4"), b"").expect("write");

        assert_eq!(
            crate::features::folder_workspace::state::check_new_file_name(
                &folder, "a.mp4", "b.mp4"
            ),
            Ok(())
        );
        assert!(
            crate::features::folder_workspace::state::check_new_file_name(&folder, "a.mp4", "")
                .is_err()
        );
        assert!(
            crate::features::folder_workspace::state::check_new_file_name(
                &folder, "a.mp4", "a:b.mp4"
            )
            .is_err()
        );
        assert!(
            crate::features::folder_workspace::state::check_new_file_name(
                &folder, "a.mp4", "a.mp4."
            )
            .is_err()
        );
        assert!(
            crate::features::folder_workspace::state::check_new_file_name(
                &folder,
                "a.mp4",
                "taken.mp4"
            )
            .is_err(),
            "must not overwrite"
        );
        assert_eq!(
            crate::features::folder_workspace::state::check_new_file_name(
                &folder,
                "taken.mp4",
                "TAKEN.mp4"
            ),
            Ok(()),
            "case-only rename"
        );
    }

    /// #416: a note names a long clip by its start and end.
    #[test]
    fn a_long_file_name_is_shortened_in_the_middle_for_a_note() {
        let long = format!("{}.webm", "я".repeat(122));
        let short = super::short_file_name(std::path::Path::new(&long));
        assert_eq!(short.chars().count(), 40);
        assert!(short.starts_with("яяя") && short.ends_with("я.webm") && short.contains('…'));
        assert_eq!(
            super::short_file_name(std::path::Path::new("/a/clip.mov")),
            "clip.mov"
        );
    }

    /// #568: a note's shortened name keeps every flag whole, before and after its "…".
    #[test]
    fn a_shortened_note_name_never_splits_a_flag() {
        use unicode_segmentation::UnicodeSegmentation;
        let long = format!("A{}.mov", "🇺🇸🇩🇪🇫🇷".repeat(12));
        let short = super::short_file_name(std::path::Path::new(&long));
        let (head, tail) = short.split_once('…').expect("shortened");
        for part in [head, tail] {
            let indicators = part
                .chars()
                .filter(|c| ('\u{1F1E6}'..='\u{1F1FF}').contains(c))
                .count();
            assert_eq!(indicators % 2, 0, "{part}");
        }
        assert_eq!(short.graphemes(true).count(), 40);
    }

    // --- Markers ---

    /// A marker key or list message with the playhead at `position_ms`.
    fn send_marker(
        workspace: &mut FolderWorkspace,
        msg: crate::features::markers::Message,
        position_ms: u64,
    ) {
        let _ = workspace.handle_marker(msg, position_ms);
    }

    /// A workspace on a folder whose files are real (tiny) videos, so they can hold markers.
    fn marker_workspace(test_dir: &TestDirectory, files: usize) -> FolderWorkspace {
        let clip = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("crates/frename-core/tests/fixtures/tiny.mov");
        for i in 0..files {
            std::fs::copy(&clip, test_dir.file_path(&format!("file_{i}.mp4"))).expect("clip");
        }
        let mut workspace = test_workspace();
        let _ = workspace.update(Message::FolderLoaded {
            directory: test_dir.directory(),
            target_file: Some(test_dir.target_file()),
        });
        flush_file_opened(&mut workspace);
        assert_eq!(workspace.file_workspace().markers(), Some(&[][..]));
        workspace
    }

    /// After an in-place rename the open file's own path is the old one until it is opened
    /// again, while the directory knows the new one at once. F12, Rotate, follow-up of undo and
    /// redo of a turn, marker AI, saving markers and exporting them read the clip's path through
    /// `open_clip_path` (#361). (The in-memory file backend keeps a renamed file under its old
    /// name on disk, so the effect of a wrong path cannot be seen through rotation here.)
    #[test]
    fn after_an_inline_rename_the_open_clip_path_is_the_new_name_not_the_files_own() {
        let test_dir = TestDirectory::new(1);
        let mut workspace = marker_workspace(&test_dir, 1);
        let _ = workspace.update(Message::Folder(folder::Message::StartRename(0)));
        let _ = workspace.update(Message::Folder(folder::Message::RenameInput(
            "renamed.mp4".to_string(),
        )));
        let _ = workspace.update(Message::Folder(folder::Message::SubmitRename));
        flush_file_opened(&mut workspace);
        // The player lets go of the file, the runtime renames it and reports `FileUpdated`.
        let _ = workspace.update(Message::MediaViewer(
            crate::features::media_viewer::Message::Unloaded,
        ));
        let (id, snapshot) = workspace.file_workspace().get_snapshot().expect("open");
        let _ = workspace.update(Message::FileUpdated { id, snapshot });
        let name = |path: &std::path::Path| {
            path.file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default()
        };
        let own = workspace.file_workspace().file().expect("open");
        assert_eq!(name(own.file_path()), "file_0.mp4", "the stale path");
        assert_eq!(
            name(&workspace.open_clip_path().expect("open")),
            "renamed.mp4"
        );
    }

    /// #642: a name typed in the name box is written as typed, also when it only changes the
    /// spacing after the tags or stray dots of the name the clip has.
    #[test]
    fn a_typed_name_is_written_as_typed_even_when_only_its_spacing_changes() {
        let test_dir = TestDirectory::new(1);
        let mut workspace = marker_workspace(&test_dir, 1);
        let rename = |workspace: &mut FolderWorkspace, typed: &str| {
            let _ = workspace.update(Message::Folder(folder::Message::StartRename(0)));
            let _ = workspace.update(Message::Folder(folder::Message::RenameInput(
                typed.to_string(),
            )));
            let _ = workspace.update(Message::Folder(folder::Message::SubmitRename));
            flush_file_opened(workspace);
            let _ = workspace.update(Message::MediaViewer(
                crate::features::media_viewer::Message::Unloaded,
            ));
            let (id, snapshot) = workspace.file_workspace().get_snapshot().expect("open");
            let _ = workspace.update(Message::FileUpdated { id, snapshot });
            workspace
                .open_clip_path()
                .and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()))
                .unwrap_or_default()
        };
        assert_eq!(
            rename(&mut workspace, "Food. Goat. file_0.mp4"),
            "Food. Goat. file_0.mp4"
        );
        assert_eq!(
            rename(&mut workspace, "Food.Goat.file_0.mp4"),
            "Food.Goat.file_0.mp4"
        );
        assert_eq!(
            rename(&mut workspace, "Food.  Goat..file_0.mp4"),
            "Food.  Goat..file_0.mp4"
        );
    }

    /// #647: the name box checks the name the save writes, the typed one: `Food. Goat. b.mp4`
    /// is free although another clip is `Food.Goat.b.mp4`, which only spells the same.
    #[test]
    fn a_typed_name_is_checked_as_typed_not_as_rebuilt() {
        let test_dir = TestDirectory::new(1);
        let mut workspace = marker_workspace(&test_dir, 1);
        std::fs::write(test_dir.file_path("Food.Goat.b.mp4"), b"another clip").expect("write");
        let _ = workspace.update(Message::Folder(folder::Message::StartRename(0)));
        let _ = workspace.update(Message::Folder(folder::Message::RenameInput(
            "Food. Goat. b.mp4".to_string(),
        )));
        let _ = workspace.update(Message::Folder(folder::Message::SubmitRename));
        assert!(
            workspace.inline_rename.is_none(),
            "accepted, not refused as taken"
        );
    }

    /// Ctrl+Alt+→ / ← turn the open video, each press one undo step; a file that has no
    /// rotation flag is left alone and nothing goes into the history.
    #[test]
    fn rotating_the_open_video_undoes_and_redoes() {
        let test_dir = TestDirectory::new(1);
        let mut workspace = marker_workspace(&test_dir, 1);
        let file = test_dir.target_file();
        let degrees = || {
            frename_core::FileTagger::video_rotation(&file)
                .expect("rotation")
                .degrees()
        };
        assert_eq!(degrees(), 0);
        let _ = workspace.update(Message::RotateVideo(1));
        let _ = workspace.update(Message::RotateVideo(1));
        let _ = workspace.update(Message::RotateVideo(-1));
        assert_eq!(degrees(), 90);
        let _ = workspace.update(Message::Undo);
        assert_eq!(degrees(), 180);
        let _ = workspace.update(Message::Undo);
        let _ = workspace.update(Message::Undo);
        assert_eq!(degrees(), 0);
        let _ = workspace.update(Message::Redo);
        assert_eq!(degrees(), 90);

        // A turn that fails pushes nothing: the redo step is still there.
        let _ = workspace.update(Message::Undo);
        assert!(workspace.history.can_redo());
        std::fs::write(&file, [0u8; 64]).expect("damage the file");
        let _ = workspace.update(Message::RotateVideo(1));
        assert!(workspace.history.can_redo());
    }

    /// Turn, then undo before the reopen from the turn has landed: the undo starts a reopen of
    /// its own (which reads the upright file), so the turn's reopen, now stale, is dropped
    /// instead of showing a turn the file no longer has.
    #[test]
    fn undoing_a_turn_before_its_reopen_lands_reopens_again() {
        let test_dir = TestDirectory::new(1);
        let mut workspace = marker_workspace(&test_dir, 1);
        let loads = |w: &FolderWorkspace| w.media_viewer.video_loads_started();
        let before = loads(&workspace);
        let _ = workspace.update(Message::RotateVideo(1));
        assert_eq!(loads(&workspace), before + 1, "the turn reopens the video");
        let _ = workspace.update(Message::Undo);
        assert_eq!(
            loads(&workspace),
            before + 2,
            "the undo reopens it again, once"
        );
        // No refresh of the open file: it would unload the video to save the file while the
        // reopen is still opening it.
        assert!(workspace.pending_file_updates.is_empty());
        let degrees = || {
            frename_core::FileTagger::video_rotation(&test_dir.target_file()).map(|r| r.degrees())
        };
        assert_eq!(degrees(), Ok(0));
        let _ = workspace.update(Message::Redo);
        assert_eq!(loads(&workspace), before + 3, "the redo reopens it once");
        assert!(workspace.pending_file_updates.is_empty());
        assert_eq!(degrees(), Ok(90));
    }

    /// Issue #161: `Home` taken by a text field goes to the start of the clip only while the
    /// note says Home starts it over, and never while a file name is being typed (the focus of
    /// its field decides, so with a rename open on another row Home still reaches the clip);
    /// otherwise the field keeps it.
    #[test]
    fn home_from_a_text_field_starts_the_clip_over_only_while_the_note_says_so() {
        let test_dir = TestDirectory::new(1);
        let mut workspace = marker_workspace(&test_dir, 1);
        assert_eq!(
            workspace.update(Message::GoToStartWhileTyping).units(),
            0,
            "no note: the field keeps Home"
        );
        workspace.media_viewer_mut().pretend_resume_note();
        assert!(workspace.media_viewer().resume_note_shown());
        // The comment box check: a widget operation, then the message.
        assert_eq!(workspace.update(Message::GoToStartWhileTyping).units(), 1);
        let _ = workspace.update(Message::Folder(folder::Message::StartRename(0)));
        assert!(workspace.inline_rename.is_some(), "renaming by hand");
        // A rename open on another row does not hold the key: the focus of its field decides,
        // so the check is asked (a widget operation) instead of dropping Home.
        assert_eq!(
            workspace.update(Message::GoToStartWhileTyping).units(),
            1,
            "the rename field's focus decides"
        );
        assert_eq!(workspace.update(Message::GoToStartUnlessWriting).units(), 1);
    }

    /// In batch mode `Ctrl+Alt+→` after typing in the file filter still turns the video. Batch
    /// mode no longer skips the question (#621): the key becomes one focus question (one unit;
    /// `focused_among` always answers, its `finish` gives `Outcome::Some`), and with no field
    /// focused the turn is applied. Widget operations do not run here, so the answer is fed in.
    #[test]
    fn a_turn_while_typing_in_batch_mode_still_turns_the_clip() {
        let test_dir = TestDirectory::new(1);
        let mut workspace = marker_workspace(&test_dir, 1);
        let _ = workspace.update(Message::Folder(folder::Message::SetBatchMode(true)));
        assert!(workspace.batch.is_active());
        let task = workspace.update(Message::RotateVideoWhileTyping(1));
        // One focus question.
        assert_eq!(task.units(), 1);
        let _ = workspace.update(keep_or_send(None, Message::RotateVideo(1)));
        let rotation = frename_core::FileTagger::video_rotation(&test_dir.target_file());
        assert_eq!(rotation.map(|r| r.degrees()), Ok(90));
    }

    /// Typing in batch mode's notes box keeps Ctrl+Alt+←/→, Alt+←/→ and Home: the clip is not
    /// turned, stepped or sent to its start (#591).
    #[test]
    fn the_notes_box_keeps_the_keys_it_types_with() {
        let test_dir = TestDirectory::new(1);
        let mut workspace = marker_workspace(&test_dir, 1);
        let _ = workspace.update(Message::Folder(folder::Message::SetBatchMode(true)));
        let _ = workspace.update(Message::NotesFocused(true));
        workspace.media_viewer_mut().pretend_resume_note();
        for message in [
            Message::RotateVideoWhileTyping(1),
            Message::StepFrameWhileTyping(crate::features::video_controls::FrameStep::Forward),
            Message::GoToStartWhileTyping,
        ] {
            assert_eq!(workspace.update(message).units(), 0, "the notes keep it");
        }
        // Out of the box, the writing fields are asked again.
        let _ = workspace.update(Message::NotesFocused(false));
        assert_eq!(
            workspace.update(Message::RotateVideoWhileTyping(1)).units(),
            1
        );
    }

    #[test]
    fn a_turn_note_says_what_was_pressed_when_the_clip_was_already_turned() {
        use crate::features::rotation_text::turned;
        use frename_core::Rotation;
        let right = Rotation::UPRIGHT.turned(1);
        assert_eq!(turned(1, right), "Rotation: 90° right");
        assert_eq!(
            turned(1, right.turned(1)),
            "Turned 90° right · rotation now 180°"
        );
        assert_eq!(
            turned(-1, Rotation::UPRIGHT),
            "Turned 90° left · rotation now none"
        );
    }

    /// Typing `text` into the open marker row's name field.
    fn type_name(text: &str) -> crate::features::markers::Message {
        crate::features::markers::Message::NameAction(iced::widget::text_editor::Action::Edit(
            iced::widget::text_editor::Edit::Paste(std::sync::Arc::new(text.to_string())),
        ))
    }

    fn marker_names(workspace: &FolderWorkspace) -> Vec<(u64, String)> {
        workspace
            .file_workspace()
            .markers()
            .unwrap_or_default()
            .iter()
            .map(|m| (m.start_ms, m.name.clone()))
            .collect()
    }

    // Issue #174: "Describe with AI" on a marker. The request's task is not run in tests: its
    // answer is handed in as the message the task would end with.

    /// The answer the request on its way for `guid` would end with.
    fn answer(
        workspace: &FolderWorkspace,
        guid: &str,
        outcome: crate::features::markers::MomentOutcome,
    ) -> Message {
        Message::MarkerDescribed {
            file: workspace.file_workspace().file().expect("open").id(),
            guid: guid.to_string(),
            request: workspace.markers().request_of(guid).expect("on its way"),
            outcome,
        }
    }

    fn described(
        workspace: &FolderWorkspace,
        guid: &str,
        name: &str,
        description: &str,
    ) -> Message {
        answer(
            workspace,
            guid,
            crate::features::markers::MomentOutcome::Described {
                name: name.to_string(),
                description: description.to_string(),
            },
        )
    }

    fn marker_texts(workspace: &FolderWorkspace) -> Vec<(String, String)> {
        workspace
            .file_workspace()
            .markers()
            .unwrap_or_default()
            .iter()
            .map(|m| (m.name.clone(), m.comment.clone()))
            .collect()
    }

    fn only_guid(workspace: &FolderWorkspace) -> String {
        let markers = workspace.file_workspace().markers().unwrap_or_default();
        assert_eq!(markers.len(), 1);
        markers[0].guid.clone().expect("editable")
    }

    #[test]
    fn a_described_marker_is_named_and_described_in_one_undo_step() {
        use crate::features::markers::Message as M;
        let test_dir = TestDirectory::new(1);
        let mut workspace = marker_workspace(&test_dir, 1);
        send_marker(&mut workspace, M::Add, 1_000);
        let guid = only_guid(&workspace);

        send_marker(&mut workspace, M::Describe(guid.clone()), 0);
        assert!(workspace.markers().is_describing(&guid));
        let _ = workspace.update(described(&workspace, &guid, "Lion", "A lion walks past."));
        assert!(!workspace.markers().is_describing(&guid));
        assert_eq!(
            marker_texts(&workspace),
            [("Lion".to_string(), "A lion walks past.".to_string())]
        );

        let _ = workspace.update(Message::Undo);
        assert_eq!(marker_texts(&workspace), [(String::new(), String::new())]);
        assert_eq!(
            marker_names(&workspace),
            [(1_000, String::new())],
            "only the AI's text was undone"
        );
        let _ = workspace.update(Message::Redo);
        assert_eq!(
            marker_texts(&workspace),
            [("Lion".to_string(), "A lion walks past.".to_string())]
        );
    }

    #[test]
    fn a_marker_name_typed_by_the_editor_is_kept() {
        use crate::features::markers::Message as M;
        let test_dir = TestDirectory::new(1);
        let mut workspace = marker_workspace(&test_dir, 1);
        send_marker(&mut workspace, M::Add, 1_000);
        send_marker(&mut workspace, M::Add, 1_000);
        send_marker(&mut workspace, type_name("Mine"), 1_000);
        let guid = only_guid(&workspace);

        // Its row is still open while the answer comes: the typed name is a step of its own.
        send_marker(&mut workspace, M::Describe(guid.clone()), 1_000);
        let _ = workspace.update(described(&workspace, &guid, "Lion", "A lion walks past."));
        assert!(!workspace.markers().is_editing());
        assert_eq!(
            marker_texts(&workspace),
            [("Mine".to_string(), "A lion walks past.".to_string())]
        );
        let _ = workspace.update(Message::Undo);
        assert_eq!(
            marker_texts(&workspace),
            [("Mine".to_string(), String::new())]
        );
    }

    #[test]
    fn a_stopped_request_and_one_for_a_clip_left_are_dropped() {
        use crate::features::markers::Message as M;
        let test_dir = TestDirectory::new(2);
        let mut workspace = marker_workspace(&test_dir, 2);
        send_marker(&mut workspace, M::Add, 1_000);
        let guid = only_guid(&workspace);

        send_marker(&mut workspace, M::Describe(guid.clone()), 0);
        let stopped = described(&workspace, &guid, "Lion", "A lion.");
        send_marker(&mut workspace, M::StopDescribing(guid.clone()), 0);
        assert!(!workspace.markers().any_describing());
        let _ = workspace.update(stopped);
        assert_eq!(marker_texts(&workspace), [(String::new(), String::new())]);

        // Asked again, then the clip is left before the answer comes.
        send_marker(&mut workspace, M::Describe(guid.clone()), 0);
        let answer = described(&workspace, &guid, "Lion", "A lion.");
        let _ = workspace.update(Message::Folder(folder::Message::SelectFile(1)));
        flush_file_opened(&mut workspace);
        assert!(!workspace.markers().any_describing(), "leaving stopped it");
        let history = workspace.history.can_undo();
        let _ = workspace.update(answer);
        assert!(
            marker_texts(&workspace).is_empty(),
            "the other clip got nothing"
        );
        assert_eq!(workspace.history.can_undo(), history, "no step was pushed");
    }

    /// Review round 1: the late answer of a stopped request must not end the request sent after
    /// it for the same marker.
    #[test]
    fn a_stopped_requests_late_answer_does_not_take_the_next_ones_place() {
        use crate::features::markers::Message as M;
        let test_dir = TestDirectory::new(1);
        let mut workspace = marker_workspace(&test_dir, 1);
        send_marker(&mut workspace, M::Add, 1_000);
        let guid = only_guid(&workspace);

        send_marker(&mut workspace, M::Describe(guid.clone()), 0);
        let first = described(&workspace, &guid, "First", "The first answer.");
        send_marker(&mut workspace, M::StopDescribing(guid.clone()), 0);
        send_marker(&mut workspace, M::Describe(guid.clone()), 0);
        let second = described(&workspace, &guid, "Second", "The second answer.");

        let _ = workspace.update(first);
        assert!(workspace.markers().is_describing(&guid), "still waiting");
        assert_eq!(marker_texts(&workspace), [(String::new(), String::new())]);
        let _ = workspace.update(second);
        assert!(!workspace.markers().any_describing());
        assert_eq!(
            marker_texts(&workspace),
            [("Second".to_string(), "The second answer.".to_string())]
        );
    }

    /// A batch job closes the clip: its marker requests stop, and the job waits until the last
    /// one has let go of the clip, then starts by itself.
    #[test]
    fn a_batch_job_stops_marker_requests_and_waits_for_them() {
        use crate::features::markers::Message as M;
        let test_dir = TestDirectory::new(1);
        let mut workspace = marker_workspace(&test_dir, 1);
        send_marker(&mut workspace, M::Add, 1_000);
        let guid = only_guid(&workspace);
        let ids: Vec<FileId> = workspace
            .directory()
            .expect("dir")
            .files_in_order()
            .map(|f| f.id())
            .collect();
        let _ = workspace.update(Message::Batch(batch::Message::SetActive(true)));
        let _ = workspace.update(Message::Batch(batch::Message::CheckAll(ids)));

        send_marker(&mut workspace, M::Describe(guid.clone()), 0);
        let late = described(&workspace, &guid, "Lion", "A lion.");
        let _ = workspace.update(Message::Batch(batch::Message::Run));
        assert!(!workspace.markers().any_describing(), "stopped");
        assert!(!workspace.is_batch_running(), "waits for the request");
        send_marker(&mut workspace, M::Describe(guid.clone()), 0);
        assert!(
            !workspace.markers().any_describing(),
            "none starts meanwhile"
        );

        let _ = workspace.update(late);
        assert!(workspace.is_batch_running(), "started once it let go");
        assert_eq!(marker_texts(&workspace), [(String::new(), String::new())]);
    }

    /// Issue #207: a batch job waiting for marker requests starts as soon as each has let go of
    /// the clip, without their answers; the answers coming later change nothing.
    #[test]
    fn a_batch_job_starts_once_the_marker_requests_released_the_clip() {
        use crate::features::markers::Message as M;
        let test_dir = TestDirectory::new(1);
        let (mut workspace, guids) = unnamed_markers_workspace(&test_dir, 2);
        let ids: Vec<FileId> = workspace
            .directory()
            .expect("dir")
            .files_in_order()
            .map(|f| f.id())
            .collect();
        let _ = workspace.update(Message::Batch(batch::Message::SetActive(true)));
        let _ = workspace.update(Message::Batch(batch::Message::CheckAll(ids)));
        for guid in &guids {
            send_marker(&mut workspace, M::Describe(guid.clone()), 0);
        }
        let release = |workspace: &FolderWorkspace, guid: &str| Message::MarkerRequestReleased {
            guid: guid.to_string(),
            request: workspace.markers().request_of(guid).expect("on its way"),
        };
        let first = release(&workspace, &guids[0]);
        let second = release(&workspace, &guids[1]);
        let late = described(&workspace, &guids[0], "Lion", "A lion.");

        let _ = workspace.update(Message::Batch(batch::Message::Run));
        assert!(workspace.batch.is_waiting_for_markers());
        let _ = workspace.update(first.clone());
        assert!(workspace.batch.is_waiting_for_markers(), "one still reads");
        let _ = workspace.update(second);
        assert!(workspace.is_batch_running(), "no answer needed");
        assert_eq!(workspace.marker_requests, 2, "the answers are still due");

        // Said again, then answered: nothing breaks, the counts end at zero.
        let _ = workspace.update(first);
        let _ = workspace.update(late);
        assert_eq!(workspace.marker_requests, 1);
        assert!(workspace.marker_readers.is_empty());
        assert!(workspace.is_batch_running());
    }

    /// Issue #207: a save is refused as "the marker description was still reading the clip" only
    /// until the request has released it.
    #[test]
    fn a_request_reads_the_clip_only_until_it_is_released() {
        use crate::features::markers::{Message as M, MomentOutcome};
        let test_dir = TestDirectory::new(1);
        let mut workspace = marker_workspace(&test_dir, 1);
        send_marker(&mut workspace, M::Add, 1_000);
        let guid = only_guid(&workspace);
        assert!(!workspace.marker_reading_clip());
        send_marker(&mut workspace, M::Describe(guid.clone()), 0);
        assert!(workspace.marker_reading_clip(), "before it let go");
        let request = workspace.markers().request_of(&guid).expect("on its way");
        let _ = workspace.update(Message::MarkerRequestReleased {
            guid: guid.clone(),
            request,
        });
        assert!(!workspace.marker_reading_clip(), "after Released");
        assert_eq!(workspace.marker_requests, 1, "still waiting for the answer");
        let _ = workspace.update(answer(&workspace, &guid, MomentOutcome::Cancelled));
        assert_eq!(workspace.marker_requests, 0);
        assert!(!workspace.marker_reading_clip());
    }

    /// Issue #207: a request that ends before it released the clip (a failure, a stop) lets go
    /// of it by its answer, and a batch job waiting for it starts.
    #[test]
    fn a_request_that_never_released_lets_go_by_its_answer() {
        use crate::features::markers::{Message as M, MomentOutcome};
        let test_dir = TestDirectory::new(1);
        let mut workspace = marker_workspace(&test_dir, 1);
        send_marker(&mut workspace, M::Add, 1_000);
        let guid = only_guid(&workspace);
        let ids: Vec<FileId> = workspace
            .directory()
            .expect("dir")
            .files_in_order()
            .map(|f| f.id())
            .collect();
        let _ = workspace.update(Message::Batch(batch::Message::SetActive(true)));
        let _ = workspace.update(Message::Batch(batch::Message::CheckAll(ids)));
        send_marker(&mut workspace, M::Describe(guid.clone()), 0);
        let failed = answer(&workspace, &guid, MomentOutcome::Failed("boom".into()));
        let _ = workspace.update(Message::Batch(batch::Message::Run));
        assert!(workspace.batch.is_waiting_for_markers());
        let _ = workspace.update(failed);
        assert!(workspace.is_batch_running());
        assert_eq!(workspace.marker_requests, 0);
        assert!(workspace.marker_readers.is_empty());
    }

    #[test]
    fn ctrl_f2_opens_the_marker_list_to_show_the_request() {
        use crate::features::markers::Message as M;
        let test_dir = TestDirectory::new(1);
        let mut workspace = marker_workspace(&test_dir, 1);
        send_marker(&mut workspace, M::Add, 1_000);
        assert!(!workspace.media_viewer.marker_list_shown());
        send_marker(&mut workspace, M::DescribeAtPlayhead, 1_200);
        assert!(workspace.markers().is_describing(&only_guid(&workspace)));
        assert!(workspace.media_viewer.marker_list_shown());
    }

    #[test]
    fn no_key_sends_nothing_more_and_changes_nothing() {
        use crate::features::markers::{Message as M, MomentOutcome};
        let test_dir = TestDirectory::new(1);
        let mut workspace = marker_workspace(&test_dir, 1);
        send_marker(&mut workspace, M::Add, 1_000);
        let guid = only_guid(&workspace);
        let steps = workspace.history.can_undo();

        send_marker(&mut workspace, M::Describe(guid.clone()), 0);
        let _ = workspace.update(answer(&workspace, &guid, MomentOutcome::NoKey));
        assert!(
            !workspace.batch.actions().ai_key_missing(),
            "the settings read the key, not the request"
        );
        assert!(workspace.markers.no_key_said(), "said once");
        assert_eq!(marker_texts(&workspace), [(String::new(), String::new())]);
        assert_eq!(workspace.history.can_undo(), steps);
        // The settings' answer to the read the request asked for.
        let _ = workspace.update(Message::Batch(batch::Message::Action(
            batch::ActionMessage::DescribeAi(batch::describe_ai::Message::KeyState(
                frename_core::ai::key::ApiKey::Anthropic,
                frename_core::ai::key::KeyState::Missing,
            )),
        )));
        send_marker(&mut workspace, M::Describe(guid.clone()), 0);
        assert!(!workspace.markers().any_describing(), "nothing is sent");
    }

    /// Issue #208: a clip with `count` unnamed markers (and a named one at 40 s), their GUIDs in
    /// the list's order.
    fn unnamed_markers_workspace(
        test_dir: &TestDirectory,
        count: u64,
    ) -> (FolderWorkspace, Vec<String>) {
        let mut workspace = marker_workspace(test_dir, 1);
        for i in 0..count {
            let marker = frename_core::Marker::new(1_000 + i * 5_000);
            workspace.file_workspace.tag_list_mut().add_marker(marker);
        }
        let mut named = frename_core::Marker::new(40_000);
        named.name = "Mine".to_string();
        workspace.file_workspace.tag_list_mut().add_marker(named);
        let guids = workspace
            .file_workspace()
            .markers()
            .unwrap_or_default()
            .iter()
            .filter(|m| m.name.is_empty())
            .map(|m| m.guid.clone().expect("editable"))
            .collect::<Vec<_>>();
        assert_eq!(guids.len() as u64, count, "and one named");
        (workspace, guids)
    }

    #[test]
    fn describe_unnamed_sends_a_few_at_a_time_and_each_answer_is_its_own_undo_step() {
        use crate::features::markers::state_for_tests::MAX_DESCRIBING_AT_ONCE;
        use crate::features::markers::Message as M;
        let test_dir = TestDirectory::new(1);
        let (mut workspace, guids) = unnamed_markers_workspace(&test_dir, 5);
        assert_eq!(
            workspace.unnamed_marker_guids().len(),
            5,
            "the named marker is not counted"
        );

        send_marker(&mut workspace, M::DescribeUnnamed, 0);
        assert_eq!(workspace.markers().in_flight(), MAX_DESCRIBING_AT_ONCE);
        assert_eq!(workspace.markers().waiting_count(), 2);
        assert_eq!(workspace.marker_requests, 3);
        for guid in &guids[..3] {
            assert!(
                workspace.markers().request_of(guid).is_some(),
                "in list order"
            );
        }
        assert!(workspace.markers().is_waiting(&guids[3]));
        assert_eq!(
            workspace.unnamed_marker_guids().len(),
            0,
            "all on their way or waiting: nothing to offer twice"
        );
        send_marker(&mut workspace, M::DescribeUnnamed, 0);
        assert_eq!(
            workspace.marker_requests, 3,
            "asking again sends nothing more"
        );

        let _ = workspace.update(described(&workspace, &guids[0], "One", "First."));
        assert_eq!(workspace.markers().in_flight(), 3, "the next one went out");
        assert_eq!(workspace.markers().waiting_count(), 1);
        assert!(workspace.markers().request_of(&guids[3]).is_some());
        for (i, guid) in guids.iter().enumerate().skip(1) {
            let _ = workspace.update(described(&workspace, guid, &format!("N{i}"), "Text."));
        }
        assert!(!workspace.markers().any_describing());
        assert_eq!(workspace.marker_requests, 0);
        let names: Vec<_> = marker_names(&workspace)
            .into_iter()
            .map(|(_, n)| n)
            .collect();
        assert_eq!(names, ["One", "N1", "N2", "N3", "N4", "Mine"]);

        // One undo step per marker: the last answer goes first, the others stay.
        let _ = workspace.update(Message::Undo);
        let names: Vec<_> = marker_names(&workspace)
            .into_iter()
            .map(|(_, n)| n)
            .collect();
        assert_eq!(names, ["One", "N1", "N2", "N3", "", "Mine"]);
    }

    #[test]
    fn describe_unnamed_keeps_a_name_typed_while_the_marker_waits() {
        use crate::features::markers::Message as M;
        let test_dir = TestDirectory::new(1);
        let (mut workspace, guids) = unnamed_markers_workspace(&test_dir, 5);
        send_marker(&mut workspace, M::DescribeUnnamed, 0);
        // The fourth waits; the editor names it, and the fifth is in flight already (a slot
        // frees up), a name typed on one that is in flight is kept by the answer.
        workspace
            .file_workspace
            .tag_list_mut()
            .update_marker(&guids[3], |m| m.name = "Typed".to_string());
        let _ = workspace.update(described(&workspace, &guids[0], "One", "First."));
        assert!(
            !workspace.markers().is_describing(&guids[3]),
            "named meanwhile: not sent"
        );
        assert!(workspace.markers().request_of(&guids[4]).is_some());
        workspace
            .file_workspace
            .tag_list_mut()
            .update_marker(&guids[1], |m| m.name = "Mine too".to_string());
        let _ = workspace.update(described(&workspace, &guids[1], "Other", "Second."));
        let texts = marker_texts(&workspace);
        assert_eq!(texts[1], ("Mine too".to_string(), "Second.".to_string()));
        assert_eq!(texts[3].0, "Typed");
        assert_eq!(texts[3].1, "", "nothing was sent for it");
    }

    #[test]
    fn describe_unnamed_stops_one_waiting_all_or_the_rest_after_a_failure() {
        use crate::features::markers::{Message as M, MomentOutcome};
        let test_dir = TestDirectory::new(1);
        let (mut workspace, guids) = unnamed_markers_workspace(&test_dir, 6);

        // One waiting marker is stopped: its row is back to unnamed and it never goes out.
        send_marker(&mut workspace, M::DescribeUnnamed, 0);
        assert_eq!(workspace.markers().waiting_count(), 3);
        send_marker(&mut workspace, M::StopDescribing(guids[3].clone()), 0);
        assert!(!workspace.markers().is_describing(&guids[3]));
        assert_eq!(workspace.markers().waiting_count(), 2);

        // A failure ends the run: the rest stays unnamed, the ones on their way go on.
        let failed = MomentOutcome::Failed("Network error".to_string());
        let _ = workspace.update(answer(&workspace, &guids[0], failed));
        assert_eq!(workspace.markers().waiting_count(), 0);
        assert_eq!(workspace.markers().in_flight(), 2);
        assert_eq!(workspace.marker_requests, 2);

        // Stop all: the requests on their way too; their answers are dropped.
        let late = described(&workspace, &guids[1], "Lion", "A lion.");
        send_marker(&mut workspace, M::StopDescribingAll, 0);
        assert!(!workspace.markers().any_describing());
        let _ = workspace.update(late);
        assert!(marker_names(&workspace).iter().all(|(_, n)| n != "Lion"));
    }

    #[test]
    fn describe_unnamed_gives_one_failed_notice_per_run() {
        use crate::features::markers::{Message as M, MomentOutcome};
        let test_dir = TestDirectory::new(1);
        let (mut workspace, guids) = unnamed_markers_workspace(&test_dir, 3);
        send_marker(&mut workspace, M::DescribeUnnamed, 0);
        let failed = || MomentOutcome::Failed("Network error".to_string());
        let first = workspace.update(answer(&workspace, &guids[0], failed()));
        let second = workspace.update(answer(&workspace, &guids[1], failed()));
        let third = workspace.update(answer(&workspace, &guids[2], failed()));
        assert!(first.units() > second.units(), "the first says it");
        assert_eq!(second.units(), third.units(), "the others stay quiet");
        // A new request is a new run: it says its failure again.
        send_marker(&mut workspace, M::Describe(guids[0].clone()), 0);
        let again = workspace.update(answer(&workspace, &guids[0], failed()));
        assert_eq!(again.units(), first.units());
    }

    #[test]
    fn a_stopped_request_keeps_its_slot_until_its_answer_is_back() {
        use crate::features::markers::Message as M;
        let test_dir = TestDirectory::new(1);
        let (mut workspace, guids) = unnamed_markers_workspace(&test_dir, 5);
        send_marker(&mut workspace, M::DescribeUnnamed, 0);
        let stopped = described(&workspace, &guids[0], "One", "First.");
        send_marker(&mut workspace, M::StopDescribing(guids[0].clone()), 0);
        assert_eq!(workspace.marker_requests, 3, "it still reads the clip");
        assert_eq!(workspace.markers().in_flight(), 2);
        assert_eq!(workspace.markers().waiting_count(), 2);
        // Another answer frees a real slot only once: no fourth request alive.
        let _ = workspace.update(described(&workspace, &guids[1], "Two", "Second."));
        assert_eq!(workspace.marker_requests, 3, "one back, one sent");
        assert_eq!(workspace.markers().waiting_count(), 1);
        // The stopped one comes back: its answer is dropped and the slot is used.
        let _ = workspace.update(stopped);
        assert_eq!(workspace.marker_requests, 3);
        assert_eq!(workspace.markers().waiting_count(), 0);
        assert!(marker_names(&workspace).iter().all(|(_, n)| n != "One"));
    }

    #[test]
    fn describe_unnamed_with_no_key_sends_nothing_and_a_missing_key_found_out_ends_the_run() {
        use crate::features::markers::{Message as M, MomentOutcome};
        let test_dir = TestDirectory::new(1);
        let (mut workspace, guids) = unnamed_markers_workspace(&test_dir, 5);

        // Found out by the first answer: the queue is dropped, the notice said once.
        send_marker(&mut workspace, M::DescribeUnnamed, 0);
        let _ = workspace.update(answer(&workspace, &guids[0], MomentOutcome::NoKey));
        assert_eq!(workspace.markers().waiting_count(), 0);
        assert_eq!(workspace.markers().in_flight(), 2);
        let _ = workspace.update(answer(&workspace, &guids[1], MomentOutcome::NoKey));
        assert!(workspace.markers.no_key_said(), "said already");
        let _ = workspace.update(Message::Batch(batch::Message::Action(
            batch::ActionMessage::DescribeAi(batch::describe_ai::Message::KeyState(
                frename_core::ai::key::ApiKey::Anthropic,
                frename_core::ai::key::KeyState::Missing,
            )),
        )));
        let _ = workspace.update(answer(&workspace, &guids[2], MomentOutcome::NoKey));
        assert!(!workspace.markers().any_describing());

        // Known to be missing: nothing is queued or sent, Settings opens.
        let task = workspace.handle_marker(M::DescribeUnnamed, 0);
        assert!(!workspace.markers().any_describing());
        assert_eq!(workspace.marker_requests, 0);
        assert_eq!(task.units(), 2, "the notice and the settings");
    }

    #[test]
    fn describe_unnamed_asks_first_above_ten_markers_and_sends_nothing_until_told() {
        use crate::features::markers::Message as M;
        let test_dir = TestDirectory::new(1);
        let (mut workspace, _guids) = unnamed_markers_workspace(&test_dir, 11);
        send_marker(&mut workspace, M::DescribeUnnamed, 0);
        assert_eq!(workspace.markers().describe_all_asked(), Some(11));
        assert!(!workspace.markers().any_describing(), "asked, not sent");
        assert_eq!(workspace.marker_requests, 0);

        send_marker(&mut workspace, M::CancelDescribeUnnamed, 0);
        assert_eq!(workspace.markers().describe_all_asked(), None);
        assert!(!workspace.markers().any_describing());

        send_marker(&mut workspace, M::DescribeUnnamed, 0);
        send_marker(&mut workspace, M::ConfirmDescribeUnnamed, 0);
        assert_eq!(workspace.markers().describe_all_asked(), None);
        assert!(workspace.markers().any_describing(), "sent once confirmed");
        assert_eq!(workspace.marker_requests, 3);
    }

    #[test]
    fn describe_unnamed_asks_again_when_markers_were_added_while_it_asked() {
        use crate::features::markers::Message as M;
        let test_dir = TestDirectory::new(1);
        let (mut workspace, _guids) = unnamed_markers_workspace(&test_dir, 11);
        send_marker(&mut workspace, M::DescribeUnnamed, 0);
        assert_eq!(workspace.markers().describe_all_asked(), Some(11));
        workspace
            .file_workspace
            .tag_list_mut()
            .add_marker(frename_core::Marker::new(500));
        send_marker(&mut workspace, M::ConfirmDescribeUnnamed, 0);
        assert_eq!(workspace.marker_requests, 0, "the price shown was for 11");
        assert_eq!(workspace.markers().describe_all_asked(), Some(12));
        send_marker(&mut workspace, M::ConfirmDescribeUnnamed, 0);
        assert_eq!(workspace.marker_requests, 3);
    }

    #[test]
    fn a_question_about_few_markers_is_forgotten_so_a_growing_count_asks_afresh() {
        use crate::features::markers::Message as M;
        let test_dir = TestDirectory::new(1);
        let (mut workspace, guids) = unnamed_markers_workspace(&test_dir, 11);
        send_marker(&mut workspace, M::DescribeUnnamed, 0);
        for guid in &guids[..2] {
            workspace
                .file_workspace
                .tag_list_mut()
                .update_marker(guid, |m| m.name = "Named".to_string());
        }
        let _ = workspace.update(Message::SpinnerTick);
        assert_eq!(workspace.markers().describe_all_asked(), None);
    }

    #[test]
    fn escape_cancels_the_describe_all_question() {
        use crate::features::markers::Message as M;
        let test_dir = TestDirectory::new(1);
        let (mut workspace, _guids) = unnamed_markers_workspace(&test_dir, 11);
        send_marker(&mut workspace, M::DescribeUnnamed, 0);
        let _ = workspace.update(Message::EscapePressed);
        assert_eq!(workspace.markers().describe_all_asked(), None);
        assert_eq!(workspace.marker_requests, 0);
    }

    #[test]
    fn describe_unnamed_with_ten_markers_sends_at_once() {
        use crate::features::markers::Message as M;
        let test_dir = TestDirectory::new(1);
        let (mut workspace, _guids) = unnamed_markers_workspace(&test_dir, 10);
        send_marker(&mut workspace, M::DescribeUnnamed, 0);
        assert_eq!(workspace.markers().describe_all_asked(), None);
        assert_eq!(workspace.marker_requests, 3);
    }

    #[test]
    fn describe_unnamed_leaves_the_queue_with_the_clip() {
        use crate::features::markers::Message as M;
        let test_dir = TestDirectory::new(2);
        let (mut workspace, _guids) = unnamed_markers_workspace(&test_dir, 5);
        send_marker(&mut workspace, M::DescribeUnnamed, 0);
        assert!(workspace.markers().waiting_count() > 0);
        let _ = workspace.update(Message::Folder(folder::Message::SelectFile(1)));
        flush_file_opened(&mut workspace);
        assert!(
            !workspace.markers().any_describing(),
            "nothing waits for another clip"
        );
    }

    #[test]
    fn a_failed_request_or_nothing_new_leaves_the_marker_and_the_history() {
        use crate::features::markers::{Message as M, MomentOutcome};
        let test_dir = TestDirectory::new(1);
        let mut workspace = marker_workspace(&test_dir, 1);
        send_marker(&mut workspace, M::Add, 1_000);
        let guid = only_guid(&workspace);

        send_marker(&mut workspace, M::Describe(guid.clone()), 0);
        let failed = MomentOutcome::Failed("Network error".to_string());
        let _ = workspace.update(answer(&workspace, &guid, failed));
        assert!(!workspace.markers().any_describing());
        assert_eq!(marker_texts(&workspace), [(String::new(), String::new())]);

        send_marker(&mut workspace, M::Describe(guid.clone()), 0);
        let _ = workspace.update(described(&workspace, &guid, "Lion", "A lion."));
        send_marker(&mut workspace, M::Describe(guid.clone()), 0);
        let _ = workspace.update(described(&workspace, &guid, "Other", "A lion."));
        assert_eq!(
            marker_texts(&workspace),
            [("Lion".to_string(), "A lion.".to_string())]
        );
        let _ = workspace.update(Message::Undo);
        assert_eq!(
            marker_texts(&workspace),
            [(String::new(), String::new())],
            "nothing new pushed no step: one undo takes the first answer back"
        );
    }

    #[test]
    fn an_answer_for_a_marker_undone_meanwhile_is_dropped() {
        use crate::features::markers::Message as M;
        let test_dir = TestDirectory::new(1);
        let mut workspace = marker_workspace(&test_dir, 1);
        send_marker(&mut workspace, M::Add, 1_000);
        let guid = only_guid(&workspace);
        send_marker(&mut workspace, M::Describe(guid.clone()), 0);
        let late = described(&workspace, &guid, "Lion", "A lion.");
        let _ = workspace.update(Message::Undo);
        assert!(marker_texts(&workspace).is_empty(), "the add was undone");
        let _ = workspace.update(late);
        assert!(marker_texts(&workspace).is_empty());
        assert!(!workspace.markers().any_describing());
    }

    /// #831: of two clips of one name the first keeps `A001.markers.txt` (#495), also when the job
    /// was cancelled before the second and Retry runs the rest, at once or after waiting for the
    /// open clip's marker requests.
    #[test]
    fn retry_does_not_write_over_the_markers_text_of_the_cancelled_run() {
        use crate::features::batch::ItemProgress;
        use crate::features::markers::Message as M;
        for waits in [false, true] {
            let dir = frename_core::test_support::fresh_dir("export-markers-retry");
            let clips = [("A001.mov", "Original"), ("A001.mp4", "Proxy")].map(|(file, name)| {
                let path = dir.join(file);
                let fixture = Path::new(env!("CARGO_MANIFEST_DIR"))
                    .join("crates/frename-core/tests/fixtures/tiny.mov");
                std::fs::copy(fixture, &path).expect("copy fixture");
                let mut marker = frename_core::Marker::new(1_000);
                marker.name = name.to_string();
                frename_core::FileTagger::save_markers(&path, &[marker], &Default::default())
                    .expect("markers");
                path
            });
            let test_dir = TestDirectory::new(3);
            let mut workspace = marker_workspace(&test_dir, 3);
            send_marker(&mut workspace, M::Add, 1_000);
            let guid = only_guid(&workspace);
            let ids: Vec<FileId> = workspace
                .directory()
                .expect("dir")
                .files_in_order()
                .map(|f| f.id())
                .collect();
            for message in [
                batch::Message::SetActive(true),
                batch::Message::SelectAction(batch::Action::ExportMarkers),
                batch::Message::CheckAll(ids.clone()),
            ] {
                let _ = workspace.update(Message::Batch(message));
            }
            // The folder's own files are empty: the operation is run on the two clips by hand.
            assert!(workspace.batch.start(ids));
            let (id, operation, cancel) = workspace.batch.begin_next().expect("first");
            let first = operation.run(&clips[0], &cancel, &ItemProgress::default());
            assert_eq!(first.status, ItemStatus::Done);
            workspace.batch.finish(id, &first);
            workspace.batch.update(batch::Message::Cancel);
            assert!(workspace.batch.begin_next().is_none());

            let late = waits.then(|| {
                send_marker(&mut workspace, M::Describe(guid.clone()), 0);
                described(&workspace, &guid, "Lion", "A lion.")
            });
            let _ = workspace.update(Message::Batch(batch::Message::Retry));
            assert_eq!(workspace.batch.is_waiting_for_markers(), waits);
            if let Some(late) = late {
                let _ = workspace.update(late);
            }
            assert!(workspace.is_batch_running(), "the job took its next file");
            let (_, operation, cancel) = workspace.batch.begin_next().expect("the last");
            let second = operation.run(&clips[1], &cancel, &ItemProgress::default());
            assert_eq!(second.status, ItemStatus::Skipped, "waits: {waits}");
            let text = std::fs::read_to_string(dir.join("A001.markers.txt")).expect("text");
            assert!(text.contains("Original"), "waits: {waits}: {text}");
            let _ = std::fs::remove_dir_all(dir);
        }
    }

    /// Review round 2: a run that waited for marker requests and was then given up on (batch
    /// mode left, Cancel, other files) does not start when the requests are back.
    #[test]
    fn a_run_given_up_while_waiting_for_marker_requests_does_not_start() {
        use crate::features::markers::Message as M;
        let give_ups = [
            Message::Batch(batch::Message::SetActive(false)),
            Message::Batch(batch::Message::Cancel),
            Message::Batch(batch::Message::CheckNone),
        ];
        for give_up in give_ups {
            let test_dir = TestDirectory::new(1);
            let mut workspace = marker_workspace(&test_dir, 1);
            send_marker(&mut workspace, M::Add, 1_000);
            let guid = only_guid(&workspace);
            let ids: Vec<FileId> = workspace
                .directory()
                .expect("dir")
                .files_in_order()
                .map(|f| f.id())
                .collect();
            let _ = workspace.update(Message::Batch(batch::Message::SetActive(true)));
            let _ = workspace.update(Message::Batch(batch::Message::CheckAll(ids)));
            send_marker(&mut workspace, M::Describe(guid.clone()), 0);
            let late = described(&workspace, &guid, "Lion", "A lion.");
            let _ = workspace.update(Message::Batch(batch::Message::Run));
            assert!(
                workspace.batch.is_waiting_for_markers(),
                "the panel says so"
            );

            let _ = workspace.update(give_up.clone());
            assert!(!workspace.batch.is_waiting_for_markers(), "{give_up:?}");
            let _ = workspace.update(late);
            assert!(!workspace.is_batch_running(), "{give_up:?}: not started");
        }
    }

    /// Review round 3: a save meeting a marker request does not wait for it; when the save fails
    /// (here: the new name is taken, as a file still held open fails on Windows), it goes the way
    /// of every refused save: the file keeps its name on disk, its markers are written, and the
    /// request's answer still lands.
    #[test]
    fn a_save_refused_while_a_marker_request_runs_is_a_normal_refused_save() {
        use crate::features::markers::Message as M;
        let test_dir = TestDirectory::new(2);
        let mut workspace = marker_workspace(&test_dir, 2);
        send_marker(&mut workspace, M::Add, 1_000);
        let guid = only_guid(&workspace);
        let id = workspace.file_workspace().file().expect("open").id();
        send_marker(&mut workspace, M::Describe(guid.clone()), 0);
        let late = described(&workspace, &guid, "Lion", "A lion.");

        let markers = workspace.file_workspace().markers().map(<[_]>::to_vec);
        let mut snapshot = FileSnapshot::new(Vec::<String>::new(), "file_1", ".mp4", "file_0.mp4");
        snapshot.set_markers(markers);
        let _ = workspace.update(Message::FileUpdated { id, snapshot });
        let path = workspace
            .directory()
            .and_then(|d| d.file_by_id(id))
            .map(|f| f.file_path().to_path_buf());
        assert_eq!(path, Some(test_dir.file_path("file_0.mp4")), "refused");
        let saved = frename_core::FileTagger::load_markers(&test_dir.file_path("file_0.mp4"));
        assert_eq!(saved.map(|m| m.len()), Some(1), "markers written");

        assert!(workspace.markers().is_describing(&guid));
        let _ = workspace.update(late);
        assert_eq!(
            marker_texts(&workspace),
            [("Lion".to_string(), "A lion.".to_string())]
        );
    }

    #[test]
    fn ctrl_f2_describes_the_marker_the_playhead_is_on() {
        use crate::features::markers::Message as M;
        let test_dir = TestDirectory::new(1);
        let mut workspace = marker_workspace(&test_dir, 1);
        send_marker(&mut workspace, M::DescribeAtPlayhead, 1_000);
        assert!(!workspace.markers().any_describing(), "no marker yet");
        send_marker(&mut workspace, M::Add, 1_000);
        let guid = only_guid(&workspace);
        send_marker(&mut workspace, M::DescribeAtPlayhead, 9_000);
        assert!(
            !workspace.markers().any_describing(),
            "the playhead is past it"
        );
        send_marker(&mut workspace, M::DescribeAtPlayhead, 1_500);
        assert!(workspace.markers().is_describing(&guid));
    }

    #[test]
    fn a_deleted_marker_stops_its_request() {
        use crate::features::markers::Message as M;
        let test_dir = TestDirectory::new(1);
        let mut workspace = marker_workspace(&test_dir, 1);
        send_marker(&mut workspace, M::Add, 1_000);
        let guid = only_guid(&workspace);
        send_marker(&mut workspace, M::Describe(guid.clone()), 0);
        send_marker(&mut workspace, M::Delete(guid), 0);
        assert!(!workspace.markers().any_describing());
    }

    #[test]
    fn a_described_marker_kept_in_a_comment_file_is_written_at_once() {
        use crate::features::markers::Message as M;
        let test_dir = TestDirectory::new(1);
        let _storage = comment_file_storage(frename_core::MarkerStorage::Comment);
        let mut workspace = marker_workspace(&test_dir, 1);
        send_marker(&mut workspace, M::Add, 1_000);
        let guid = only_guid(&workspace);
        send_marker(&mut workspace, M::Describe(guid.clone()), 0);
        let _ = workspace.update(described(&workspace, &guid, "Lion", "A lion walks past."));
        let written = comment_file_text(&test_dir);
        assert!(
            written.contains("Lion") && written.contains("A lion walks past."),
            "{written:?}"
        );
    }

    #[test]
    fn a_name_typed_in_the_marker_list_is_in_the_state_before_the_next_view() {
        use crate::features::markers::Message as M;
        let test_dir = TestDirectory::new(1);
        let mut workspace = marker_workspace(&test_dir, 1);
        send_marker(&mut workspace, M::Add, 1_000);
        send_marker(&mut workspace, M::Add, 1_000);
        assert!(workspace.markers().is_editing());

        // As the name field sends it: through the video, with no task run afterwards.
        for letter in ['a', 's', 'a'] {
            let _ = workspace.update(Message::MediaViewer(
                crate::features::media_viewer::Message::Video(
                    crate::features::media_viewer::video::Message::Markers(M::NameAction(
                        iced::widget::text_editor::Action::Edit(
                            iced::widget::text_editor::Edit::Insert(letter),
                        ),
                    )),
                ),
            ));
        }
        assert_eq!(marker_names(&workspace), [(1_000, "asa".to_string())]);
    }

    #[test]
    fn f2_marks_f2_again_names_and_leaving_the_file_saves_the_markers() {
        use crate::features::markers::Message as M;
        let test_dir = TestDirectory::new(1);
        let mut workspace = marker_workspace(&test_dir, 1);

        send_marker(&mut workspace, M::Add, 1_000);
        assert_eq!(marker_names(&workspace), [(1_000, String::new())]);
        // A second F2 right away opens the marker just added instead of adding one.
        send_marker(&mut workspace, M::Add, 1_300);
        assert!(workspace.markers().is_editing());
        send_marker(&mut workspace, type_name("Take 3"), 1_300);
        // Keys of the workspace are off while the row is open: `[` is typed, not an in point.
        let _ = workspace.update(Message::SetSegmentStart);
        assert_eq!(marker_names(&workspace), [(1_000, "Take 3".to_string())]);
        // F2 with the row open closes it and adds the next moment without opening it.
        send_marker(&mut workspace, M::Add, 5_000);
        assert!(!workspace.markers().is_editing());
        assert_eq!(marker_names(&workspace).len(), 2);

        let (id, snapshot) = workspace.file_workspace().get_snapshot().expect("open");
        let _ = workspace.update(Message::FileUpdated { id, snapshot });
        let saved = frename_core::FileTagger::load_markers(&test_dir.target_file()).expect("saved");
        let saved: Vec<_> = saved
            .iter()
            .map(|m| (m.start_ms, m.name.as_str()))
            .collect();
        assert_eq!(saved, [(1_000, "Take 3"), (5_000, "")]);
    }

    /// `F2 F2` on a marker that is already there: the first press opens its row, the second
    /// keeps it open, so what is typed next goes into its name and not to the tag search (#303).
    #[test]
    fn f2_twice_on_a_marker_keeps_its_row_open_for_typing() {
        use crate::features::markers::Message as M;
        let test_dir = TestDirectory::new(1);
        let mut workspace = marker_workspace(&test_dir, 1);
        send_marker(&mut workspace, M::Add, 1_000);
        send_marker(&mut workspace, M::Close, 1_000);
        send_marker(&mut workspace, M::JumpTo(1_000), 1_000);

        send_marker(&mut workspace, M::KeyDown, 1_000);
        send_marker(&mut workspace, M::KeyUp, 1_000);
        assert!(workspace.markers().is_editing());
        send_marker(&mut workspace, M::KeyDown, 1_000);
        send_marker(&mut workspace, M::KeyUp, 1_000);
        assert!(workspace.markers().is_editing());
        send_marker(&mut workspace, type_name("Take 3"), 1_000);
        assert_eq!(marker_names(&workspace), [(1_000, "Take 3".to_string())]);

        // After typing, `F2` on the open row closes it, as before.
        send_marker(&mut workspace, M::KeyDown, 1_000);
        send_marker(&mut workspace, M::KeyUp, 1_000);
        assert!(!workspace.markers().is_editing());
        assert_eq!(marker_names(&workspace).len(), 1);
    }

    /// The row `F2` opened on a marker stays open for a second `F2` only while the playhead is
    /// still on that marker: played on, `F2` closes it and marks the next moment (#303).
    #[test]
    fn f2_after_the_playhead_left_the_opened_marker_adds_the_next_one() {
        use crate::features::markers::Message as M;
        let test_dir = TestDirectory::new(1);
        let mut workspace = marker_workspace(&test_dir, 1);
        send_marker(&mut workspace, M::Add, 1_000);
        send_marker(&mut workspace, M::Close, 1_000);
        send_marker(&mut workspace, M::JumpTo(1_000), 1_000);

        send_marker(&mut workspace, M::KeyDown, 1_000);
        send_marker(&mut workspace, M::KeyUp, 1_000);
        assert!(workspace.markers().is_editing());
        send_marker(&mut workspace, M::KeyDown, 2_200);
        send_marker(&mut workspace, M::KeyUp, 2_200);
        assert!(!workspace.markers().is_editing());
        assert_eq!(marker_names(&workspace).len(), 2);
    }

    fn marker_spans(workspace: &FolderWorkspace) -> Vec<(u64, u64)> {
        workspace
            .file_workspace()
            .markers()
            .unwrap_or_default()
            .iter()
            .map(|m| (m.start_ms, m.duration_ms))
            .collect()
    }

    #[test]
    fn a_short_f2_press_stays_a_point_and_f2_again_names_it() {
        use crate::features::markers::Message as M;
        let test_dir = TestDirectory::new(1);
        let mut workspace = marker_workspace(&test_dir, 1);
        send_marker(&mut workspace, M::KeyDown, 1_000);
        send_marker(&mut workspace, M::KeyUp, 1_300);
        assert_eq!(marker_spans(&workspace), [(1_000, 0)]);
        send_marker(&mut workspace, M::KeyDown, 1_400);
        send_marker(&mut workspace, M::KeyUp, 1_500);
        assert!(workspace.markers().is_editing());
        assert_eq!(marker_spans(&workspace), [(1_000, 0)]);
    }

    #[test]
    fn a_held_f2_draws_a_range_that_undoes_and_redoes_whole() {
        use crate::features::markers::Message as M;
        let test_dir = TestDirectory::new(1);
        let mut workspace = marker_workspace(&test_dir, 1);
        send_marker(&mut workspace, M::KeyDown, 41_000);
        workspace
            .markers
            .backdate_recording(crate::features::markers::state_for_tests::RANGE_HOLD);
        send_marker(&mut workspace, M::KeyUp, 47_000);
        assert_eq!(marker_spans(&workspace), [(41_000, 6_000)]);
        // Right after the release, F2 names the range.
        send_marker(&mut workspace, M::KeyDown, 47_100);
        send_marker(&mut workspace, M::KeyUp, 47_100);
        assert!(workspace.markers().is_editing());
        send_marker(&mut workspace, M::Close, 47_100);

        let _ = workspace.update(Message::Undo);
        assert!(marker_spans(&workspace).is_empty());
        let _ = workspace.update(Message::Redo);
        assert_eq!(marker_spans(&workspace), [(41_000, 6_000)]);
    }

    #[test]
    fn a_long_press_without_the_playhead_moving_stays_a_point() {
        use crate::features::markers::Message as M;
        let test_dir = TestDirectory::new(1);
        let mut workspace = marker_workspace(&test_dir, 1);
        send_marker(&mut workspace, M::KeyDown, 2_000);
        workspace
            .markers
            .backdate_recording(crate::features::markers::state_for_tests::RANGE_HOLD);
        send_marker(&mut workspace, M::KeyUp, 2_000);
        assert_eq!(marker_spans(&workspace), [(2_000, 0)]);
    }

    #[test]
    fn dragging_a_range_s_ends_swaps_them_and_together_makes_a_point() {
        use crate::features::markers::Message as M;
        let test_dir = TestDirectory::new(1);
        let mut workspace = marker_workspace(&test_dir, 1);
        send_marker(&mut workspace, M::AddRange(47_000, 41_000), 0);
        assert_eq!(marker_spans(&workspace), [(41_000, 6_000)]);
        let guid = workspace.file_workspace().markers().unwrap()[0]
            .guid
            .clone()
            .unwrap();
        // The start dragged past the end: the ends swap.
        send_marker(&mut workspace, M::SetSpan(guid.clone(), 50_000, 47_000), 0);
        assert_eq!(marker_spans(&workspace), [(47_000, 3_000)]);
        // Ends within 100 ms of each other: a point.
        send_marker(&mut workspace, M::SetSpan(guid.clone(), 47_000, 47_050), 0);
        assert_eq!(marker_spans(&workspace), [(47_000, 0)]);
        let _ = workspace.update(Message::Undo);
        assert_eq!(marker_spans(&workspace), [(47_000, 3_000)]);
        let _ = workspace.update(Message::Undo);
        assert_eq!(marker_spans(&workspace), [(41_000, 6_000)]);
        let _ = workspace.update(Message::Undo);
        assert!(marker_spans(&workspace).is_empty());
    }

    #[test]
    fn a_white_ai_range_read_from_the_file_takes_a_new_color_and_keeps_it() {
        use crate::features::markers::Message as M;
        let test_dir = TestDirectory::new(1);
        let mut workspace = marker_workspace(&test_dir, 1);
        let mut ai = frename_core::Marker::new(3_000);
        ai.duration_ms = 3_000;
        ai.color = frename_core::AI_MARKER_COLOR;
        ai.name = "Close-up of a sign".to_string();
        let guid = ai.guid.clone().unwrap();
        frename_core::FileTagger::save_markers(
            &test_dir.target_file(),
            &[ai],
            &std::collections::HashSet::new(),
        )
        .expect("written");
        // Reopening the open clip rescans its folder; the clip opens once that folder lands.
        let _ = workspace.update(Message::OpenPath(test_dir.target_file()));
        land_rescan(&mut workspace, &test_dir, &test_dir.target_file());
        assert_eq!(marker_spans(&workspace), [(3_000, 3_000)]);

        send_marker(&mut workspace, M::ToggleColorPicker(guid.clone()), 0);
        send_marker(
            &mut workspace,
            M::SetColor(guid.clone(), frename_core::MarkerColor::Red),
            0,
        );
        let (id, snapshot) = workspace.file_workspace().get_snapshot().expect("open");
        let _ = workspace.update(Message::FileUpdated { id, snapshot });
        let saved = frename_core::FileTagger::load_markers(&test_dir.target_file()).expect("saved");
        assert_eq!(saved[0].color, frename_core::MarkerColor::Red);
    }

    /// #518: a step to B queues `FileOpened(B)` from the listing being left, and in the same
    /// frame B itself is opened again ("Open with", a drop), which rescans B's folder. The queued
    /// open is held like any other while that folder opens, so it cannot open B from the old
    /// listing; B opens once the folder lands, with the markers read from its file.
    #[test]
    fn a_reopen_of_a_clip_does_not_let_its_queued_open_through_while_the_folder_opens() {
        let test_dir = TestDirectory::new(2);
        let mut workspace = marker_workspace(&test_dir, 2);
        let b_path = test_dir.file_path("file_1.mp4");
        // The step to B: the listing selects B and the runtime will deliver its FileOpened.
        let queued = workspace
            .directory
            .as_mut()
            .and_then(|dir| dir.open_path(&b_path))
            .expect("B is listed");
        let mut written = frename_core::Marker::new(2_000);
        written.name = "From outside".to_string();
        frename_core::FileTagger::save_markers(
            &b_path,
            &[written],
            &std::collections::HashSet::new(),
        )
        .expect("written");
        let _ = workspace.update(Message::OpenPath(b_path.clone()));
        assert!(workspace.opening_folder(), "the reopen rescans the folder");

        let _ = workspace.update(Message::FileOpened(queued));
        assert!(
            workspace.file_workspace().file().is_none(),
            "the queued open waits for the folder"
        );

        land_rescan(&mut workspace, &test_dir, &b_path);
        assert_eq!(
            workspace.file_workspace().file().map(|f| f.file_path()),
            Some(b_path.as_path())
        );
        assert_eq!(
            marker_names(&workspace),
            [(2_000, "From outside".to_string())]
        );
    }

    #[test]
    fn markers_can_be_edited_in_batch_mode_when_no_job_runs() {
        use crate::features::markers::Message as M;
        let test_dir = TestDirectory::new(1);
        let mut workspace = marker_workspace(&test_dir, 1);
        let _ = workspace.update(Message::Folder(folder::Message::SetBatchMode(true)));
        assert!(workspace.batch.is_active());
        let _ = workspace.update(Message::MediaViewer(
            crate::features::media_viewer::Message::Video(
                crate::features::media_viewer::video::Message::Markers(M::Add),
            ),
        ));
        assert_eq!(marker_names(&workspace).len(), 1);
    }

    fn first_marker_guid(workspace: &FolderWorkspace) -> String {
        workspace.file_workspace().markers().unwrap()[0]
            .guid
            .clone()
            .unwrap()
    }

    /// Issue #138: Undo was dropped in batch mode, though markers are edited there.
    #[test]
    fn a_deleted_marker_is_undone_and_redone_in_batch_mode() {
        use crate::features::markers::Message as M;
        let test_dir = TestDirectory::new(1);
        let mut workspace = marker_workspace(&test_dir, 1);
        let _ = workspace.update(Message::Folder(folder::Message::SetBatchMode(true)));
        assert!(workspace.batch.is_active());
        send_marker(&mut workspace, M::Add, 1_000);
        let guid = first_marker_guid(&workspace);
        send_marker(&mut workspace, M::Delete(guid), 1_000);
        assert!(marker_names(&workspace).is_empty());
        // In batch mode Undo and Redo first ask whether a batch field has the keys (#499); the
        // answer here is "none", the second step.
        let _ = workspace.update(Message::UndoUnlessTyping);
        assert_eq!(marker_names(&workspace).len(), 1);
        let _ = workspace.update(Message::RedoUnlessTyping);
        assert!(marker_names(&workspace).is_empty());
    }

    /// Issue #304: undoing or redoing a marker only changes the marker list. A refresh of the
    /// open clip would save it, and saving unloads the video, which then reloads.
    #[test]
    fn undoing_and_redoing_a_marker_does_not_refresh_the_open_clip() {
        use crate::features::markers::Message as M;
        let test_dir = TestDirectory::new(1);
        let mut workspace = marker_workspace(&test_dir, 1);
        send_marker(&mut workspace, M::Add, 1_000);
        assert_eq!(marker_names(&workspace).len(), 1);
        let undo = workspace.update(Message::Undo);
        assert!(marker_names(&workspace).is_empty());
        assert_eq!(undo.units(), 0, "undo: nothing to refresh");
        let redo = workspace.update(Message::Redo);
        assert_eq!(marker_names(&workspace).len(), 1);
        assert_eq!(redo.units(), 0, "redo: nothing to refresh");
    }

    /// Issue #97: Enter on a saved tag changes nothing, so it is no undo step and Ctrl+Z after
    /// it does not unsave the tag.
    #[test]
    fn enter_on_a_saved_tag_is_not_an_undo_step() {
        let test_dir = TestDirectory::new(1);
        let mut workspace = marker_workspace(&test_dir, 1);
        let tag_id = {
            let tag_list = workspace.file_workspace().tag_list();
            tag_list
                .filtered_display_tag_ids()
                .iter()
                .find(|id| tag_list.get_tag(**id).is_some_and(|t| t.tag() == "pick"))
                .copied()
                .expect("pick is a built-in tag")
        };
        let stored = |w: &FolderWorkspace| {
            w.file_workspace()
                .tag_list()
                .get_tag(tag_id)
                .map(|t| t.is_stored())
        };
        // Saving a tag that is not saved yet is a step, and undoes and redoes.
        if stored(&workspace) == Some(true) {
            workspace
                .file_workspace
                .tag_list_mut()
                .unsave_tag(tag_id)
                .unwrap();
        }
        workspace.history = super::WorkspaceHistory::new(super::HISTORY_DEPTH);
        let _ = workspace.update(Message::TagPanel(tag_panel::Message::SaveTag(tag_id)));
        assert_eq!(stored(&workspace), Some(true));
        assert!(workspace.history.can_undo(), "a real save is a step");
        let _ = workspace.update(Message::Undo);
        assert_eq!(stored(&workspace), Some(false));
        let _ = workspace.update(Message::Redo);
        assert_eq!(stored(&workspace), Some(true));

        // Enter on the saved tag: nothing is pushed, Ctrl+Z leaves it saved.
        workspace.history = super::WorkspaceHistory::new(super::HISTORY_DEPTH);
        let _ = workspace.update(Message::TagPanel(tag_panel::Message::SaveTag(tag_id)));
        assert!(!workspace.history.can_undo(), "no step was pushed");
        let _ = workspace.update(Message::Undo);
        assert_eq!(stored(&workspace), Some(true), "still saved");
    }

    /// In batch mode the tags are hidden, so their undo stays off.
    #[test]
    fn a_tag_change_is_not_undone_in_batch_mode() {
        let test_dir = TestDirectory::new(1);
        let mut workspace = marker_workspace(&test_dir, 1);
        let tag_list = workspace.file_workspace().tag_list();
        let tag_id = tag_list
            .filtered_display_tag_ids()
            .iter()
            .find(|id| tag_list.get_tag(**id).is_some_and(|t| t.tag() == "pick"))
            .copied()
            .expect("pick is a built-in tag");
        let _ = workspace.update(Message::TagPanel(tag_panel::Message::ToggleTag(tag_id)));
        let checked = |w: &FolderWorkspace| {
            w.file_workspace()
                .tag_list()
                .get_tag(tag_id)
                .map(|t| t.is_checked())
        };
        assert_eq!(checked(&workspace), Some(true));
        let _ = workspace.update(Message::Folder(folder::Message::SetBatchMode(true)));
        let _ = workspace.update(Message::Undo);
        assert_eq!(checked(&workspace), Some(true), "batch mode keeps tags out");
        let _ = workspace.update(Message::Folder(folder::Message::SetBatchMode(false)));
        let _ = workspace.update(Message::Undo);
        assert_eq!(checked(&workspace), Some(false));
    }

    #[test]
    fn a_turn_is_undone_in_batch_mode() {
        let test_dir = TestDirectory::new(1);
        let mut workspace = marker_workspace(&test_dir, 1);
        let _ = workspace.update(Message::Folder(folder::Message::SetBatchMode(true)));
        let _ = workspace.update(Message::RotateVideo(1));
        let degrees = || {
            frename_core::FileTagger::video_rotation(&test_dir.target_file()).map(|r| r.degrees())
        };
        assert_eq!(degrees(), Ok(90));
        // No batch field has the keys (#499): the second step of Undo.
        let _ = workspace.update(Message::UndoUnlessTyping);
        assert_eq!(degrees(), Ok(0));
    }

    /// Issue #138: undo was dropped while a marker row was open, though the ✕ of the other rows
    /// still deletes. It closes the row and undoes.
    #[test]
    fn undo_with_a_marker_row_open_closes_the_row_and_undoes() {
        use crate::features::markers::Message as M;
        let test_dir = TestDirectory::new(1);
        let mut workspace = marker_workspace(&test_dir, 1);
        send_marker(&mut workspace, M::Add, 1_000);
        send_marker(&mut workspace, M::AddRange(5_000, 7_000), 5_000);
        let guids: Vec<String> = workspace
            .file_workspace()
            .markers()
            .unwrap()
            .iter()
            .map(|m| m.guid.clone().unwrap())
            .collect();
        assert_eq!(guids.len(), 2);
        // Row A is open; row B's ✕ deletes B.
        send_marker(&mut workspace, M::Open(guids[0].clone()), 1_000);
        send_marker(&mut workspace, M::Delete(guids[1].clone()), 1_000);
        assert!(workspace.markers().is_editing());
        assert_eq!(marker_names(&workspace).len(), 1);
        let _ = workspace.update(Message::Undo);
        assert!(!workspace.markers().is_editing(), "the row is closed");
        assert_eq!(marker_names(&workspace).len(), 2, "B is back");
        let _ = workspace.update(Message::Redo);
        assert_eq!(marker_names(&workspace).len(), 1);
    }

    /// Issue #138: the history is one stack for the folder, so after leaving the file the first
    /// Undo goes back to it (and says so); the second brings the marker back.
    #[test]
    fn a_marker_deleted_before_leaving_the_file_is_back_after_two_undos() {
        use crate::features::markers::Message as M;
        let test_dir = TestDirectory::new(2);
        let mut workspace = marker_workspace(&test_dir, 2);
        send_marker(&mut workspace, M::Add, 1_000);
        let guid = first_marker_guid(&workspace);
        send_marker(&mut workspace, M::Delete(guid), 1_000);
        let (id, snapshot) = workspace.file_workspace().get_snapshot().expect("open");

        let _ = workspace.update(Message::Folder(folder::Message::NextFile));
        flush_file_opened(&mut workspace);
        let _ = workspace.update(Message::FileUpdated { id, snapshot });
        assert_eq!(workspace.directory().unwrap().selected_index(), Some(1));

        let task = workspace.update(Message::Undo);
        assert_eq!(workspace.directory().unwrap().selected_index(), Some(0));
        // The file is reopened, and a note says the step was a move, not an edit.
        assert_eq!(task.units(), 2);
        flush_file_opened(&mut workspace);
        assert!(marker_names(&workspace).is_empty());

        let _ = workspace.update(Message::Undo);
        assert_eq!(marker_names(&workspace).len(), 1);

        let (id, snapshot) = workspace.file_workspace().get_snapshot().expect("open");
        let _ = workspace.update(Message::FileUpdated { id, snapshot });
        let saved = frename_core::FileTagger::load_markers(&test_dir.target_file()).expect("saved");
        assert_eq!(saved.len(), 1, "the file holds the marker");

        // Redo goes forward the same way: the delete, then the move to the next file.
        let _ = workspace.update(Message::Redo);
        assert!(marker_names(&workspace).is_empty());
        let task = workspace.update(Message::Redo);
        assert_eq!(workspace.directory().unwrap().selected_index(), Some(1));
        assert_eq!(task.units(), 2);
    }

    /// A marker row opened by code takes the keys from the comment box, so Undo is not dropped
    /// for a focus the box no longer has.
    #[test]
    fn opening_a_marker_row_ends_the_comment_boxs_hold_on_undo() {
        use crate::features::markers::Message as M;
        let test_dir = TestDirectory::new(1);
        let mut workspace = marker_workspace(&test_dir, 1);
        send_marker(&mut workspace, M::Add, 1_000);
        workspace.file_workspace.set_comment_focused(true);
        let guid = first_marker_guid(&workspace);
        send_marker(&mut workspace, M::Open(guid), 1_000);
        let _ = workspace.update(Message::Undo);
        assert!(marker_names(&workspace).is_empty());
    }

    /// Issue #138: while the comment box has the keys, Ctrl+Z is the box's, not the app's.
    #[test]
    fn undo_is_not_the_apps_while_the_comment_box_has_the_keys() {
        use crate::features::markers::Message as M;
        let test_dir = TestDirectory::new(1);
        let mut workspace = marker_workspace(&test_dir, 1);
        send_marker(&mut workspace, M::Add, 1_000);
        workspace.file_workspace.set_comment_focused(true);
        let _ = workspace.update(Message::Undo);
        assert_eq!(marker_names(&workspace).len(), 1);
        workspace.file_workspace.set_comment_focused(false);
        let _ = workspace.update(Message::Undo);
        assert!(marker_names(&workspace).is_empty());
    }

    // Issue #143: markers kept in the comment (a `.comment.txt`) are in the file as soon as they
    // are edited, without leaving the clip.

    /// Comments in text files, markers kept as `markers` says, for this test only.
    fn comment_file_storage(markers: frename_core::MarkerStorage) -> frename_core::StorageGuard {
        frename_core::use_storage_on_this_thread(
            frename_core::MetadataStorage {
                comment: frename_core::CommentStorage::TextFile,
                in_out: frename_core::InOutStorage::InVideo,
            },
            markers,
        )
    }

    fn comment_file_text(test_dir: &TestDirectory) -> String {
        let path = format!("{}.comment.txt", test_dir.target_file().display());
        std::fs::read_to_string(path).unwrap_or_default()
    }

    #[test]
    fn a_marker_edit_reaches_the_comment_file_without_leaving_the_clip() {
        use crate::features::markers::Message as M;
        let test_dir = TestDirectory::new(1);
        let _storage = comment_file_storage(frename_core::MarkerStorage::Comment);
        let mut workspace = marker_workspace(&test_dir, 1);
        assert_eq!(comment_file_text(&test_dir), "");

        send_marker(&mut workspace, M::Add, 65_000);
        assert!(comment_file_text(&test_dir).contains("1:05"), "added");

        // Named, recolored and moved: the line follows each step.
        let guid = first_marker_guid(&workspace);
        send_marker(&mut workspace, M::Open(guid.clone()), 65_000);
        send_marker(&mut workspace, type_name("Lion"), 65_000);
        send_marker(&mut workspace, M::Close, 65_000);
        assert!(comment_file_text(&test_dir).contains("Lion"), "named");
        send_marker(
            &mut workspace,
            M::SetColor(guid.clone(), frename_core::MarkerColor::Red),
            65_000,
        );
        assert!(comment_file_text(&test_dir).contains("[red]"), "recolored");
        send_marker(&mut workspace, M::SetSpan(guid.clone(), 70_000, 70_000), 0);
        let text = comment_file_text(&test_dir);
        assert!(text.contains("1:10") && !text.contains("1:05"), "{text}");

        // Undo and delete update it too.
        let _ = workspace.update(Message::Undo);
        assert!(comment_file_text(&test_dir).contains("1:05"));
        send_marker(&mut workspace, M::Delete(guid), 0);
        assert!(!comment_file_text(&test_dir).contains("Lion"), "deleted");
    }

    #[test]
    fn the_comments_own_text_is_untouched_by_a_marker_edit() {
        use crate::features::markers::Message as M;
        let test_dir = TestDirectory::new(1);
        let _storage = comment_file_storage(frename_core::MarkerStorage::Comment);
        let mut workspace = marker_workspace(&test_dir, 1);
        let path = format!("{}.comment.txt", test_dir.target_file().display());
        std::fs::write(&path, "A note\nAI: Two lions.").expect("comment");
        send_marker(&mut workspace, M::Add, 1_000);
        let text = comment_file_text(&test_dir);
        assert!(
            text.contains("A note") && text.contains("AI: Two lions."),
            "{text}"
        );
    }

    /// A clip whose markers are still in the video, while markers are kept in the comment: they
    /// are shown, left alone until one is edited, then all move into the comment and out of the
    /// video.
    #[test]
    fn markers_held_by_the_video_move_into_the_comment_on_the_first_edit() {
        use crate::features::markers::Message as M;
        let test_dir = TestDirectory::new(1);
        // Written in the video with the other storage.
        let in_video = comment_file_storage(frename_core::MarkerStorage::InVideo);
        let mut workspace = marker_workspace(&test_dir, 1);
        send_marker(&mut workspace, M::Add, 1_000);
        send_marker(&mut workspace, M::AddRange(5_000, 8_000), 0);
        let (id, snapshot) = workspace.file_workspace().get_snapshot().expect("open");
        let _ = workspace.update(Message::FileUpdated { id, snapshot });
        let file = test_dir.target_file();
        assert_eq!(
            frename_core::FileTagger::load_markers(&file).map(|m| m.len()),
            Some(2)
        );

        // Now markers are kept in the comment: the clip shows its two, and opening wrote nothing.
        drop(in_video);
        let _storage = comment_file_storage(frename_core::MarkerStorage::Comment);
        let mut workspace = test_workspace();
        let _ = workspace.update(Message::FolderLoaded {
            directory: test_dir.directory(),
            target_file: Some(file.clone()),
        });
        flush_file_opened(&mut workspace);
        assert_eq!(marker_names(&workspace).len(), 2);
        assert_eq!(comment_file_text(&test_dir), "");

        // Leaving it unedited changes nothing either.
        let (id, snapshot) = workspace.file_workspace().get_snapshot().expect("open");
        let _ = workspace.update(Message::FileUpdated { id, snapshot });
        assert_eq!(comment_file_text(&test_dir), "");
        assert_eq!(
            frename_core::FileTagger::load_markers(&file).map(|m| m.len()),
            Some(2)
        );

        // One edit: both are in the comment, and the video's own are gone once it is saved.
        let guid = first_marker_guid(&workspace);
        send_marker(&mut workspace, M::Open(guid), 1_000);
        send_marker(&mut workspace, type_name("Edited"), 1_000);
        let text = comment_file_text(&test_dir);
        assert!(text.contains("Edited") && text.contains("0:05"), "{text}");
        let (id, snapshot) = workspace.file_workspace().get_snapshot().expect("open");
        let _ = workspace.update(Message::FileUpdated { id, snapshot });
        assert!(frename_core::FileTagger::load_markers(&file)
            .unwrap_or_default()
            .is_empty());
        assert_eq!(
            comment_file_text(&test_dir),
            text,
            "saving again changes nothing"
        );
    }

    /// Issue #152: a clip left with markers, its save waiting for the video to unload, and opened
    /// again inside that window shows the markers of the pending edits (not none), and the
    /// save of the reopened clip does not take the marker lines out of the comment.
    #[test]
    fn a_clip_reopened_before_its_deferred_save_shows_its_pending_markers() {
        use crate::features::markers::Message as M;
        let test_dir = TestDirectory::new(2);
        let _storage = comment_file_storage(frename_core::MarkerStorage::Comment);
        let mut workspace = marker_workspace(&test_dir, 2);
        let first = file_id_at(&workspace, 0);
        send_marker(&mut workspace, M::Add, 1_000);
        send_marker(&mut workspace, M::AddRange(5_000, 8_000), 0);
        assert_eq!(marker_names(&workspace).len(), 2);

        // Leave it: the save waits for the video to unload. Then come back before it does.
        let _ = workspace.update(Message::Folder(folder::Message::SelectFile(1)));
        flush_file_opened(&mut workspace);
        assert!(workspace.has_pending_rename(), "the save is waiting");
        let _ = workspace.update(Message::Folder(folder::Message::SelectFile(0)));
        flush_file_opened(&mut workspace);
        assert_eq!(
            workspace.file_workspace().file().map(|f| f.id()),
            Some(first)
        );
        assert_eq!(
            marker_names(&workspace).len(),
            2,
            "the pending edits' markers are shown"
        );

        // The video unloads: the saves run, and the reopened clip saved again keeps its lines.
        let _ = workspace.update(Message::MediaViewer(
            crate::features::media_viewer::Message::Unloaded,
        ));
        let (id, snapshot) = workspace.file_workspace().get_snapshot().expect("open");
        assert_eq!(id, first);
        assert_eq!(snapshot.markers().map(|m| m.len()), Some(2));
        let _ = workspace.update(Message::FileUpdated { id, snapshot });
        let text = comment_file_text(&test_dir);
        assert!(text.contains("0:01") && text.contains("0:05"), "{text}");
    }

    /// A workspace on the clips of `test_dir` where the first clip's video holds `count` markers
    /// (written with the in-video storage), then opened under `storage`.
    fn workspace_with_video_markers(
        test_dir: &TestDirectory,
        files: usize,
        count: u64,
        storage: frename_core::MarkerStorage,
    ) -> (FolderWorkspace, impl Sized) {
        use crate::features::markers::Message as M;
        let in_video = comment_file_storage(frename_core::MarkerStorage::InVideo);
        let mut workspace = marker_workspace(test_dir, files);
        for i in 0..count {
            if i == 0 {
                send_marker(&mut workspace, M::Add, 1_000);
            } else {
                send_marker(&mut workspace, M::AddRange(5_000 * i, 5_000 * i + 3_000), 0);
            }
        }
        if count > 0 {
            let (id, snapshot) = workspace.file_workspace().get_snapshot().expect("open");
            let _ = workspace.update(Message::FileUpdated { id, snapshot });
            assert_eq!(
                frename_core::FileTagger::load_markers(&test_dir.target_file()).map(|m| m.len()),
                Some(count as usize)
            );
        }
        drop(in_video);
        let guard = comment_file_storage(storage);
        let mut workspace = test_workspace();
        let _ = workspace.update(Message::FolderLoaded {
            directory: test_dir.directory(),
            target_file: Some(test_dir.target_file()),
        });
        flush_file_opened(&mut workspace);
        (workspace, guard)
    }

    /// Leave the open clip for the second one and come back, all before the video unloads.
    fn leave_and_reopen_before_unload(workspace: &mut FolderWorkspace) {
        let _ = workspace.update(Message::Folder(folder::Message::SelectFile(1)));
        flush_file_opened(workspace);
        assert!(workspace.has_pending_rename(), "the save is waiting");
        let _ = workspace.update(Message::Folder(folder::Message::SelectFile(0)));
        flush_file_opened(workspace);
    }

    /// #602: Ctrl+Y of the rename made when leaving a clip, after Ctrl+Z took the editor back
    /// to that clip and opened its video, renames it only once the video has let go (on
    /// Windows the player holds the file and the rename would fail).
    #[test]
    fn redo_of_a_leave_rename_waits_for_the_open_video() {
        let test_dir = TestDirectory::new(2);
        let mut workspace = test_workspace();
        let _ = workspace.update(Message::FolderLoaded {
            directory: test_dir.directory(),
            target_file: Some(test_dir.target_file()),
        });
        flush_file_opened(&mut workspace);
        let file_0_id = file_id_at(&workspace, 0);
        let path_of = |w: &FolderWorkspace| {
            w.directory()
                .and_then(|d| d.file_by_id(file_0_id))
                .map(|f| f.file_path().to_path_buf())
                .expect("file_0")
        };
        let pick = workspace
            .file_workspace()
            .tag_list()
            .tag_id_by_name("pick")
            .expect("pick is a built-in tag");
        let _ = workspace.update(Message::TagPanel(tag_panel::Message::ToggleTag(pick)));
        let _ = workspace.update(Message::Folder(folder::Message::SelectFile(1)));
        flush_file_opened(&mut workspace);
        unload(&mut workspace);
        let renamed = path_of(&workspace);
        assert!(
            renamed.to_string_lossy().contains("pick"),
            "setup: {renamed:?}"
        );
        // The test backend renames in memory only; undo and redo rename on disk.
        std::fs::write(&renamed, []).expect("the renamed clip on disk");

        let _ = workspace.update(Message::Undo);
        flush_file_opened(&mut workspace);
        unload(&mut workspace);
        let back = path_of(&workspace);
        assert!(!back.to_string_lossy().contains("pick"), "undone: {back:?}");
        assert!(workspace.needs_media_unload(), "file_0's video is open");

        let _ = workspace.update(Message::Redo);
        assert_eq!(path_of(&workspace), back, "not renamed under the player");
        assert!(back.exists());
        unload(&mut workspace);
        assert_eq!(
            path_of(&workspace),
            renamed,
            "renamed once the video let go"
        );
        assert!(renamed.exists());
    }

    /// #602: an undo or redo step the system refused (the file is in use or read-only) says so.
    #[test]
    fn an_undo_or_redo_the_system_refused_is_told() {
        let io = |kind| frename_core::UndoError::Io(std::io::Error::from(kind));
        let workspace = test_workspace();
        let told = |e| workspace.undo_failed_notice(&e).units() > 0;
        assert!(told(io(std::io::ErrorKind::PermissionDenied)));
        assert!(
            !told(frename_core::UndoError::Io(std::io::Error::other(
                "database"
            ))),
            "another error does not say a file is in use"
        );
        assert!(
            told(frename_core::UndoError::TagsNotSaved("read-only".into())),
            "a tag step the tag file refused"
        );
    }

    /// #612: an undo or redo step whose file was renamed or deleted outside frename says so.
    #[test]
    fn an_undo_or_redo_of_a_file_that_is_gone_is_told() {
        let gone = frename_core::UndoError::FileNotFound(PathBuf::from("/clips/pick.A001.mp4"));
        assert!(test_workspace().undo_failed_notice(&gone).units() > 0);
    }

    /// #602: batch mode turned on while a redo waits for the video drops the redo (a batch
    /// Ctrl+Y would not rename either) and opens the clip's video again.
    #[test]
    fn batch_mode_turned_on_while_a_redo_waits_drops_it() {
        let test_dir = TestDirectory::new(2);
        let mut workspace = test_workspace();
        let _ = workspace.update(Message::FolderLoaded {
            directory: test_dir.directory(),
            target_file: Some(test_dir.target_file()),
        });
        flush_file_opened(&mut workspace);
        let file_0_id = file_id_at(&workspace, 0);
        let path_of = |w: &FolderWorkspace| {
            w.directory()
                .and_then(|d| d.file_by_id(file_0_id))
                .map(|f| f.file_path().to_path_buf())
                .expect("file_0")
        };
        let pick = workspace
            .file_workspace()
            .tag_list()
            .tag_id_by_name("pick")
            .expect("pick is a built-in tag");
        let _ = workspace.update(Message::TagPanel(tag_panel::Message::ToggleTag(pick)));
        let _ = workspace.update(Message::Folder(folder::Message::SelectFile(1)));
        flush_file_opened(&mut workspace);
        unload(&mut workspace);
        let renamed = path_of(&workspace);
        std::fs::write(&renamed, []).expect("the renamed clip on disk");
        let _ = workspace.update(Message::Undo);
        flush_file_opened(&mut workspace);
        unload(&mut workspace);
        let back = path_of(&workspace);

        let _ = workspace.update(Message::Redo);
        let _ = workspace.update(Message::Folder(folder::Message::SetBatchMode(true)));
        assert!(workspace.batch().is_active());
        unload_for_real(&mut workspace);
        assert_eq!(path_of(&workspace), back, "not renamed in batch mode");
        assert!(back.exists());
        assert!(
            workspace.needs_media_unload(),
            "the clip's video opens again"
        );
    }

    /// #723: tag a clip and go on, then Ctrl+Z twice and Ctrl+Y twice: the redo of the tag saves the
    /// open clip under its tagged name, and the redo of the move still goes on to the next clip.
    #[test]
    fn a_tag_and_a_move_undone_together_are_both_redone() {
        let test_dir = TestDirectory::new(2);
        let mut workspace = workspace_for_moves(&test_dir);
        let (file_0, file_1) = (file_id_at(&workspace, 0), file_id_at(&workspace, 1));
        let original = path_of(&workspace, file_0);
        std::fs::write(&original, []).expect("the clip on disk");

        pick_tag(&mut workspace);
        step_on_disk(
            &mut workspace,
            file_0,
            Message::Folder(folder::Message::NextFile),
        );
        let tagged = path_of(&workspace, file_0);
        assert_ne!(tagged, original, "setup: saved with its tag");

        step_on_disk(&mut workspace, file_0, Message::Undo);
        assert_eq!(path_of(&workspace, file_0), original, "the move is undone");
        step_on_disk(&mut workspace, file_0, Message::Undo);
        assert!(!workspace.history.can_undo(), "the tag is undone");

        step_on_disk(&mut workspace, file_0, Message::Redo);
        assert_eq!(
            path_of(&workspace, file_0),
            tagged,
            "the redone tag is saved"
        );
        step_on_disk(&mut workspace, file_0, Message::Redo);
        assert!(!workspace.history.can_redo(), "the move is redone");
        assert!(tagged.exists());
        let open = workspace.file_workspace().file().map(|f| f.id());
        assert_eq!(open, Some(file_1), "on the next clip again");
    }

    /// Two clips, the first open, for the undo and redo of a move (#733).
    fn workspace_for_moves(test_dir: &TestDirectory) -> FolderWorkspace {
        let mut workspace = test_workspace();
        let _ = workspace.update(Message::FolderLoaded {
            directory: test_dir.directory(),
            target_file: Some(test_dir.target_file()),
        });
        flush_file_opened(&mut workspace);
        workspace
    }

    /// #778: a clip renamed, moved or deleted outside frename while open cannot be saved. Going
    /// back to it shows the edits it was left with, to copy out, with `Ctrl+Z` as with a click.
    #[test]
    fn going_back_to_a_clip_that_is_gone_shows_its_edits() {
        let click = Message::Folder(folder::Message::SelectFile(0));
        for back in [click, Message::Undo] {
            let test_dir = TestDirectory::new(2);
            let path = test_dir.target_file();
            std::fs::write(&path, []).expect("the clip");
            // Read while it is there, as a scan does: the test backend calls only such a clip gone.
            let _ = frename_core::FileTagger::parse(&path, &frename_core::FolderInfo::default());
            let mut workspace = workspace_for_moves(&test_dir);
            let clip = file_id_at(&workspace, 0);
            pick_tag(&mut workspace);
            use iced::widget::text_editor::{Action, Edit};
            let _ = workspace.update(Message::CommentAction(Action::Edit(Edit::Insert('g'))));
            let (_, left) = workspace.file_workspace().get_snapshot().expect("open");
            std::fs::remove_file(&path).expect("deleted outside frename");
            workspace.file_workspace.set_comment_focused(false);
            step(&mut workspace, Message::Folder(folder::Message::NextFile));
            assert_eq!(path_of(&workspace, clip), path, "setup: not saved");

            let case = format!("{back:?}");
            step(&mut workspace, back);
            let (open, shown) = workspace.file_workspace().get_snapshot().expect("open");
            assert_eq!(open, clip, "{case}: back on the clip");
            assert_eq!(shown.comment(), "g", "{case}");
            assert_eq!(shown.tags(), left.tags(), "{case}");
        }
    }

    /// #778: with markers kept in the comment, the clip that is gone comes back with its markers.
    #[test]
    fn undo_back_to_a_clip_that_is_gone_keeps_markers_kept_in_the_comment() {
        use crate::features::markers::Message as M;
        let test_dir = TestDirectory::new(2);
        let storage = frename_core::MarkerStorage::Comment;
        let (mut workspace, _guard) = workspace_with_video_markers(&test_dir, 2, 0, storage);
        let path = test_dir.target_file();
        let _ = frename_core::FileTagger::parse(&path, &frename_core::FolderInfo::default());
        pick_tag(&mut workspace);
        send_marker(&mut workspace, M::Add, 1_000);
        let left = marker_names(&workspace);
        assert_eq!(left.len(), 1, "setup");
        std::fs::remove_file(&path).expect("deleted outside frename");

        step(&mut workspace, Message::Folder(folder::Message::NextFile));
        step(&mut workspace, Message::Undo);
        assert_eq!(marker_names(&workspace), left);
    }

    /// One step as the runtime runs it: the selected clip opens or is saved, the video lets go.
    fn step(workspace: &mut FolderWorkspace, message: Message) {
        let _ = workspace.update(message);
        flush_file_opened(workspace);
        unload(workspace);
    }

    fn path_of(workspace: &FolderWorkspace, clip: FileId) -> PathBuf {
        workspace
            .directory()
            .and_then(|d| d.file_by_id(clip))
            .map(|f| f.file_path().to_path_buf())
            .expect("the clip")
    }

    /// [`step`] with the rename of `clip` by its save made on disk too: the test backend renames
    /// in memory only, the undo and redo of a move on disk. A redo waits for the video (#602).
    fn step_on_disk(workspace: &mut FolderWorkspace, clip: FileId, message: Message) {
        let _ = workspace.update(message);
        if workspace.redo_after_unload {
            unload(workspace);
        }
        flush_file_opened(workspace);
        let before = path_of(workspace, clip);
        unload(workspace);
        let after = path_of(workspace, clip);
        if before != after && !after.exists() {
            std::fs::rename(&before, &after).expect("the save's rename");
        }
    }

    /// `Ctrl+Y` twice, the second before the save of the first has run.
    fn redo_twice_quickly(workspace: &mut FolderWorkspace) {
        let _ = workspace.update(Message::Redo);
        flush_file_opened(workspace);
        let _ = workspace.update(Message::Redo);
        flush_file_opened(workspace);
        unload(workspace);
    }

    /// #733: the save of a move was refused (here: the name is taken for a while), the tag was
    /// undone, redone and saved since. Undoing and redoing the move after that keeps the clip
    /// under its tagged name, also when the redos come one right after the other.
    #[test]
    fn a_move_whose_save_was_refused_keeps_the_tag_saved_since() {
        for quickly in [false, true] {
            let test_dir = TestDirectory::new(2);
            let mut workspace = workspace_for_moves(&test_dir);
            let clip = file_id_at(&workspace, 0);
            let path_of = |w: &FolderWorkspace| {
                w.directory()
                    .and_then(|d| d.file_by_id(clip))
                    .map(|f| f.file_path().to_path_buf())
                    .expect("the clip")
            };
            let plain = path_of(&workspace);
            let name = plain.file_name().expect("name").to_string_lossy();
            let tagged = plain.with_file_name(format!("pick.{name}"));
            std::fs::write(&tagged, []).expect("another clip has the name");

            pick_tag(&mut workspace);
            step(&mut workspace, Message::Folder(folder::Message::NextFile));
            assert_eq!(path_of(&workspace), plain, "setup: the save is refused");
            std::fs::remove_file(&tagged).expect("the name is free");
            step(&mut workspace, Message::Undo);
            step(&mut workspace, Message::Undo);
            assert!(!workspace.history.can_undo(), "setup: all undone");

            if quickly {
                redo_twice_quickly(&mut workspace);
            } else {
                step(&mut workspace, Message::Redo);
                step(&mut workspace, Message::Redo);
            }
            assert!(!workspace.history.can_redo(), "all redone");
            assert_eq!(path_of(&workspace), tagged, "quickly: {quickly}");
            step(&mut workspace, Message::Undo);
            assert_eq!(path_of(&workspace), tagged, "undone, quickly: {quickly}");
            let open = workspace.file_workspace().file().map(|f| f.id());
            assert_eq!(open, Some(clip), "back on the clip");
            let (_, shown) = workspace.file_workspace().get_snapshot().expect("open");
            assert_eq!(shown.tags(), ["pick"], "with its tag");
            step(&mut workspace, Message::Redo);
            assert_eq!(path_of(&workspace), tagged, "redone, quickly: {quickly}");
        }
    }

    /// #742: a tag redone and saved after a move that renamed nothing, then everything undone
    /// before the video lets go. The list never has a name that is not on disk.
    #[test]
    fn quick_undos_keep_the_name_on_disk_in_the_list() {
        let test_dir = TestDirectory::new(2);
        let mut workspace = workspace_for_moves(&test_dir);
        let clip = file_id_at(&workspace, 0);
        let plain = path_of(&workspace, clip);
        std::fs::write(&plain, []).expect("the clip on disk");
        for to in [folder::Message::NextFile, folder::Message::PreviousFile] {
            step_on_disk(&mut workspace, clip, Message::Folder(to));
        }
        pick_tag(&mut workspace);
        step_on_disk(&mut workspace, clip, Message::Undo);
        step_on_disk(&mut workspace, clip, Message::Redo);
        let tagged = path_of(&workspace, clip);
        assert_ne!(tagged, plain, "setup: saved with its tag");

        for _ in 0..3 {
            let _ = workspace.update(Message::Undo);
            flush_file_opened(&mut workspace);
        }
        assert!(!workspace.history.can_undo(), "all undone");
        assert_eq!(path_of(&workspace, clip), tagged, "not saved yet");
        assert!(tagged.exists());
        unload(&mut workspace);
        assert_eq!(path_of(&workspace, clip), plain, "saved without the tag");
        let (_, shown) = workspace.file_workspace().get_snapshot().expect("open");
        assert!(shown.tags().is_empty());
    }

    /// #742 (review): the In point set before a move is shown as saved after the undo of the move,
    /// unless the clip's last save said it could not write it.
    #[test]
    fn an_undone_move_says_when_the_in_point_was_not_written() {
        for written in [true, false] {
            let test_dir = TestDirectory::new(2);
            let mut workspace = workspace_for_moves(&test_dir);
            let clip = file_id_at(&workspace, 0);
            step(
                &mut workspace,
                Message::MediaViewer(media_viewer::Message::SegmentStartMarked(3.0)),
            );
            step(&mut workspace, Message::Folder(folder::Message::NextFile));
            assert!(workspace.points_not_written.is_empty(), "setup: saved");
            if !written {
                // The test backend always writes: what a locked comment file makes of the save.
                workspace.points_not_written.insert(clip);
            }
            let _ = workspace.update(Message::Undo);
            flush_file_opened(&mut workspace);
            assert_eq!(workspace.file_workspace().segment_start_secs(), Some(3.0));
            assert_eq!(workspace.unsaved_after_undo.contains(&clip), !written);

            unload(&mut workspace);
            step(&mut workspace, Message::Folder(folder::Message::NextFile));
            assert!(workspace.unsaved_after_undo.is_empty(), "saved since");
            assert!(workspace.points_not_written.is_empty(), "saved since");
        }
    }

    /// #742: every save of the tag is refused. After undoing and redoing all, the undo of the
    /// move brings the clip back as it was left, with its tag, unsaved.
    #[test]
    fn an_undone_move_gives_back_the_tag_no_save_could_write() {
        let test_dir = TestDirectory::new(2);
        let mut workspace = workspace_for_moves(&test_dir);
        let clip = file_id_at(&workspace, 0);
        let plain = path_of(&workspace, clip);
        let name = plain.file_name().expect("name").to_string_lossy();
        std::fs::write(plain.with_file_name(format!("pick.{name}")), []).expect("the name taken");
        pick_tag(&mut workspace);
        step(&mut workspace, Message::Folder(folder::Message::NextFile));
        for message in [Message::Undo, Message::Undo, Message::Redo, Message::Redo] {
            step(&mut workspace, message);
        }
        assert!(!workspace.unsaved_after_undo.contains(&clip));
        let _ = workspace.update(Message::Undo);
        assert!(workspace.unsaved_after_undo.contains(&clip), "journaled");
        flush_file_opened(&mut workspace);
        assert_eq!(path_of(&workspace, clip), plain);
        let (_, shown) = workspace.file_workspace().get_snapshot().expect("open");
        assert_eq!(shown.tags(), ["pick"]);
    }

    /// #737: the save of a first move is refused, a later move saves the clip under another tag.
    /// All of it undone and redone, every step can be undone and redone again, also when the
    /// last redo and the undo come before the clip's save has run.
    #[test]
    fn all_steps_undo_again_after_a_refused_save_and_a_later_move() {
        for quickly in [false, true] {
            let test_dir = TestDirectory::new(2);
            let mut workspace = workspace_for_moves(&test_dir);
            let clip = file_id_at(&workspace, 0);
            let plain = path_of(&workspace, clip);
            std::fs::write(&plain, []).expect("the clip on disk");
            let name = plain.file_name().expect("name").to_string_lossy();
            let taken = plain.with_file_name(format!("pick.{name}"));
            std::fs::write(&taken, []).expect("another clip has the name");
            let tags = |w: &FolderWorkspace| {
                let (_, shown) = w.file_workspace().get_snapshot().expect("open");
                let mut tags = shown.tags().to_vec();
                tags.sort();
                tags
            };

            pick_tag(&mut workspace);
            step_on_disk(
                &mut workspace,
                clip,
                Message::Folder(folder::Message::NextFile),
            );
            assert_eq!(
                path_of(&workspace, clip),
                plain,
                "setup: the save is refused"
            );
            std::fs::remove_file(&taken).expect("the name is free");
            step_on_disk(
                &mut workspace,
                clip,
                Message::Folder(folder::Message::PreviousFile),
            );
            let skip = workspace
                .file_workspace()
                .tag_list()
                .tag_id_by_name("skip")
                .expect("skip is a built-in tag");
            let _ = workspace.update(Message::TagPanel(tag_panel::Message::ToggleTag(skip)));
            step_on_disk(
                &mut workspace,
                clip,
                Message::Folder(folder::Message::NextFile),
            );
            assert_ne!(path_of(&workspace, clip), plain, "setup: saved with a tag");

            for _ in 0..5 {
                assert!(workspace.history.can_undo());
                step_on_disk(&mut workspace, clip, Message::Undo);
            }
            assert!(!workspace.history.can_undo(), "setup: all undone");
            assert_eq!(path_of(&workspace, clip), plain);
            for _ in 0..4 {
                step_on_disk(&mut workspace, clip, Message::Redo);
            }
            if quickly {
                let _ = workspace.update(Message::Redo);
                unload(&mut workspace);
                flush_file_opened(&mut workspace);
            } else {
                step_on_disk(&mut workspace, clip, Message::Redo);
            }
            assert!(!workspace.history.can_redo(), "all redone");

            step_on_disk(&mut workspace, clip, Message::Undo);
            assert!(workspace.history.can_redo(), "undone, quickly: {quickly}");
            assert_eq!(tags(&workspace), ["pick", "skip"], "quickly: {quickly}");
            step_on_disk(&mut workspace, clip, Message::Undo);
            assert_eq!(tags(&workspace), ["pick"], "quickly: {quickly}");
            for _ in 0..3 {
                step_on_disk(&mut workspace, clip, Message::Undo);
            }
            assert!(!workspace.history.can_undo(), "all undone again");
            assert_eq!(path_of(&workspace, clip), plain, "quickly: {quickly}");
            assert!(plain.exists(), "on disk, quickly: {quickly}");
            assert!(tags(&workspace).is_empty());
        }
    }

    /// #737 (review): an In point and a marker were saved by a move, but could not be by the save
    /// after its redo (another program holds the comment file). The next undo still shows them.
    #[test]
    fn an_undone_move_gives_back_what_the_save_after_its_redo_could_not_write() {
        let _storage = comment_file_storage(frename_core::MarkerStorage::Comment);
        let test_dir = TestDirectory::new(2);
        let mut workspace = workspace_for_moves(&test_dir);
        let clip = file_id_at(&workspace, 0);
        let plain = path_of(&workspace, clip);
        std::fs::write(&plain, []).expect("the clip on disk");
        pick_tag(&mut workspace);
        let _ = workspace.update(Message::MediaViewer(
            media_viewer::Message::SegmentStartMarked(3.0),
        ));
        send_marker(
            &mut workspace,
            crate::features::markers::Message::Add,
            1_000,
        );
        step_on_disk(
            &mut workspace,
            clip,
            Message::Folder(folder::Message::NextFile),
        );
        // The marker's edit wrote the comment file at once; the test's rename leaves it behind.
        let _ = std::fs::remove_file(format!("{}.comment.txt", plain.display()));
        for round in 0..2 {
            step_on_disk(&mut workspace, clip, Message::Undo);
            let open = workspace.file_workspace().file().map(|f| f.id());
            assert_eq!(open, Some(clip), "round {round}");
            assert_eq!(workspace.file_workspace().segment_start_secs(), Some(3.0));
            assert_eq!(marker_names(&workspace).len(), 1, "round {round}");

            step_on_disk(&mut workspace, clip, Message::Redo);
            // What the row reads when only the rename took.
            let path = path_of(&workspace, clip);
            let name = path.file_name().expect("name").to_string_lossy();
            let left = FileSnapshot::parse(&name);
            let dir = workspace.directory.as_mut().expect("folder");
            assert!(dir.rename_file(clip, &path, &left));
        }
    }

    /// #747: a clip is left with its markers in the video, its save done or refused, then an edit
    /// moves them into the comment. Undone back to the first move, the clip still has them, a
    /// save keeps them, and the steps can be redone.
    #[test]
    fn undoing_past_the_move_of_markers_into_the_comment_keeps_them() {
        use crate::features::markers::Message as M;
        let red = frename_core::MarkerColor::Red;
        for (refused, edited_first, comment_in_video) in [
            (false, false, false),
            (true, false, false),
            (true, true, false),
            (false, false, true),
            (true, false, true),
            (true, true, true),
        ] {
            let case = format!("{refused}, {edited_first}, {comment_in_video}");
            let test_dir = TestDirectory::new(2);
            let storage = frename_core::MarkerStorage::Comment;
            let (mut workspace, _guard) = workspace_with_video_markers(&test_dir, 2, 2, storage);
            let _in_video = comment_in_video.then(video_comment_storage);
            let shown = |w: &FolderWorkspace| w.file_workspace().markers().map(<[_]>::to_vec);
            assert_eq!(shown(&workspace).map(|m| m.len()), Some(2), "setup");
            if refused {
                let taken = test_dir.file_path("pick.file_0.mp4");
                std::fs::write(taken, []).expect("the name is taken");
                pick_tag(&mut workspace);
            }
            if edited_first {
                let guid = first_marker_guid(&workspace);
                let blue = frename_core::MarkerColor::Blue;
                send_marker(&mut workspace, M::SetColor(guid, blue), 0);
            }
            let left = shown(&workspace);
            for to in [folder::Message::NextFile, folder::Message::PreviousFile] {
                step(&mut workspace, Message::Folder(to));
            }
            let guid = first_marker_guid(&workspace);
            send_marker(&mut workspace, M::SetColor(guid, red), 0);
            let recolored = shown(&workspace);
            step(&mut workspace, Message::Folder(folder::Message::NextFile));
            let held = frename_core::FileTagger::load_markers(&test_dir.target_file());
            assert_eq!(held.unwrap_or_default(), [], "setup: out of the video");

            // Back to the first move, not past the tag before it.
            for _ in 0..4 {
                step(&mut workspace, Message::Undo);
            }
            assert_eq!(shown(&workspace), left, "undone, {case}");
            let id = file_id_at(&workspace, 0);
            assert!(workspace.unsaved_after_undo.contains(&id), "in no file yet");
            for _ in 0..3 {
                step(&mut workspace, Message::Redo);
            }
            assert_eq!(shown(&workspace), recolored, "redone, {case}");
            for _ in 0..3 {
                step(&mut workspace, Message::Undo);
            }
            for to in [folder::Message::NextFile, folder::Message::PreviousFile] {
                step(&mut workspace, Message::Folder(to));
            }
            assert_eq!(shown(&workspace), left, "saved, {case}");
        }
    }

    /// #745: the marker steps of a clip left and opened again are undone and redone, wherever the
    /// markers are kept.
    #[test]
    fn marker_steps_are_undone_after_the_clip_was_reopened() {
        use crate::features::markers::Message as M;
        for storage in [
            frename_core::MarkerStorage::InVideo,
            frename_core::MarkerStorage::Comment,
        ] {
            let _storage = comment_file_storage(storage);
            let test_dir = TestDirectory::new(2);
            let mut workspace = marker_workspace(&test_dir, 2);
            let colors = |w: &FolderWorkspace| -> Vec<_> {
                let markers = w.file_workspace().markers().unwrap_or_default();
                markers.iter().map(|m| m.color).collect()
            };
            send_marker(&mut workspace, M::Add, 1_000);
            let added = colors(&workspace);
            let guid = first_marker_guid(&workspace);
            let red = frename_core::MarkerColor::Red;
            send_marker(&mut workspace, M::SetColor(guid, red), 0);
            assert_eq!(colors(&workspace), [red], "setup: {storage:?}");

            step(&mut workspace, Message::Folder(folder::Message::NextFile));
            for round in 0..2 {
                step(&mut workspace, Message::Undo);
                assert_eq!(colors(&workspace), [red], "{storage:?} {round}: back");
                step(&mut workspace, Message::Undo);
                assert_eq!(colors(&workspace), added, "{storage:?} {round}: color");
                step(&mut workspace, Message::Undo);
                assert!(colors(&workspace).is_empty(), "{storage:?} {round}: added");
                step(&mut workspace, Message::Redo);
                assert_eq!(colors(&workspace), added, "{storage:?} {round}: redone");
                step(&mut workspace, Message::Redo);
                assert_eq!(colors(&workspace), [red], "{storage:?} {round}: redone");
                step(&mut workspace, Message::Redo);
            }
        }
    }

    /// #733: an In point set before a move that renamed nothing is still there when both were
    /// undone and redone and the move is undone again, also when the clip's save had not run yet
    /// when the move was redone.
    #[test]
    fn an_undone_move_keeps_the_in_point_redone_just_before_it() {
        for quickly in [false, true] {
            let test_dir = TestDirectory::new(2);
            let mut workspace = workspace_for_moves(&test_dir);
            step(
                &mut workspace,
                Message::MediaViewer(media_viewer::Message::SegmentStartMarked(3.0)),
            );
            step(&mut workspace, Message::Folder(folder::Message::NextFile));
            step(&mut workspace, Message::Undo);
            step(&mut workspace, Message::Undo);
            assert_eq!(workspace.file_workspace().segment_start_secs(), None);

            if quickly {
                redo_twice_quickly(&mut workspace);
            } else {
                step(&mut workspace, Message::Redo);
                step(&mut workspace, Message::Redo);
            }
            step(&mut workspace, Message::Undo);
            assert_eq!(
                workspace.file_workspace().segment_start_secs(),
                Some(3.0),
                "quickly: {quickly}"
            );
            step(&mut workspace, Message::Folder(folder::Message::NextFile));
            step(
                &mut workspace,
                Message::Folder(folder::Message::PreviousFile),
            );
            assert_eq!(
                workspace.file_workspace().segment_start_secs(),
                Some(3.0),
                "saved, quickly: {quickly}"
            );
        }
    }

    /// #738: two saves of a clip wait for its video, one that renames nothing (an undone tag) and
    /// one with a new tag. The move is recorded from the second: its undo takes back that
    /// rename, and the list has the name on disk.
    #[test]
    fn an_undone_move_takes_back_the_rename_of_its_own_save() {
        let test_dir = TestDirectory::new(2);
        let mut workspace = workspace_for_moves(&test_dir);
        let clip = file_id_at(&workspace, 0);
        let clip_file = |w: &FolderWorkspace| {
            let file = w.directory().and_then(|d| d.file_by_id(clip));
            file.cloned().expect("the clip")
        };
        let plain = clip_file(&workspace).file_path().to_path_buf();
        let name = plain.file_name().expect("name").to_string_lossy();
        let tagged = plain.with_file_name(format!("pick.{name}"));
        let skip = workspace
            .file_workspace()
            .tag_list()
            .tag_id_by_name("skip")
            .expect("skip is a built-in tag");

        let _ = workspace.update(Message::TagPanel(tag_panel::Message::ToggleTag(skip)));
        let _ = workspace.update(Message::Undo);
        flush_file_opened(&mut workspace);
        pick_tag(&mut workspace);
        step(&mut workspace, Message::Folder(folder::Message::NextFile));
        assert_eq!(clip_file(&workspace).file_path(), tagged, "setup: saved");

        // The test backend renames in memory only, the undo on disk.
        std::fs::write(&tagged, []).expect("the clip as saved");

        step(&mut workspace, Message::Undo);
        assert!(plain.exists() && !tagged.exists(), "renamed back on disk");
        let open = workspace.file_workspace().file().map(|f| f.id());
        assert_eq!(open, Some(clip), "back on the clip");
        let (_, shown) = workspace.file_workspace().get_snapshot().expect("open");
        assert_eq!(shown.tags(), ["pick"], "with its tag, unsaved");
    }

    /// #740: the save of an undone tag and the one of the move wait for the video together. The
    /// undo of the move gives back what the move saved: an In point set in between, a tag.
    #[test]
    fn an_undone_move_gives_back_what_its_own_save_wrote() {
        let test_dir = TestDirectory::new(2);
        let mut workspace = workspace_for_moves(&test_dir);
        pick_tag(&mut workspace);
        let _ = workspace.update(Message::Undo);
        flush_file_opened(&mut workspace);
        let _ = workspace.update(Message::MediaViewer(
            media_viewer::Message::SegmentStartMarked(3.0),
        ));
        step(&mut workspace, Message::Folder(folder::Message::NextFile));
        step(&mut workspace, Message::Undo);
        assert_eq!(workspace.file_workspace().segment_start_secs(), Some(3.0));

        // Both saves rename the clip here: the undo goes back over the second rename.
        let test_dir = TestDirectory::new(2);
        let mut workspace = workspace_for_moves(&test_dir);
        let clip = file_id_at(&workspace, 0);
        let clip_file = |w: &FolderWorkspace| {
            let file = w.directory().and_then(|d| d.file_by_id(clip));
            file.cloned().expect("the clip")
        };
        let skip = workspace
            .file_workspace()
            .tag_list()
            .tag_id_by_name("skip")
            .expect("skip is a built-in tag");
        let _ = workspace.update(Message::TagPanel(tag_panel::Message::ToggleTag(skip)));
        pick_tag(&mut workspace);
        let _ = workspace.update(Message::Undo);
        flush_file_opened(&mut workspace);
        pick_tag(&mut workspace);
        step(&mut workspace, Message::Folder(folder::Message::NextFile));
        // The test backend renames in memory only, the undo on disk.
        let saved = clip_file(&workspace).file_path().to_path_buf();
        std::fs::write(&saved, []).expect("the clip as saved");
        step(&mut workspace, Message::Undo);
        let open = workspace.file_workspace().file().map(|f| f.id());
        assert_eq!(open, Some(clip), "the move is undone, not refused");
        let row = clip_file(&workspace);
        let mut tags = row.snapshot().tags().to_vec();
        tags.sort();
        assert_eq!(tags, ["pick", "skip"], "with the tags the move saved");
        step(&mut workspace, Message::Undo);
        assert_eq!(clip_file(&workspace).snapshot().tags(), ["skip"]);
    }

    /// #740: away, back and away again before the video lets go: each move is a step of its own,
    /// recorded from its own save.
    #[test]
    fn moves_waiting_together_are_each_recorded_from_their_own_save() {
        let test_dir = TestDirectory::new(2);
        let mut workspace = workspace_for_moves(&test_dir);
        let mark_in = |w: &mut FolderWorkspace, secs| {
            let _ = w.update(Message::MediaViewer(
                media_viewer::Message::SegmentStartMarked(secs),
            ));
        };
        mark_in(&mut workspace, 1.0);
        for to in [folder::Message::NextFile, folder::Message::PreviousFile] {
            let _ = workspace.update(Message::Folder(to));
            flush_file_opened(&mut workspace);
        }
        mark_in(&mut workspace, 2.0);
        step(&mut workspace, Message::Folder(folder::Message::NextFile));
        assert!(workspace.navigation_targets.is_empty(), "all recorded");

        let shown = |w: &FolderWorkspace| w.file_workspace().segment_start_secs();
        step(&mut workspace, Message::Undo);
        assert_eq!(shown(&workspace), Some(2.0), "back from the second move");
        step(&mut workspace, Message::Undo);
        assert_eq!(shown(&workspace), Some(1.0), "the second In point undone");
        step(&mut workspace, Message::Undo);
        assert_eq!(shown(&workspace), None, "on the other clip");
        step(&mut workspace, Message::Undo);
        assert_eq!(shown(&workspace), Some(1.0), "back from the first move");
        step(&mut workspace, Message::Undo);
        assert_eq!(shown(&workspace), None, "all undone");
    }

    /// The player as the app drives it: `Unload`, the video's own teardown, then `Unloaded`.
    fn unload_for_real(workspace: &mut FolderWorkspace) {
        let _ = workspace.update(Message::MediaViewer(media_viewer::Message::Unload));
        let _ = workspace.update(Message::MediaViewer(media_viewer::Message::Video(
            media_viewer_video::Message::VideoUnloaded,
        )));
        unload(workspace);
    }

    /// #602: a redo that waited for the video and is then refused (here: the name is taken
    /// meanwhile) leaves the editor on the clip with its video open again, not a blank player;
    /// Ctrl+Z while it waits does nothing.
    #[test]
    fn a_refused_redo_that_waited_for_the_video_opens_it_again() {
        let test_dir = TestDirectory::new(2);
        let mut workspace = test_workspace();
        let _ = workspace.update(Message::FolderLoaded {
            directory: test_dir.directory(),
            target_file: Some(test_dir.target_file()),
        });
        flush_file_opened(&mut workspace);
        let file_0_id = file_id_at(&workspace, 0);
        let path_of = |w: &FolderWorkspace| {
            w.directory()
                .and_then(|d| d.file_by_id(file_0_id))
                .map(|f| f.file_path().to_path_buf())
                .expect("file_0")
        };
        let pick = workspace
            .file_workspace()
            .tag_list()
            .tag_id_by_name("pick")
            .expect("pick is a built-in tag");
        let _ = workspace.update(Message::TagPanel(tag_panel::Message::ToggleTag(pick)));
        let _ = workspace.update(Message::Folder(folder::Message::SelectFile(1)));
        flush_file_opened(&mut workspace);
        unload(&mut workspace);
        let renamed = path_of(&workspace);
        std::fs::write(&renamed, []).expect("the renamed clip on disk");
        let _ = workspace.update(Message::Undo);
        flush_file_opened(&mut workspace);
        unload(&mut workspace);
        assert!(workspace.needs_media_unload(), "file_0's video is open");
        std::fs::write(&renamed, "another clip").expect("the name taken meanwhile");

        let _ = workspace.update(Message::Redo);
        let task = workspace.update(Message::Undo);
        assert_eq!(task.units(), 0, "Ctrl+Z waits with the redo");
        unload_for_real(&mut workspace);
        assert_ne!(path_of(&workspace), renamed, "refused");
        assert!(workspace.history.can_redo(), "the step stays to redo");
        assert!(
            workspace.needs_media_unload(),
            "the clip's video opens again"
        );
    }

    fn unload(workspace: &mut FolderWorkspace) {
        let _ = workspace.update(Message::MediaViewer(
            crate::features::media_viewer::Message::Unloaded,
        ));
    }

    /// Issue #152 (review): markers deleted, the clip left and opened again before the save ran
    /// stay deleted, in the reopened clip and in the file once the save has run.
    #[test]
    fn deleted_markers_stay_deleted_when_the_clip_is_reopened_before_its_save() {
        use crate::features::markers::Message as M;
        for storage in [
            frename_core::MarkerStorage::InVideo,
            frename_core::MarkerStorage::Comment,
        ] {
            let test_dir = TestDirectory::new(2);
            let (mut workspace, _guard) = workspace_with_video_markers(&test_dir, 2, 1, storage);
            assert_eq!(marker_names(&workspace).len(), 1, "{storage:?}");
            let guid = first_marker_guid(&workspace);
            send_marker(&mut workspace, M::Delete(guid), 0);
            assert!(marker_names(&workspace).is_empty());

            leave_and_reopen_before_unload(&mut workspace);
            assert!(
                marker_names(&workspace).is_empty(),
                "{storage:?}: the deleted marker came back"
            );
            unload(&mut workspace);
            assert!(
                frename_core::FileTagger::load_markers(&test_dir.target_file())
                    .unwrap_or_default()
                    .is_empty(),
                "{storage:?}: the file still holds the marker"
            );
            let (id, snapshot) = workspace.file_workspace().get_snapshot().expect("open");
            let _ = workspace.update(Message::FileUpdated { id, snapshot });
            assert!(
                frename_core::FileTagger::load_markers(&test_dir.target_file())
                    .unwrap_or_default()
                    .is_empty(),
                "{storage:?}: saved again, the marker is back"
            );
            assert!(marker_names(&workspace).is_empty());
        }
    }

    /// Issue #152 (review): of several edits of one clip waiting for the unload, the newest one's
    /// markers are shown and saved.
    #[test]
    fn the_newest_of_several_pending_edits_gives_the_markers() {
        use crate::features::markers::Message as M;
        for storage in [
            frename_core::MarkerStorage::InVideo,
            frename_core::MarkerStorage::Comment,
        ] {
            let test_dir = TestDirectory::new(2);
            let (mut workspace, _guard) = workspace_with_video_markers(&test_dir, 2, 0, storage);
            send_marker(&mut workspace, M::Add, 1_000);
            leave_and_reopen_before_unload(&mut workspace);
            assert_eq!(marker_names(&workspace).len(), 1, "{storage:?}");
            let guid = first_marker_guid(&workspace);
            send_marker(&mut workspace, M::Delete(guid), 0);
            send_marker(&mut workspace, M::Add, 7_000);
            leave_and_reopen_before_unload(&mut workspace);
            assert_eq!(
                marker_names(&workspace),
                [(7_000, String::new())],
                "{storage:?}"
            );
            unload(&mut workspace);
            let (id, snapshot) = workspace.file_workspace().get_snapshot().expect("open");
            let _ = workspace.update(Message::FileUpdated { id, snapshot });
            let saved = match storage {
                frename_core::MarkerStorage::InVideo => {
                    frename_core::FileTagger::load_markers(&test_dir.target_file())
                        .unwrap_or_default()
                        .iter()
                        .map(|m| m.start_ms)
                        .collect::<Vec<_>>()
                }
                frename_core::MarkerStorage::Comment => {
                    let text = comment_file_text(&test_dir);
                    assert!(text.contains("0:07") && !text.contains("0:01"), "{text}");
                    vec![7_000]
                }
            };
            assert_eq!(saved, [7_000], "{storage:?}");
        }
    }

    /// Issue #152 (review): markers shown from the video (comment storage), edited, the clip left
    /// and opened again before the save: the save still takes them out of the video.
    #[test]
    fn video_markers_edited_then_reopened_before_the_save_leave_the_video() {
        use crate::features::markers::Message as M;
        let test_dir = TestDirectory::new(2);
        let (mut workspace, _guard) =
            workspace_with_video_markers(&test_dir, 2, 2, frename_core::MarkerStorage::Comment);
        assert_eq!(marker_names(&workspace).len(), 2);
        let guid = first_marker_guid(&workspace);
        send_marker(&mut workspace, M::Delete(guid), 0);
        leave_and_reopen_before_unload(&mut workspace);
        assert_eq!(marker_names(&workspace).len(), 1);
        unload(&mut workspace);
        assert!(
            frename_core::FileTagger::load_markers(&test_dir.target_file())
                .unwrap_or_default()
                .is_empty(),
            "the video no longer holds markers"
        );
        // Deleting the rest in the comment must not bring the video's back.
        let guid = first_marker_guid(&workspace);
        send_marker(&mut workspace, M::Delete(guid), 0);
        let (id, snapshot) = workspace.file_workspace().get_snapshot().expect("open");
        let _ = workspace.update(Message::FileUpdated { id, snapshot });
        assert!(marker_names(&workspace).is_empty());
        assert!(!comment_file_text(&test_dir).contains("0:"));
    }

    /// Issue #143 (d): a comment file that cannot be written keeps the markers and marks the
    /// file, like a failed write into the video does; the next edit tries again.
    #[test]
    fn a_comment_file_that_cannot_be_written_keeps_the_markers_and_marks_the_file() {
        use crate::features::markers::Message as M;
        let test_dir = TestDirectory::new(1);
        let _storage = comment_file_storage(frename_core::MarkerStorage::Comment);
        let mut workspace = marker_workspace(&test_dir, 1);
        let path = format!("{}.comment.txt", test_dir.target_file().display());
        std::fs::create_dir_all(&path).expect("a folder where the comment file goes");
        let id = file_id_at(&workspace, 0);
        send_marker(&mut workspace, M::Add, 1_000);
        assert!(workspace.unsaved_markers().contains_key(&id));
        assert_eq!(marker_names(&workspace).len(), 1, "still shown");

        std::fs::remove_dir_all(&path).expect("free the path");
        send_marker(&mut workspace, M::AddRange(5_000, 8_000), 0);
        assert!(
            !workspace.unsaved_markers().contains_key(&id),
            "written now"
        );
        assert!(comment_file_text(&test_dir).contains("0:05"));
    }

    /// A held `F2` grows its marker with the playhead; the release writes the range.
    #[test]
    fn a_held_f2_range_reaches_the_comment_file_on_release() {
        use crate::features::markers::Message as M;
        let test_dir = TestDirectory::new(1);
        let _storage = comment_file_storage(frename_core::MarkerStorage::Comment);
        let mut workspace = marker_workspace(&test_dir, 1);
        send_marker(&mut workspace, M::KeyDown, 41_000);
        assert!(comment_file_text(&test_dir).contains("0:41"), "the press");
        workspace
            .markers
            .backdate_recording(crate::features::markers::state_for_tests::RANGE_HOLD);
        send_marker(&mut workspace, M::KeyUp, 47_000);
        assert!(comment_file_text(&test_dir).contains("0:41–0:47"));
    }

    /// An edit undone back to what the video holds leaves no lines behind in the comment.
    #[test]
    fn markers_edited_back_to_the_videos_own_leave_no_comment_lines() {
        use crate::features::markers::Message as M;
        let test_dir = TestDirectory::new(1);
        let in_video = comment_file_storage(frename_core::MarkerStorage::InVideo);
        let mut workspace = marker_workspace(&test_dir, 1);
        send_marker(&mut workspace, M::Add, 1_000);
        let (id, snapshot) = workspace.file_workspace().get_snapshot().expect("open");
        let _ = workspace.update(Message::FileUpdated { id, snapshot });
        drop(in_video);
        let _storage = comment_file_storage(frename_core::MarkerStorage::Comment);
        let mut workspace = test_workspace();
        let _ = workspace.update(Message::FolderLoaded {
            directory: test_dir.directory(),
            target_file: Some(test_dir.target_file()),
        });
        flush_file_opened(&mut workspace);
        send_marker(&mut workspace, M::AddRange(5_000, 8_000), 0);
        assert!(comment_file_text(&test_dir).contains("0:05"));
        let _ = workspace.update(Message::Undo);
        assert_eq!(marker_names(&workspace).len(), 1);
        assert!(
            !comment_file_text(&test_dir).contains("0:0"),
            "{}",
            comment_file_text(&test_dir)
        );
    }

    // Issue #143, comments stored inside the video: the video cannot be written while it plays
    // (Windows locks it), so marker edits are in the recovery journal a second after they are
    // made and in the video's description when the clip is left.

    /// Comments in the video's description, markers kept in the comment, for this test only.
    fn video_comment_storage() -> frename_core::StorageGuard {
        frename_core::use_storage_on_this_thread(
            frename_core::MetadataStorage {
                comment: frename_core::CommentStorage::InVideo,
                in_out: frename_core::InOutStorage::InVideo,
            },
            frename_core::MarkerStorage::Comment,
        )
    }

    /// The comment as the clip on disk holds it, wherever comments are stored.
    fn comment_on_disk(path: &std::path::Path) -> String {
        frename_core::FileTagger::parse(path, &frename_core::FolderInfo::default())
            .comment()
            .to_string()
    }

    /// Leave the open clip: what it holds is saved.
    fn save_open_clip(workspace: &mut FolderWorkspace) {
        let (id, snapshot) = workspace.file_workspace().get_snapshot().expect("open");
        let _ = workspace.update(Message::FileUpdated { id, snapshot });
    }

    /// Open the second clip, then the first one again.
    fn reopen_first_clip(workspace: &mut FolderWorkspace) {
        let _ = workspace.update(Message::Folder(folder::Message::SelectFile(1)));
        flush_file_opened(workspace);
        let _ = workspace.update(Message::Folder(folder::Message::SelectFile(0)));
        flush_file_opened(workspace);
    }

    #[test]
    fn marker_edits_kept_in_a_comment_inside_the_video_are_journaled_then_saved() {
        use crate::features::markers::Message as M;
        let test_dir = TestDirectory::new(1);
        let _storage = video_comment_storage();
        let mut workspace = journal_workspace(&test_dir);
        let file = test_dir.target_file();

        send_marker(&mut workspace, M::Add, 65_000);
        tick(&mut workspace);
        assert_eq!(journal_files(&test_dir), 1, "journaled within a second");
        assert_eq!(comment_file_text(&test_dir), "", "no text file is made");

        save_open_clip(&mut workspace);
        assert!(comment_on_disk(&file).contains("1:05"), "added");
        assert_eq!(journal_files(&test_dir), 0, "saved: the entry goes");

        // Named and recolored, then deleted: each save carries the line along.
        let guid = first_marker_guid(&workspace);
        send_marker(&mut workspace, M::Open(guid.clone()), 65_000);
        send_marker(&mut workspace, type_name("Lion"), 65_000);
        send_marker(&mut workspace, M::Close, 65_000);
        send_marker(
            &mut workspace,
            M::SetColor(guid.clone(), frename_core::MarkerColor::Red),
            65_000,
        );
        save_open_clip(&mut workspace);
        let text = comment_on_disk(&file);
        assert!(text.contains("Lion") && text.contains("[red]"), "{text}");
        send_marker(&mut workspace, M::Delete(guid), 0);
        save_open_clip(&mut workspace);
        assert!(!comment_on_disk(&file).contains("Lion"), "deleted");
        assert!(frename_core::FileTagger::load_markers(&file)
            .unwrap_or_default()
            .is_empty());
    }

    #[test]
    fn markers_held_by_the_video_move_into_its_description_on_the_first_edit() {
        use crate::features::markers::Message as M;
        let test_dir = TestDirectory::new(1);
        let file = test_dir.target_file();
        let in_video = comment_file_storage(frename_core::MarkerStorage::InVideo);
        let mut workspace = marker_workspace(&test_dir, 1);
        send_marker(&mut workspace, M::Add, 1_000);
        send_marker(&mut workspace, M::AddRange(5_000, 8_000), 0);
        save_open_clip(&mut workspace);
        drop(in_video);

        let _storage = video_comment_storage();
        let mut workspace = FolderWorkspace::new();
        let _ = workspace.update(Message::FolderLoaded {
            directory: test_dir.directory(),
            target_file: Some(file.clone()),
        });
        flush_file_opened(&mut workspace);
        assert_eq!(marker_names(&workspace).len(), 2);
        save_open_clip(&mut workspace);
        assert_eq!(comment_on_disk(&file), "", "opening alone rewrites nothing");

        let guid = first_marker_guid(&workspace);
        send_marker(&mut workspace, M::Open(guid), 1_000);
        send_marker(&mut workspace, type_name("Edited"), 1_000);
        save_open_clip(&mut workspace);
        let text = comment_on_disk(&file);
        assert!(text.contains("Edited") && text.contains("0:05"), "{text}");
        assert!(frename_core::FileTagger::load_markers(&file)
            .unwrap_or_default()
            .is_empty());

        // The batch move has nothing left to do.
        assert!(matches!(
            frename_core::FileTagger::markers_to_comment_reporting(&file),
            Ok((frename_core::MoveOutcome::NothingToMove, 0))
        ));
    }

    #[test]
    fn markers_kept_in_a_comment_inside_the_video_survive_a_crash() {
        use crate::features::markers::Message as M;
        let test_dir = TestDirectory::new(1);
        let _storage = video_comment_storage();
        let mut workspace = journal_workspace(&test_dir);
        send_marker(&mut workspace, M::Add, 41_000);
        tick(&mut workspace);
        drop(workspace); // the process dies before the clip is left
        let lock = frename_core::recovery::InstanceLock::acquire().expect("the only instance");
        match frename_core::recovery::restore_all(&lock).as_slice() {
            [frename_core::recovery::Restored::Applied { path, summary }] => {
                assert_eq!(summary.markers, 1);
                assert!(comment_on_disk(path).contains("0:41"));
            }
            other => panic!("{other:?}"),
        }
    }

    /// A crash restore takes the video's markers out of it only when the comment holds them as
    /// they are (#195): two unnamed markers 0.3 s apart are merged by the comment's line format,
    /// so they stay in the video.
    #[test]
    fn a_crash_restore_keeps_markers_the_comment_cannot_hold_in_the_video() {
        use crate::features::markers::Message as M;
        let test_dir = TestDirectory::new(1);
        let file = test_dir.target_file();
        let in_video = frename_core::use_storage_on_this_thread(
            frename_core::MetadataStorage {
                comment: frename_core::CommentStorage::InVideo,
                in_out: frename_core::InOutStorage::InVideo,
            },
            frename_core::MarkerStorage::InVideo,
        );
        drop(marker_workspace(&test_dir, 1));
        let other = frename_core::Marker {
            name: "Other".to_string(),
            ..frename_core::Marker::new(30_000)
        };
        let guid = other.guid.clone().expect("a guid");
        let held = vec![
            frename_core::Marker::new(1_000),
            frename_core::Marker::new(1_300),
            other,
        ];
        frename_core::FileTagger::save_markers(&file, &held, &Default::default())
            .expect("markers in the video");
        drop(in_video);

        let _storage = video_comment_storage();
        frename_core::recovery::use_dir_on_this_thread(test_dir.file_path("recovery"));
        let mut workspace = test_workspace();
        let _ = workspace.update(Message::FolderLoaded {
            directory: test_dir.directory(),
            target_file: Some(file.clone()),
        });
        flush_file_opened(&mut workspace);
        send_marker(&mut workspace, M::Open(guid), 30_000);
        send_marker(&mut workspace, type_name(" edited"), 30_000);
        send_marker(&mut workspace, M::Close, 30_000);
        tick(&mut workspace);
        drop(workspace); // the process dies before the clip is left
        let lock = frename_core::recovery::InstanceLock::acquire().expect("the only instance");
        let restored = frename_core::recovery::restore_all(&lock);
        assert!(
            matches!(
                restored.as_slice(),
                [frename_core::recovery::Restored::Applied { .. }]
            ),
            "{restored:?}"
        );
        let kept = frename_core::FileTagger::load_markers(&file).unwrap_or_default();
        assert_eq!(
            kept.iter().map(|m| m.start_ms).collect::<Vec<_>>(),
            [1_000, 1_300, 30_000],
            "the markers the comment cannot hold are still in the video"
        );
    }

    /// A save that does not take (here a file already has the clip's new name; a read-only or
    /// busy video fails the same way) keeps markers kept in the video's description: the file is
    /// marked in the list, the clip shows them when opened again, and the next save writes them.
    #[test]
    fn a_save_that_fails_keeps_markers_kept_in_the_videos_description() {
        use crate::features::markers::Message as M;
        let test_dir = TestDirectory::new(2);
        let _storage = video_comment_storage();
        let mut workspace = marker_workspace(&test_dir, 2);
        let id = file_id_at(&workspace, 0);
        pick_tag(&mut workspace);
        let (_, wanted) = workspace.file_workspace().get_snapshot().expect("open");
        let blocker = test_dir.file_path(&wanted.file_name());
        std::fs::write(&blocker, "taken").expect("a file with the new name");

        send_marker(&mut workspace, M::Add, 65_000);
        save_open_clip(&mut workspace);
        assert!(workspace.unsaved_markers().contains_key(&id), "marked");
        let file = test_dir.target_file();
        assert!(!comment_on_disk(&file).contains("1:05"), "not written");

        // Opened again, the clip still shows the marker; the next save writes it.
        reopen_first_clip(&mut workspace);
        assert_eq!(marker_names(&workspace).len(), 1, "still shown");
        std::fs::remove_file(&blocker).expect("free the name");
        save_open_clip(&mut workspace);
        assert!(
            !workspace.unsaved_markers().contains_key(&id),
            "written now"
        );
        let saved = workspace
            .directory
            .as_ref()
            .and_then(|d| d.file_by_id(id))
            .map(|f| f.file_path().to_path_buf())
            .expect("the clip");
        assert!(comment_on_disk(&saved).contains("1:05"));
    }

    /// Issue #278: deleting markers on a clip whose save fails is noticed. The comment on disk
    /// still holds the deleted lines, which is more than what was written, not a write that took.
    #[test]
    fn a_failed_save_that_only_deletes_markers_marks_the_file() {
        use crate::features::markers::Message as M;
        let test_dir = TestDirectory::new(2);
        let _storage = video_comment_storage();
        let mut workspace = marker_workspace(&test_dir, 2);
        let id = file_id_at(&workspace, 0);
        send_marker(&mut workspace, M::Add, 65_000);
        save_open_clip(&mut workspace);
        assert!(!workspace.unsaved_markers().contains_key(&id), "written");
        let file = test_dir.target_file();
        assert!(comment_on_disk(&file).contains("1:05"), "on disk");

        // The new name is taken, so nothing of the next save reaches the video.
        pick_tag(&mut workspace);
        let (_, wanted) = workspace.file_workspace().get_snapshot().expect("open");
        std::fs::write(test_dir.file_path(&wanted.file_name()), "taken").expect("a blocker");
        let guid = workspace
            .file_workspace()
            .markers()
            .and_then(|markers| markers.first())
            .and_then(|marker| marker.guid.clone())
            .expect("the marker");
        send_marker(&mut workspace, M::Delete(guid), 0);
        save_open_clip(&mut workspace);
        assert!(comment_on_disk(&file).contains("1:05"), "still on disk");
        assert!(
            workspace.unsaved_markers().contains_key(&id),
            "the deletion did not reach the video: the file is marked"
        );
    }

    /// A marker line typed into the comment box is not a failed write: neither the save nor the
    /// save after opening the clip again marks the file, in both storages.
    fn a_typed_marker_line_is_not_a_failed_write(comment: frename_core::CommentStorage) {
        let test_dir = TestDirectory::new(2);
        let _storage = frename_core::use_storage_on_this_thread(
            frename_core::MetadataStorage {
                comment,
                in_out: frename_core::InOutStorage::InVideo,
            },
            frename_core::MarkerStorage::Comment,
        );
        let mut workspace = marker_workspace(&test_dir, 2);
        let id = file_id_at(&workspace, 0);
        // A marker of frename's own, so the save writes markers into the comment.
        send_marker(
            &mut workspace,
            crate::features::markers::Message::AddRange(5_000, 8_000),
            0,
        );
        let _ = workspace.update(Message::CommentAction(
            iced::widget::text_editor::Action::Edit(iced::widget::text_editor::Edit::Paste(
                std::sync::Arc::new("0:41 — Lion".to_string()),
            )),
        ));
        save_open_clip(&mut workspace);
        assert!(
            !workspace.unsaved_markers().contains_key(&id),
            "{comment:?}"
        );
        reopen_first_clip(&mut workspace);
        save_open_clip(&mut workspace);
        assert!(
            !workspace.unsaved_markers().contains_key(&id),
            "{comment:?}"
        );
    }

    #[test]
    fn a_typed_marker_line_is_not_a_failed_write_with_comments_in_text_files() {
        a_typed_marker_line_is_not_a_failed_write(frename_core::CommentStorage::TextFile);
    }

    #[test]
    fn a_typed_marker_line_is_not_a_failed_write_with_comments_inside_the_video() {
        a_typed_marker_line_is_not_a_failed_write(frename_core::CommentStorage::InVideo);
    }

    /// A name with a separator in it (` -- ` would start the marker's comment) is written in
    /// quotes and kept whole (#643): a successful write, the file is not marked.
    #[test]
    fn a_marker_name_with_a_comment_separator_is_not_a_failed_write() {
        use crate::features::markers::Message as M;
        let test_dir = TestDirectory::new(1);
        let _storage = video_comment_storage();
        let mut workspace = marker_workspace(&test_dir, 1);
        let id = file_id_at(&workspace, 0);
        send_marker(&mut workspace, M::Add, 65_000);
        let guid = first_marker_guid(&workspace);
        send_marker(&mut workspace, M::Open(guid), 65_000);
        send_marker(&mut workspace, type_name("intro -- take 2"), 65_000);
        send_marker(&mut workspace, M::Close, 65_000);
        save_open_clip(&mut workspace);
        assert!(comment_on_disk(&test_dir.target_file()).contains("\"intro -- take 2\""));
        assert!(!workspace.unsaved_markers().contains_key(&id), "not marked");
    }

    /// Markers held by the video that the comment's lines would merge or cut stay in the video
    /// when another marker is edited: the comment does not hold them as they are. `comment` is
    /// typed into the clip's comment first.
    fn markers_the_comment_cannot_hold_stay_in_the_video(
        held: Vec<frename_core::Marker>,
        comment: &str,
    ) {
        use crate::features::markers::Message as M;
        let test_dir = TestDirectory::new(1);
        let file = test_dir.target_file();
        let in_video = frename_core::use_storage_on_this_thread(
            frename_core::MetadataStorage {
                comment: frename_core::CommentStorage::InVideo,
                in_out: frename_core::InOutStorage::InVideo,
            },
            frename_core::MarkerStorage::InVideo,
        );
        drop(marker_workspace(&test_dir, 1));
        let other = frename_core::Marker {
            name: "Other".to_string(),
            ..frename_core::Marker::new(30_000)
        };
        let guid = other.guid.clone().expect("a guid");
        let held: Vec<frename_core::Marker> = held.into_iter().chain([other]).collect();
        frename_core::FileTagger::save_markers(&file, &held, &Default::default())
            .expect("markers in the video");
        drop(in_video);

        let _storage = video_comment_storage();
        let mut workspace = FolderWorkspace::new();
        let _ = workspace.update(Message::FolderLoaded {
            directory: test_dir.directory(),
            target_file: Some(file.clone()),
        });
        flush_file_opened(&mut workspace);
        // The clip's own comment text, typed in.
        let _ = workspace.update(Message::CommentAction(
            iced::widget::text_editor::Action::Edit(iced::widget::text_editor::Edit::Paste(
                std::sync::Arc::new(comment.to_string()),
            )),
        ));
        send_marker(&mut workspace, M::Open(guid), 30_000);
        send_marker(&mut workspace, type_name(" edited"), 30_000);
        send_marker(&mut workspace, M::Close, 30_000);
        save_open_clip(&mut workspace);
        assert_eq!(
            frename_core::FileTagger::load_markers(&file),
            Some(held),
            "still in the video"
        );
    }

    #[test]
    fn unnamed_markers_close_by_stay_in_the_video() {
        markers_the_comment_cannot_hold_stay_in_the_video(
            vec![
                frename_core::Marker::new(1_000),
                frename_core::Marker::new(1_300),
            ],
            "",
        );
    }

    #[test]
    fn markers_at_one_time_stay_in_the_video() {
        let a = frename_core::Marker {
            name: "A".to_string(),
            ..frename_core::Marker::new(1_000)
        };
        let b = frename_core::Marker {
            name: "B".to_string(),
            color: frename_core::MarkerColor::Red,
            ..frename_core::Marker::new(1_000)
        };
        markers_the_comment_cannot_hold_stay_in_the_video(vec![a, b], "");
    }

    #[test]
    fn an_ai_marker_with_a_comment_stays_in_the_video() {
        let street = frename_core::Marker {
            name: "Street".to_string(),
            comment: "keep this note".to_string(),
            color: frename_core::AI_MARKER_COLOR,
            ai: true,
            ..frename_core::Marker::new(2_000)
        };
        markers_the_comment_cannot_hold_stay_in_the_video(vec![street], "AI: Two lions.");
    }

    /// Markers that keep failing to be written are said once, not at every save.
    #[test]
    fn unsaved_markers_are_said_once() {
        let test_dir = TestDirectory::new(1);
        let mut workspace = marker_workspace(&test_dir, 1);
        let id = file_id_at(&workspace, 0);
        let text = &super::marker_actions::markers_not_saved();
        assert_eq!(
            workspace.keep_unsaved_markers(id, Vec::new(), text).units(),
            1
        );
        assert_eq!(
            workspace.keep_unsaved_markers(id, Vec::new(), text).units(),
            0
        );
        assert!(workspace.unsaved_markers().contains_key(&id));
    }

    /// Markers stored in the video that it refuses are said once, like those of a comment inside it.
    #[test]
    fn markers_a_video_refuses_are_said_once() {
        let test_dir = TestDirectory::new(1);
        let mut workspace = marker_workspace(&test_dir, 1);
        let id = file_id_at(&workspace, 0);
        let path = test_dir.target_file();
        let markers = [frename_core::Marker::new(1_000)];
        let failed = || Err(frename_core::MarkersError::WriteFailed("in use".into()));
        assert_eq!(
            workspace
                .markers_written(id, &path, &markers, failed())
                .units(),
            1
        );
        assert_eq!(
            workspace
                .markers_written(id, &path, &markers, failed())
                .units(),
            0
        );
        assert!(workspace.unsaved_markers().contains_key(&id));
    }

    /// With the comment in a text file, the batch move after an edit has nothing left to do.
    #[test]
    fn the_batch_move_after_a_marker_edit_is_a_no_op() {
        use crate::features::markers::Message as M;
        let test_dir = TestDirectory::new(1);
        let file = test_dir.target_file();
        let in_video = comment_file_storage(frename_core::MarkerStorage::InVideo);
        let mut workspace = marker_workspace(&test_dir, 1);
        send_marker(&mut workspace, M::Add, 1_000);
        save_open_clip(&mut workspace);
        drop(in_video);
        let _storage = comment_file_storage(frename_core::MarkerStorage::Comment);
        let mut workspace = FolderWorkspace::new();
        let _ = workspace.update(Message::FolderLoaded {
            directory: test_dir.directory(),
            target_file: Some(file.clone()),
        });
        flush_file_opened(&mut workspace);
        send_marker(&mut workspace, M::AddRange(5_000, 8_000), 0);
        save_open_clip(&mut workspace);
        let before = comment_file_text(&test_dir);
        assert!(matches!(
            frename_core::FileTagger::markers_to_comment_reporting(&file),
            Ok((frename_core::MoveOutcome::NothingToMove, 0))
        ));
        assert_eq!(comment_file_text(&test_dir), before);
    }

    /// Issue #171: a click on a row that is in view opens it without scrolling the list; with the
    /// viewport unknown, or the row out of view, the list scrolls to it as before.
    #[test]
    fn opening_a_marker_row_in_view_does_not_scroll_the_list() {
        use crate::features::markers::Message as M;
        let test_dir = TestDirectory::new(1);
        let mut workspace = marker_workspace(&test_dir, 1);
        send_marker(&mut workspace, M::Add, 1_000);
        send_marker(&mut workspace, M::Close, 1_000);
        let guid = workspace.file_workspace().markers().unwrap()[0]
            .guid
            .clone()
            .expect("a guid");
        let unknown = workspace.handle_marker(M::Open(guid.clone()), 1_000);
        send_marker(&mut workspace, M::Close, 1_000);
        let _ = workspace.handle_marker(M::Scrolled(0.0, 600.0), 1_000);
        let in_view = workspace.handle_marker(M::Open(guid), 1_000);
        assert_eq!(unknown.units(), in_view.units() + 1);
    }

    /// Issue #145: F2 on a frame that already has a marker opens that marker; it adds no second.
    #[test]
    fn f2_on_a_frame_with_a_marker_opens_it_instead_of_adding_another() {
        use crate::features::markers::Message as M;
        let test_dir = TestDirectory::new(1);
        let mut workspace = marker_workspace(&test_dir, 1);
        send_marker(&mut workspace, M::Add, 63_558);
        send_marker(&mut workspace, M::Close, 63_558);
        assert!(!workspace.markers().is_editing());
        send_marker(&mut workspace, M::Add, 63_558);
        assert_eq!(marker_names(&workspace).len(), 1);
        assert!(workspace.markers().is_editing());
        send_marker(&mut workspace, M::Close, 63_558);
        send_marker(&mut workspace, M::Add, 63_558 + 100);
        assert_eq!(
            marker_names(&workspace).len(),
            1,
            "within the snap is the same marker"
        );
    }

    /// Issue #140: the open clip's unsaved edits are in the recovery journal a second after they
    /// change, and the entry goes once they are saved or undone.
    fn journal_workspace(test_dir: &TestDirectory) -> FolderWorkspace {
        frename_core::recovery::use_dir_on_this_thread(test_dir.file_path("recovery"));
        // The clips are real files: a journal entry says which file it was made on.
        marker_workspace(test_dir, test_dir.directory().files_in_order().count())
    }

    /// One second passes: what the tick would write is written (here, at once).
    fn tick(workspace: &mut FolderWorkspace) {
        if let Some((id, entry)) = workspace.journal_next_write() {
            let result = frename_core::recovery::write(&entry).map_err(|e| e.to_string());
            workspace.journal_written(id, Some((entry, result)));
        }
    }

    fn journal_files(test_dir: &TestDirectory) -> usize {
        std::fs::read_dir(test_dir.file_path("recovery"))
            .map(|dir| {
                dir.filter_map(Result::ok)
                    .filter(|e| e.path().extension().is_some_and(|x| x == "json"))
                    .count()
            })
            .unwrap_or(0)
    }

    fn pick_tag(workspace: &mut FolderWorkspace) {
        let tag_list = workspace.file_workspace().tag_list();
        let id = tag_list
            .filtered_display_tag_ids()
            .iter()
            .find(|id| tag_list.get_tag(**id).is_some_and(|t| t.tag() == "pick"))
            .copied()
            .expect("pick is a built-in tag");
        let _ = workspace.update(Message::TagPanel(tag_panel::Message::ToggleTag(id)));
    }

    /// A folder opened again after a crash: the recovery entry of its open clip, with the tag
    /// "pick", could not be read at the start, and can be read by now.
    fn workspace_with_an_unread_entry(
        test_dir: &TestDirectory,
        lock: &frename_core::recovery::InstanceLock,
    ) -> FolderWorkspace {
        let mut workspace = journal_workspace(test_dir);
        pick_tag(&mut workspace);
        tick(&mut workspace);
        drop(workspace); // the process dies before the clip is left
        let recovery = test_dir.file_path("recovery");
        let entry = std::fs::read_dir(&recovery)
            .expect("recovery")
            .map(|e| e.expect("entry").path())
            .find(|p| p.extension().is_some_and(|e| e == "json"))
            .expect("the entry");
        // A folder in its place cannot be read, as a file another program holds.
        let held = recovery.join("held");
        std::fs::rename(&entry, &held).expect("move");
        std::fs::create_dir(&entry).expect("a folder");
        let restored = frename_core::recovery::restore_all(lock);
        assert!(
            matches!(
                restored.as_slice(),
                [frename_core::recovery::Restored::Ignored { .. }]
            ),
            "{restored:?}"
        );
        std::fs::remove_dir(&entry).expect("remove");
        std::fs::rename(&held, &entry).expect("let go");

        let mut workspace = test_workspace();
        let _ = workspace.update(Message::FolderLoaded {
            directory: test_dir.directory(),
            target_file: Some(test_dir.target_file()),
        });
        flush_file_opened(&mut workspace);
        workspace
    }

    /// #849: opening a clip and leaving it changes nothing, so the next start still brings the
    /// work back.
    #[test]
    fn looking_at_a_clip_keeps_its_unread_recovery_entry() {
        let test_dir = TestDirectory::new(2);
        frename_core::recovery::use_dir_on_this_thread(test_dir.file_path("recovery"));
        let lock = frename_core::recovery::InstanceLock::acquire().expect("the only instance");
        let mut workspace = workspace_with_an_unread_entry(&test_dir, &lock);

        let (id, snapshot) = workspace.file_workspace().get_snapshot().expect("open");
        let _ = workspace.update(Message::FileUpdated { id, snapshot });
        drop(workspace);

        let restored = frename_core::recovery::restore_all(&lock);
        assert!(
            matches!(
                restored.as_slice(),
                [frename_core::recovery::Restored::Applied { .. }]
            ),
            "{restored:?}"
        );
    }

    /// #849: what a batch action wrote into a clip is newer than its unread recovery entry.
    #[test]
    fn a_batch_action_sets_an_unread_recovery_entry_aside() {
        let test_dir = TestDirectory::new(2);
        frename_core::recovery::use_dir_on_this_thread(test_dir.file_path("recovery"));
        let lock = frename_core::recovery::InstanceLock::acquire().expect("the only instance");
        let mut workspace = workspace_with_an_unread_entry(&test_dir, &lock);

        // As an action does: it writes the clip, and hands over what the clip holds now.
        let (id, mut snapshot) = workspace.file_workspace().get_snapshot().expect("open");
        let path = workspace.open_clip_path().expect("open");
        snapshot.set_comment("Described".to_string());
        frename_core::FileTagger::save(&snapshot, &path);
        let result = ItemResult::new(ItemStatus::Done, Some((path, snapshot)));
        let _ = workspace.update(Message::BatchItemDone {
            id,
            result: Box::new(result),
        });

        assert_eq!(journal_files(&test_dir), 0);
        assert!(test_dir.file_path("recovery/kept").is_dir());
    }

    #[test]
    fn unsaved_edits_reach_the_journal_on_the_tick_and_go_when_saved() {
        let test_dir = TestDirectory::new(2);
        let mut workspace = journal_workspace(&test_dir);
        tick(&mut workspace);
        assert_eq!(journal_files(&test_dir), 0, "nothing changed yet");

        pick_tag(&mut workspace);
        tick(&mut workspace);
        assert_eq!(journal_files(&test_dir), 1, "a tag is journaled");

        // Saving (leaving the clip) applies the edits: the entry goes.
        let (id, snapshot) = workspace.file_workspace().get_snapshot().expect("open");
        let _ = workspace.update(Message::FileUpdated { id, snapshot });
        assert_eq!(journal_files(&test_dir), 0, "saved");
    }

    #[test]
    fn the_save_status_follows_the_edits_and_the_journal() {
        use crate::features::file_name_panel::SaveStatus;
        let test_dir = TestDirectory::new(2);
        let mut workspace = journal_workspace(&test_dir);
        assert_eq!(
            workspace.save_status(),
            Some(SaveStatus::Saved),
            "just opened"
        );

        // An edit the journal does not hold yet: nothing is claimed.
        pick_tag(&mut workspace);
        assert_eq!(workspace.save_status(), None, "before the tick");
        tick(&mut workspace);
        assert_eq!(workspace.save_status(), Some(SaveStatus::InRecovery));

        // Undone to what the file holds, with the old entry still on disk for a tick.
        let _ = workspace.update(Message::Undo);
        assert_eq!(workspace.save_status(), Some(SaveStatus::Saved), "undone");

        // Another kind of edit gets the same treatment.
        use iced::widget::text_editor::{Action, Edit};
        let _ = workspace.update(Message::CommentAction(Action::Edit(Edit::Insert('g'))));
        assert_eq!(workspace.save_status(), None, "before the tick");
        tick(&mut workspace);
        assert_eq!(workspace.save_status(), Some(SaveStatus::InRecovery));
    }

    /// The journal holds the edits: a clip with one pick, ticked once.
    fn in_recovery(test_dir: &TestDirectory) -> FolderWorkspace {
        use crate::features::file_name_panel::SaveStatus;
        let mut workspace = journal_workspace(test_dir);
        pick_tag(&mut workspace);
        tick(&mut workspace);
        assert_eq!(workspace.save_status(), Some(SaveStatus::InRecovery));
        workspace
    }

    fn other_file(workspace: &FolderWorkspace) -> FileId {
        let dir = workspace.directory().expect("dir");
        let open = workspace.file_workspace().file().expect("open").id();
        dir.files_in_order()
            .map(|f| f.id())
            .find(|id| *id != open)
            .expect("second file")
    }

    #[test]
    fn a_clip_whose_save_is_still_pending_is_not_called_saved() {
        use crate::features::file_name_panel::SaveStatus;
        let test_dir = TestDirectory::new(2);
        let mut workspace = journal_workspace(&test_dir);
        // Reopened with edits that are not on disk yet: unsaved though it equals the baseline.
        workspace.journal_force = true;
        assert_eq!(workspace.save_status(), None, "not journaled yet");
        tick(&mut workspace);
        assert_eq!(workspace.save_status(), Some(SaveStatus::InRecovery));
    }

    #[test]
    fn markers_that_are_not_in_the_file_are_not_called_saved() {
        let test_dir = TestDirectory::new(2);
        let mut workspace = journal_workspace(&test_dir);
        let id = workspace.file_workspace().file().expect("open").id();
        workspace.unsaved_markers.insert(id, Vec::new());
        assert_eq!(workspace.save_status(), None);
    }

    #[test]
    fn an_entry_of_another_clip_does_not_make_this_one_safe() {
        let test_dir = TestDirectory::new(2);
        let mut workspace = in_recovery(&test_dir);
        let other = other_file(&workspace);
        let (_, entry) = workspace.journal_written.take().expect("written");
        workspace.journal_written = Some((other, entry));
        assert_eq!(workspace.save_status(), None);
    }

    #[test]
    fn a_failed_journal_write_is_not_called_saved_to_recovery() {
        let test_dir = TestDirectory::new(2);
        let mut workspace = journal_workspace(&test_dir);
        pick_tag(&mut workspace);
        let (id, entry) = workspace.journal_next_write().expect("a write");
        workspace.journal_written(id, Some((entry, Err("disk full".to_string()))));
        assert_eq!(workspace.save_status(), None);
    }

    #[test]
    fn edits_whose_write_is_still_running_are_not_called_saved_to_recovery() {
        let test_dir = TestDirectory::new(2);
        let mut workspace = journal_workspace(&test_dir);
        pick_tag(&mut workspace);
        // The write starts and has not come back.
        let _ = workspace.journal_next_write().expect("a write");
        assert_eq!(workspace.save_status(), None);
    }

    #[test]
    fn a_clip_other_than_the_baseline_says_nothing() {
        let test_dir = TestDirectory::new(2);
        let mut workspace = in_recovery(&test_dir);
        let other = other_file(&workspace);
        let (_, baseline) = workspace.journal_baseline.take().expect("baseline");
        workspace.journal_baseline = Some((other, baseline));
        assert_eq!(workspace.save_status(), None);
    }

    #[test]
    fn a_running_job_says_nothing() {
        use crate::features::file_name_panel::SaveStatus;
        let test_dir = TestDirectory::new(2);
        let mut workspace = journal_workspace(&test_dir);
        let _ = workspace.update(Message::Folder(folder::Message::SetBatchMode(true)));
        assert_eq!(workspace.save_status(), Some(SaveStatus::Saved));
        let _ = workspace.update(Message::Batch(batch::Message::Run));
        assert!(workspace.is_batch_running());
        assert!(workspace.file_workspace().file().is_some());
        assert_eq!(workspace.save_status(), None);
    }

    #[test]
    fn a_clip_renamed_since_its_write_has_no_entry_under_its_name() {
        let test_dir = TestDirectory::new(2);
        let mut workspace = in_recovery(&test_dir);
        let id = workspace.file_workspace().file().expect("open").id();
        let snapshot = workspace.file_workspace().tag_list().file_snapshot();
        let new_path = test_dir.file_path("renamed.mp4");
        let dir = workspace.directory.as_mut().expect("dir");
        assert!(dir.rename_file(id, &new_path, &snapshot));
        assert_eq!(
            workspace.save_status(),
            None,
            "the entry is under the old path"
        );
    }

    #[test]
    fn undoing_everything_takes_the_entry_out_again() {
        let test_dir = TestDirectory::new(1);
        let mut workspace = journal_workspace(&test_dir);
        pick_tag(&mut workspace);
        tick(&mut workspace);
        assert_eq!(journal_files(&test_dir), 1);
        let _ = workspace.update(Message::Undo);
        tick(&mut workspace);
        assert_eq!(journal_files(&test_dir), 0, "back to what is on disk");
    }

    /// #611: Ctrl+Z of a move renames the clip back but brings it back with the tag the move
    /// saved. That tag is not on disk: the clip is not "saved", the journal keeps it, and a
    /// file action saves first. A redo puts the tag back on disk.
    #[test]
    fn an_undone_move_brings_the_clip_back_unsaved() {
        use crate::features::file_name_panel::SaveStatus;
        let test_dir = TestDirectory::new(2);
        let mut workspace = journal_workspace(&test_dir);
        let a = file_id_at(&workspace, 0);
        pick_tag(&mut workspace);
        let _ = workspace.update(Message::Folder(folder::Message::NextFile));
        flush_file_opened(&mut workspace);
        let pending = workspace.pending_file_updates.clone();
        let _ = workspace.update(Message::MediaViewer(
            crate::features::media_viewer::Message::Unloaded,
        ));
        let (id, snapshot) = pending.into_iter().next().expect("the left clip's save");
        let _ = workspace.update(Message::FileUpdated { id, snapshot });
        let renamed = workspace
            .directory()
            .and_then(|dir| dir.file_by_id(a))
            .expect("row")
            .file_path()
            .to_path_buf();
        // Tests use the in-memory tagger: the rename the real one makes is done here.
        std::fs::rename(test_dir.file_path("file_0.mp4"), &renamed).expect("rename");

        let _ = workspace.update(Message::Undo);
        flush_file_opened(&mut workspace);
        assert_eq!(workspace.file_workspace().file().map(|f| f.id()), Some(a));
        // The clip the undo left is saved once its video lets go, after this one reopened: that
        // save must not mark this one saved.
        let pending = workspace.pending_file_updates.clone();
        assert!(!pending.is_empty(), "the left clip's save waits");
        let _ = workspace.update(Message::MediaViewer(
            crate::features::media_viewer::Message::Unloaded,
        ));
        for (id, snapshot) in pending {
            let _ = workspace.update(Message::FileUpdated { id, snapshot });
        }
        assert!(test_dir.file_path("file_0.mp4").exists(), "renamed back");
        let tag_list = workspace.file_workspace().tag_list();
        let pick = tag_list
            .tag_id_by_name("pick")
            .and_then(|id| tag_list.get_tag(id));
        assert!(pick.is_some_and(|t| t.is_checked()), "the tag comes back");
        assert_ne!(workspace.save_status(), Some(SaveStatus::Saved));
        assert!(workspace.open_file_unsaved(a), "a file action saves first");
        tick(&mut workspace);
        assert_eq!(journal_files(&test_dir), 1, "the tag is journaled");
        assert_eq!(workspace.save_status(), Some(SaveStatus::InRecovery));

        // The redo renames the open clip: it waits for the video to let go (#602).
        let _ = workspace.update(Message::Redo);
        let _ = workspace.update(Message::MediaViewer(
            crate::features::media_viewer::Message::Unloaded,
        ));
        assert!(!workspace.history.can_redo(), "redone");
        // The next clip opens, and the one left is saved.
        flush_file_opened(&mut workspace);
        for (id, snapshot) in workspace.pending_file_updates.clone() {
            let _ = workspace.update(Message::FileUpdated { id, snapshot });
        }
        assert!(!workspace.unsaved_after_undo.contains(&a), "on disk again");
    }

    #[test]
    fn a_crash_after_a_tick_is_restored_at_the_next_start() {
        let test_dir = TestDirectory::new(1);
        let mut workspace = journal_workspace(&test_dir);
        pick_tag(&mut workspace);
        tick(&mut workspace);
        drop(workspace); // the process dies here: no save, no close
        let lock = frename_core::recovery::InstanceLock::acquire().expect("the only instance");
        // A second frename must not treat this one's live entries as leftovers.
        let reports = frename_core::recovery::restore_all(&lock);
        match reports.as_slice() {
            [frename_core::recovery::Restored::Applied { summary, .. }] => {
                assert_eq!(summary.tags, 1);
            }
            other => panic!("{other:?}"),
        }
        assert_eq!(journal_files(&test_dir), 0, "a restored entry is gone");
    }

    #[test]
    fn a_write_that_lands_after_the_save_does_not_bring_the_entry_back() {
        let test_dir = TestDirectory::new(1);
        let mut workspace = journal_workspace(&test_dir);
        pick_tag(&mut workspace);
        // The tick starts a write...
        let (id, entry) = workspace.journal_next_write().expect("a write is due");
        workspace.journal_in_flight = Some(id);
        let result = frename_core::recovery::write(&entry).map_err(|e| e.to_string());
        // ...the clip is left and saved before the result is delivered...
        let (saved_id, snapshot) = workspace.file_workspace().get_snapshot().expect("open");
        let _ = workspace.update(Message::FileUpdated {
            id: saved_id,
            snapshot,
        });
        // ...then the write's result arrives: the entry it wrote must go.
        workspace.journal_written(id, Some((entry, result)));
        assert_eq!(
            journal_files(&test_dir),
            0,
            "saved edits leave no entry behind"
        );
    }

    #[test]
    fn a_write_that_lands_after_another_clip_opened_keeps_the_entry_of_the_left_one() {
        let test_dir = TestDirectory::new(2);
        let mut workspace = journal_workspace(&test_dir);
        pick_tag(&mut workspace);
        let (id, entry) = workspace.journal_next_write().expect("a write is due");
        workspace.journal_in_flight = Some(id);
        let result = frename_core::recovery::write(&entry).map_err(|e| e.to_string());
        // The user opens the next clip; the left one's save waits for its video to unload.
        let _ = workspace.update(Message::Folder(folder::Message::NextFile));
        flush_file_opened(&mut workspace);
        workspace.journal_written(id, Some((entry, result)));
        assert_eq!(
            journal_files(&test_dir),
            1,
            "unsaved edits keep their entry"
        );
    }

    #[test]
    fn journaling_goes_on_after_the_open_clip_is_renamed_in_place() {
        let test_dir = TestDirectory::new(1);
        let mut workspace = journal_workspace(&test_dir);
        // The clip is renamed on disk and in the directory; the open file keeps its old path
        // until it is opened again.
        let old = test_dir.target_file();
        let new = test_dir.file_path("renamed.mp4");
        std::fs::rename(&old, &new).expect("rename");
        let id = file_id_at(&workspace, 0);
        let snapshot = frename_core::FileTagger::parse(&new, &frename_core::FolderInfo::default());
        workspace
            .directory
            .as_mut()
            .expect("directory")
            .rename_file(id, &new, &snapshot);
        pick_tag(&mut workspace);
        tick(&mut workspace);
        assert_eq!(
            journal_files(&test_dir),
            1,
            "the edits are journaled at the new path"
        );
    }

    #[test]
    fn only_one_journal_write_runs_at_a_time() {
        let test_dir = TestDirectory::new(1);
        let mut workspace = journal_workspace(&test_dir);
        pick_tag(&mut workspace);
        let _first = workspace.journal_tick();
        assert!(workspace.journal_in_flight.is_some());
        let second = workspace.journal_tick();
        assert_eq!(second.units(), 0, "no second write while one runs");
    }

    #[test]
    fn the_start_up_messages_come_as_one_long_note() {
        let test_dir = TestDirectory::new(1);
        let mut workspace = journal_workspace(&test_dir);
        workspace.add_startup_note("Restored one.".to_string());
        workspace.add_startup_note("Kept two.".to_string());
        let task = workspace.show_startup_notes();
        assert_eq!(task.units(), 1, "one note, not one per message");
        assert!(workspace.startup_notes.is_empty());
    }

    #[test]
    fn a_normal_close_leaves_no_journal_behind() {
        let test_dir = TestDirectory::new(1);
        let mut workspace = journal_workspace(&test_dir);
        pick_tag(&mut workspace);
        tick(&mut workspace);
        assert_eq!(journal_files(&test_dir), 1);
        // The window closes: the open clip's edits are saved once its video has unloaded.
        let _ = workspace.flush_open_file();
        let _ = workspace.on_media_unloaded();
        assert_eq!(journal_files(&test_dir), 0);
    }

    /// #310: the folder's notes for the AI come from its `.frename` when it opens, typing writes
    /// them back, and the next folder starts with its own.
    #[test]
    fn the_notes_for_the_ai_follow_the_folder_and_typing_saves_them() {
        use crate::features::batch::describe_ai::Message as AiMessage;
        use iced::widget::text_editor::{Action, Edit};
        let test_dir = TestDirectory::new(1);
        assert!(FolderTagStore::set_ai_notes(
            test_dir.path(),
            "The man is Eugene."
        ));
        let mut workspace = test_workspace();
        let _ = workspace.update(Message::FolderLoaded {
            directory: test_dir.directory(),
            target_file: Some(test_dir.target_file()),
        });
        flush_file_opened(&mut workspace);
        assert_eq!(workspace.ai_notes(), "The man is Eugene.");

        // Typing changes the notes at once; the file is written when the delayed message comes.
        let _ = workspace.update(Message::Batch(batch::Message::Action(
            batch::ActionMessage::DescribeAi(AiMessage::NotesAction(Action::Edit(Edit::Paste(
                std::sync::Arc::new("Mark the moon.\n".to_string()),
            )))),
        )));
        assert_eq!(workspace.ai_notes(), "Mark the moon.\nThe man is Eugene.");
        assert_eq!(
            FolderTagStore::get_ai_notes(test_dir.path()),
            "The man is Eugene."
        );
        let _ = workspace.update(Message::SaveAiNotes(1));
        assert_eq!(
            FolderTagStore::get_ai_notes(test_dir.path()),
            "Mark the moon.\nThe man is Eugene."
        );

        // Two quick edits write once, when the last one's wait is over; a folder change writes
        // what is waiting at once.
        let edit = |text: &str| {
            Message::Batch(batch::Message::Action(batch::ActionMessage::DescribeAi(
                AiMessage::NotesAction(Action::Edit(Edit::Paste(std::sync::Arc::new(
                    text.to_string(),
                )))),
            )))
        };
        let _ = workspace.update(edit("a"));
        let _ = workspace.update(edit("b"));
        let _ = workspace.update(Message::SaveAiNotes(2));
        assert_eq!(
            FolderTagStore::get_ai_notes(test_dir.path()),
            "Mark the moon.\nThe man is Eugene.",
            "the wait of the first edit is out of date"
        );
        let _ = workspace.update(Message::SaveAiNotes(3));
        let written = FolderTagStore::get_ai_notes(test_dir.path());
        assert_eq!(written, "Mark the moon.\nabThe man is Eugene.");
        let _ = workspace.update(edit("c"));

        // Another folder has its own notes (none here).
        let other = TestDirectory::new(1);
        let _ = workspace.update(Message::FolderLoaded {
            directory: other.directory(),
            target_file: Some(other.target_file()),
        });
        flush_file_opened(&mut workspace);
        assert_eq!(workspace.ai_notes(), "");
        assert_eq!(
            FolderTagStore::get_ai_notes(test_dir.path()),
            "Mark the moon.\nabcThe man is Eugene.",
            "written when the folder was left"
        );
    }

    /// #817: notes for the AI that the folder's tag file does not take are told, both when typing
    /// pauses and when the folder is left before that.
    #[test]
    fn notes_for_the_ai_that_are_not_saved_say_so() {
        use crate::features::batch::describe_ai::Message as AiMessage;
        use iced::widget::text_editor::{Action, Edit};
        let units = |block: bool| {
            let test_dir = TestDirectory::new(1);
            let mut workspace = test_workspace();
            let load = |dir: &TestDirectory| Message::FolderLoaded {
                directory: dir.directory(),
                target_file: Some(dir.target_file()),
            };
            let _ = workspace.update(load(&test_dir));
            flush_file_opened(&mut workspace);
            if block {
                let tag_file = test_dir.path().join(".frename");
                let _ = std::fs::remove_file(&tag_file);
                std::fs::create_dir(&tag_file).expect("a folder in the way");
            }
            let type_a_letter = || {
                Message::Batch(batch::Message::Action(batch::ActionMessage::DescribeAi(
                    AiMessage::NotesAction(Action::Edit(Edit::Insert('g'))),
                )))
            };
            let _ = workspace.update(type_a_letter());
            let paused = workspace.update(Message::SaveAiNotes(1)).units();
            let _ = workspace.update(type_a_letter());
            let other = TestDirectory::new(1);
            let left = workspace.update(load(&other)).units();
            (paused, left)
        };
        let (paused, left) = units(false);
        assert_eq!(units(true), (paused + 1, left + 1));
    }

    #[test]
    fn escape_closes_an_open_marker_row_first() {
        use crate::features::markers::Message as M;
        let test_dir = TestDirectory::new(1);
        let mut workspace = marker_workspace(&test_dir, 1);
        send_marker(&mut workspace, M::Add, 1_000);
        let guid = workspace.file_workspace().markers().unwrap()[0]
            .guid
            .clone()
            .unwrap();
        send_marker(&mut workspace, M::Open(guid), 1_000);
        assert!(workspace.markers().is_editing());
        let _ = workspace.update(Message::EscapePressed);
        assert!(!workspace.markers().is_editing());
    }

    #[test]
    fn shift_f2_deletes_the_marker_under_the_playhead_and_undo_brings_it_back() {
        use crate::features::markers::Message as M;
        let test_dir = TestDirectory::new(1);
        let mut workspace = marker_workspace(&test_dir, 1);
        send_marker(&mut workspace, M::Add, 1_000);
        send_marker(&mut workspace, M::DeleteAtPlayhead, 3_000);
        assert_eq!(marker_names(&workspace).len(), 1, "too far away");
        send_marker(&mut workspace, M::DeleteAtPlayhead, 1_400);
        assert!(marker_names(&workspace).is_empty());
        let _ = workspace.update(Message::Undo);
        assert_eq!(marker_names(&workspace), [(1_000, String::new())]);
    }

    /// A drag out of the window waits for the open file's edits to be on disk: a toggled tag is
    /// not, until the file is saved.
    #[test]
    fn the_open_file_is_unsaved_for_a_drag_until_its_edits_are_on_disk() {
        let test_dir = TestDirectory::new(2);
        let mut workspace = test_workspace();
        let _ = workspace.update(Message::FolderLoaded {
            directory: test_dir.directory(),
            target_file: Some(test_dir.target_file()),
        });
        flush_file_opened(&mut workspace);
        let id = file_id_at(&workspace, 0);
        assert!(!workspace.open_file_unsaved(id), "just opened");

        let tag_list = workspace.file_workspace().tag_list();
        let tag_id = tag_list
            .filtered_display_tag_ids()
            .iter()
            .find(|t| tag_list.get_tag(**t).is_some_and(|t| t.tag() == "pick"))
            .copied()
            .expect("pick is a built-in tag");
        let _ = workspace.update(Message::TagPanel(tag_panel::Message::ToggleTag(tag_id)));
        assert!(workspace.open_file_unsaved(id), "tag toggled");

        let (_, snapshot) = workspace
            .file_workspace()
            .get_snapshot()
            .expect("a file is open");
        let _ = workspace.update(Message::FileUpdated { id, snapshot });
        assert!(!workspace.open_file_unsaved(id), "saved");
    }

    /// #655: a name that only changes the spacing after the tags and is not on disk yet (a typed
    /// rename that did not take) makes the open file unsaved for a drag too.
    #[test]
    fn a_spelling_not_on_disk_makes_the_open_file_unsaved_for_a_drag() {
        let test_dir = TestDirectory::new(1);
        let mut workspace = marker_workspace(&test_dir, 1);
        let id = file_id_at(&workspace, 0);
        // On disk as `Food. Goat. file_0.mp4`.
        let _ = workspace.update(Message::Folder(folder::Message::StartRename(0)));
        let _ = workspace.update(Message::Folder(folder::Message::RenameInput(
            "Food. Goat. file_0.mp4".to_string(),
        )));
        let _ = workspace.update(Message::Folder(folder::Message::SubmitRename));
        flush_file_opened(&mut workspace);
        let _ = workspace.update(Message::MediaViewer(
            crate::features::media_viewer::Message::Unloaded,
        ));
        let (_, snapshot) = workspace.file_workspace().get_snapshot().expect("open");
        let _ = workspace.update(Message::FileUpdated { id, snapshot });
        assert!(!workspace.open_file_unsaved(id), "saved as typed");
        // The editor wants `Food.Goat.file_0.mp4`, which the disk does not have yet.
        let (_, mut wanted) = workspace.file_workspace().get_snapshot().expect("open");
        wanted.set_initial_file_name("Food.Goat.file_0.mp4");
        workspace
            .file_workspace
            .reinitialize_tags_from_snapshot(wanted);
        assert!(workspace.open_file_unsaved(id), "a spelling not on disk");
    }

    /// A folder with the open file's tags changed (not saved yet), for the drag-out tests.
    fn workspace_with_unsaved_tag(test_dir: &TestDirectory) -> FolderWorkspace {
        let mut workspace = test_workspace();
        let _ = workspace.update(Message::FolderLoaded {
            directory: test_dir.directory(),
            target_file: Some(test_dir.target_file()),
        });
        flush_file_opened(&mut workspace);
        let tag_list = workspace.file_workspace().tag_list();
        let tag_id = tag_list
            .filtered_display_tag_ids()
            .iter()
            .find(|t| tag_list.get_tag(**t).is_some_and(|t| t.tag() == "pick"))
            .copied()
            .expect("pick is a built-in tag");
        let _ = workspace.update(Message::TagPanel(tag_panel::Message::ToggleTag(tag_id)));
        workspace
    }

    fn drag_move(workspace: &mut FolderWorkspace, x: f32) {
        let _ = workspace.update(Message::DragOut(crate::features::drag_out::Message::Moved(
            iced::Point::new(x, 0.0),
        )));
    }

    /// The save a drag asks for counts once it ran, not when it was asked for: a move while its
    /// message is still queued (or its video unloads) waits instead of refusing the drag, and
    /// the drag starts once the file is on disk.
    #[test]
    fn a_drag_waits_for_the_save_it_asked_for_then_starts() {
        let test_dir = TestDirectory::new(2);
        let mut workspace = workspace_with_unsaved_tag(&test_dir);
        let _ = workspace.update(Message::Folder(folder::Message::SelectFile(0)));
        drag_move(&mut workspace, 0.0);
        drag_move(&mut workspace, 10.0);
        assert_eq!(
            workspace.drag_out.save_of(file_id_at(&workspace, 0)),
            Some(crate::features::drag_out::Save::Pending),
            "a save is asked for"
        );
        // No task delivered yet: the save has not run.
        drag_move(&mut workspace, 11.0);
        assert!(workspace.drag_out.is_pressed(), "waits, not refused");

        // The save runs: the same-file refresh unloads the video, then saves.
        flush_file_opened(&mut workspace);
        drag_move(&mut workspace, 12.0);
        assert!(workspace.drag_out.is_pressed(), "waits for the unload");
        let _ = workspace.update(Message::MediaViewer(
            crate::features::media_viewer::Message::Unloaded,
        ));
        drag_move(&mut workspace, 13.0);
        assert!(
            workspace.drag_out.is_dragging(),
            "saved, so the drag starts"
        );
    }

    /// When the save the drag asked for ran and the file still is not on disk as edited (here:
    /// its markers could not be written), the drag is refused and nothing stays armed.
    /// Batch mode: pressing checked row B opens B and saves A, which is checked too. A's save
    /// failing (here its markers could not be written) refuses the drag of both, instead of
    /// dragging A under its old name.
    #[test]
    fn a_batch_drag_is_refused_when_the_file_the_press_left_failed_to_save() {
        let test_dir = TestDirectory::new(2);
        let mut workspace = workspace_with_unsaved_tag(&test_dir);
        let (a, b) = (file_id_at(&workspace, 0), file_id_at(&workspace, 1));
        let _ = workspace.update(Message::Folder(folder::Message::SetBatchMode(true)));
        let _ = workspace.update(Message::Batch(batch::Message::CheckAll(vec![a])));
        let _ = workspace.update(Message::Batch(batch::Message::Toggle(b)));
        assert!(workspace.batch().is_checked(a) && workspace.batch().is_checked(b));
        workspace.unsaved_markers.insert(a, Vec::new());
        let _ = workspace.update(Message::Folder(folder::Message::SelectFile(1)));
        flush_file_opened(&mut workspace);
        let _ = workspace.update(Message::MediaViewer(
            crate::features::media_viewer::Message::Unloaded,
        ));
        drag_move(&mut workspace, 0.0);
        drag_move(&mut workspace, 10.0);
        assert!(
            !workspace.drag_out.is_dragging(),
            "A did not save: no drag of it under its old name"
        );
    }

    #[test]
    fn a_drag_is_refused_when_its_save_failed() {
        let test_dir = TestDirectory::new(2);
        let mut workspace = workspace_with_unsaved_tag(&test_dir);
        let id = file_id_at(&workspace, 0);
        let _ = workspace.update(Message::Folder(folder::Message::SelectFile(0)));
        workspace.unsaved_markers.insert(id, Vec::new());
        drag_move(&mut workspace, 0.0);
        drag_move(&mut workspace, 10.0);
        flush_file_opened(&mut workspace);
        let _ = workspace.update(Message::MediaViewer(
            crate::features::media_viewer::Message::Unloaded,
        ));
        drag_move(&mut workspace, 11.0);
        assert!(
            !workspace.drag_out.is_pressed() && !workspace.drag_out.is_dragging(),
            "refused: idle again"
        );
    }

    /// A drag waiting for a save that left markers kept in the video's comment unsaved is refused
    /// like one whose save failed.
    #[test]
    fn a_drag_is_refused_when_markers_in_the_videos_comment_were_not_written() {
        use crate::features::markers::Message as M;
        let test_dir = TestDirectory::new(2);
        let _storage = video_comment_storage();
        let mut workspace = marker_workspace(&test_dir, 2);
        pick_tag(&mut workspace);
        let (_, wanted) = workspace.file_workspace().get_snapshot().expect("open");
        std::fs::write(test_dir.file_path(&wanted.file_name()), "taken").expect("blocker");
        send_marker(&mut workspace, M::Add, 65_000);
        drag_move(&mut workspace, 0.0);
        drag_move(&mut workspace, 10.0);
        flush_file_opened(&mut workspace);
        let _ = workspace.update(Message::MediaViewer(
            crate::features::media_viewer::Message::Unloaded,
        ));
        drag_move(&mut workspace, 11.0);
        assert!(
            !workspace.drag_out.is_pressed() && !workspace.drag_out.is_dragging(),
            "refused: idle again"
        );
    }

    /// The press on another row saves the open file, and that save counts as pending from the
    /// press, so a drag asked for before it ran waits instead of using stale metadata.
    #[test]
    fn the_press_on_another_row_records_its_own_save_as_pending() {
        let test_dir = TestDirectory::new(2);
        let mut workspace = workspace_with_unsaved_tag(&test_dir);
        let (a, b) = (file_id_at(&workspace, 0), file_id_at(&workspace, 1));
        // Batch mode with both checked: the file the press leaves is dragged too.
        let _ = workspace.update(Message::Folder(folder::Message::SetBatchMode(true)));
        let _ = workspace.update(Message::Batch(batch::Message::CheckAll(vec![a])));
        let _ = workspace.update(Message::Batch(batch::Message::Toggle(b)));
        let _ = workspace.update(Message::Folder(folder::Message::SelectFile(1)));
        assert_eq!(
            workspace.drag_out.save_of(a),
            Some(crate::features::drag_out::Save::Pending)
        );
        assert_eq!(workspace.drag_out.save_of(b), None);
        // A fast drag before the save ran waits.
        drag_move(&mut workspace, 0.0);
        drag_move(&mut workspace, 10.0);
        assert!(workspace.drag_out.is_pressed() && !workspace.drag_out.is_dragging());
    }

    /// Saving a tag with a dot through the workspace (in-memory backend, which returns the
    /// snapshot as stored) is not a failed save for the drag.
    #[test]
    fn a_dotted_tag_saved_through_the_workspace_does_not_fail_the_drag() {
        let test_dir = TestDirectory::new(2);
        let mut workspace = workspace_with_unsaved_tag(&test_dir);
        let id = file_id_at(&workspace, 0);
        let _ = workspace.update(Message::Folder(folder::Message::SelectFile(0)));
        let snapshot = FileSnapshot::new(vec!["v1.2".to_string()], "file_0", ".mp4", "file_0.mp4");
        let _ = workspace.update(Message::FileUpdated { id, snapshot });
        assert_eq!(
            workspace.drag_out.save_of(id),
            Some(crate::features::drag_out::Save::Worked)
        );
    }

    /// A press on the open row saves nothing, so nothing is pending and the drag does not wait.
    #[test]
    fn pressing_the_open_row_leaves_no_save_pending_and_the_drag_starts() {
        let test_dir = TestDirectory::new(2);
        let mut workspace = test_workspace();
        let _ = workspace.update(Message::FolderLoaded {
            directory: test_dir.directory(),
            target_file: Some(test_dir.target_file()),
        });
        flush_file_opened(&mut workspace);
        let open = file_id_at(&workspace, 0);
        let _ = workspace.update(Message::Folder(folder::Message::SelectFile(0)));
        assert_eq!(workspace.drag_out.save_of(open), None);
        drag_move(&mut workspace, 0.0);
        drag_move(&mut workspace, 10.0);
        assert!(workspace.drag_out.is_dragging(), "not waiting for a save");
    }

    /// The paths a drag carries are absolute even when the folder was opened by a relative path.
    #[test]
    fn the_dragged_paths_are_absolute() {
        let store = LoggingAppStateStore::new(fresh_app_db());
        let relative = PathBuf::from("rel-folder").join("clip.mp4");
        let file = File::from_path(relative, SystemTime::UNIX_EPOCH);
        let id = file.id();
        let directory = Directory::with_files(Path::new("rel-folder"), vec![file], store);
        let paths = FolderWorkspace::drag_paths(&directory, &[id]);
        assert_eq!(paths.len(), 1);
        assert!(paths.iter().all(|p| p.is_absolute()), "{paths:?}");
    }

    /// A double-click opens the rename editor: the held button then selects its text, it does
    /// not drag the file.
    #[test]
    fn opening_the_rename_editor_disarms_the_drag() {
        let test_dir = TestDirectory::new(2);
        let mut workspace = workspace_with_unsaved_tag(&test_dir);
        let _ = workspace.update(Message::Folder(folder::Message::SelectFile(0)));
        assert!(workspace.drag_out.is_pressed());
        let _ = workspace.update(Message::Folder(folder::Message::StartRename(0)));
        assert!(!workspace.drag_out.is_pressed());
        // A second press of the double-click arms again; its moves still do not drag.
        let _ = workspace.update(Message::Folder(folder::Message::SelectFile(0)));
        drag_move(&mut workspace, 0.0);
        drag_move(&mut workspace, 10.0);
        assert!(!workspace.drag_out.is_pressed() && !workspace.drag_out.is_dragging());
    }

    #[test]
    fn a_renamed_open_file_keeps_the_markers_edited_after_the_rename() {
        use crate::features::markers::Message as M;
        let test_dir = TestDirectory::new(1);
        let mut workspace = marker_workspace(&test_dir, 1);
        send_marker(&mut workspace, M::Add, 1_000);
        let (id, mut snapshot) = workspace.file_workspace().get_snapshot().expect("open");
        snapshot.set_tags(["Goat"]);
        let _ = workspace.update(Message::FileUpdated { id, snapshot });

        let guid = workspace.file_workspace().markers().unwrap()[0]
            .guid
            .clone()
            .unwrap();
        send_marker(&mut workspace, M::Open(guid), 1_000);
        send_marker(&mut workspace, type_name("after"), 1_000);
        // The refresh opens the same file under its new name: nothing is read from disk again.
        flush_file_opened(&mut workspace);
        assert!(workspace
            .current_file()
            .is_some_and(|f| f.file_path().ends_with("Goat.file_0.mp4")));
        assert_eq!(marker_names(&workspace), [(1_000, "after".to_string())]);
    }

    #[test]
    fn opening_a_path_that_does_not_exist_keeps_the_open_file() {
        let test_dir = TestDirectory::new(1);
        let mut workspace = marker_workspace(&test_dir, 1);
        let _ = workspace.update(Message::OpenPath(test_dir.file_path("gone.mp4")));
        assert!(workspace.file_workspace().file().is_some());
        assert!(!workspace.is_loading());
    }

    // --- A late folder scan (#481) ---

    /// Issue #481: folder A is still loading when folder B is opened. B's scan ends first and
    /// B shows; A's scan, ending later, must not replace it, nor become the folder to open at
    /// the next start.
    #[test]
    fn a_scan_that_finishes_after_a_newer_one_does_not_replace_its_folder() {
        // No clip open: both scans start at once (with one open, the first waits for the video
        // to unload, and the second, asked for while the first runs, starts at once).
        // One database for both folders and the app, as in the app: the session the next start
        // opens is read from it.
        let db = fresh_app_db();
        let slow_a = TestDirectory::with_store(2, db.clone(), unique_test_folder(), None);
        let fast_b = TestDirectory::with_store(3, db.clone(), unique_test_folder(), None);
        let mut workspace = FolderWorkspace::with_app_db(db.clone());
        for folder in [slow_a.path(), fast_b.path()] {
            let _ = workspace.update(Message::ScanFolder(frename_core::FolderAndFile::new(
                folder,
                None::<PathBuf>,
            )));
        }
        let _ = workspace.update(Message::FolderLoaded {
            directory: fast_b.directory(),
            target_file: None,
        });
        assert_eq!(workspace.directory().unwrap().path(), fast_b.path());

        let _ = workspace.update(Message::FolderLoaded {
            directory: slow_a.directory(),
            target_file: None,
        });
        assert_eq!(
            workspace.directory().unwrap().path(),
            fast_b.path(),
            "the folder opened last stays open"
        );
        let last = LoggingAppStateStore::new(db).get_last_session();
        assert_eq!(
            last.as_ref().map(|s| s.folder()),
            Some(fast_b.path()),
            "and is the one the next start opens"
        );
    }

    /// The same folder asked for twice (a reload) is still shown when its scan ends.
    #[test]
    fn a_scan_of_the_folder_asked_for_is_shown() {
        let first = TestDirectory::new(1);
        let mut workspace = test_workspace();
        for _ in 0..2 {
            let _ = workspace.update(Message::ScanFolder(frename_core::FolderAndFile::new(
                first.path(),
                None::<PathBuf>,
            )));
        }
        let _ = workspace.update(Message::FolderLoaded {
            directory: first.directory(),
            target_file: None,
        });
        assert_eq!(workspace.directory().unwrap().path(), first.path());
    }

    // --- Multi-select (Ctrl+click / Shift+click), issue #60 ---

    /// Opens a fresh folder of `file_count` files with `file_0` open, ready for `SelectFile`.
    fn open_folder(file_count: usize) -> (TestDirectory, FolderWorkspace) {
        let test_dir = TestDirectory::new(file_count);
        let mut workspace = test_workspace();
        let _ = workspace.update(Message::FolderLoaded {
            directory: test_dir.directory(),
            target_file: Some(test_dir.target_file()),
        });
        flush_file_opened(&mut workspace);
        (test_dir, workspace)
    }

    fn ctrl_click(workspace: &mut FolderWorkspace, index: usize) {
        let _ = workspace.update(Message::ModifiersChanged(Modifiers::COMMAND));
        let _ = workspace.update(Message::Folder(folder::Message::SelectFile(index)));
        flush_file_opened(workspace);
        let _ = workspace.update(Message::ModifiersChanged(Modifiers::empty()));
    }

    fn shift_click(workspace: &mut FolderWorkspace, index: usize) {
        let _ = workspace.update(Message::ModifiersChanged(Modifiers::SHIFT));
        let _ = workspace.update(Message::Folder(folder::Message::SelectFile(index)));
        flush_file_opened(workspace);
        let _ = workspace.update(Message::ModifiersChanged(Modifiers::empty()));
    }

    #[test]
    fn the_modifiers_held_are_tracked_from_modifiers_changed_and_cleared_on_unfocus() {
        let mut workspace = test_workspace();
        let _ = workspace.update(Message::ModifiersChanged(Modifiers::COMMAND));
        assert!(workspace.modifiers.command());
        let _ = workspace.update(Message::ModifiersChanged(Modifiers::empty()));
        assert!(!workspace.modifiers.command());
    }

    #[test]
    fn ctrl_click_starts_multi_select_with_the_open_file_and_the_clicked_one() {
        let (_test_dir, mut workspace) = open_folder(3);
        let (a, b) = (file_id_at(&workspace, 0), file_id_at(&workspace, 2));
        ctrl_click(&mut workspace, 2);
        assert!(
            workspace.batch().is_active(),
            "ctrl+click starts multi-select"
        );
        assert!(workspace.batch().is_checked(a) && workspace.batch().is_checked(b));
        assert_eq!(workspace.batch().checked_count(), 2);
        assert!(
            workspace.current_file().is_some_and(|f| f.id() == b),
            "the clicked file becomes the open one"
        );
    }

    #[test]
    fn ctrl_click_on_the_open_file_itself_starts_multi_select_with_just_it() {
        let (_test_dir, mut workspace) = open_folder(3);
        let a = file_id_at(&workspace, 0);
        ctrl_click(&mut workspace, 0);
        assert!(workspace.batch().is_active());
        assert_eq!(workspace.batch().checked_count(), 1);
        assert!(workspace.batch().is_checked(a));
    }

    #[test]
    fn a_further_ctrl_click_toggles_a_single_file_in_and_then_out() {
        let (_test_dir, mut workspace) = open_folder(3);
        let c = file_id_at(&workspace, 2);
        ctrl_click(&mut workspace, 1);
        ctrl_click(&mut workspace, 2);
        assert!(workspace.batch().is_checked(c), "toggled in");
        assert_eq!(workspace.batch().checked_count(), 3);
        ctrl_click(&mut workspace, 2);
        assert!(!workspace.batch().is_checked(c), "toggled back out");
        assert_eq!(workspace.batch().checked_count(), 2);
    }

    #[test]
    fn shift_click_checks_every_file_from_the_anchor_to_the_clicked_one_inclusive() {
        let (_test_dir, mut workspace) = open_folder(5);
        let ids: Vec<FileId> = (0..5).map(|i| file_id_at(&workspace, i)).collect();
        ctrl_click(&mut workspace, 3); // anchor = file_3, checked = {file_0, file_3}
        shift_click(&mut workspace, 1); // range [1, 3]
        assert_eq!(workspace.batch().checked_count(), 3);
        for (i, id) in ids.iter().enumerate().take(4).skip(1) {
            assert!(workspace.batch().is_checked(*id), "file {i} in range");
        }
        assert!(
            !workspace.batch().is_checked(ids[0]),
            "outside the range now"
        );
        assert!(
            !workspace.batch().is_checked(ids[4]),
            "outside the range now"
        );
    }

    #[test]
    fn repeated_shift_clicks_range_from_the_same_anchor() {
        let (_test_dir, mut workspace) = open_folder(5);
        let ids: Vec<FileId> = (0..5).map(|i| file_id_at(&workspace, i)).collect();
        ctrl_click(&mut workspace, 3); // anchor = file_3
        shift_click(&mut workspace, 1); // checked = {1, 2, 3}
        shift_click(&mut workspace, 4); // anchor is still file_3: checked = {3, 4}
        assert_eq!(workspace.batch().checked_count(), 2);
        assert!(workspace.batch().is_checked(ids[3]) && workspace.batch().is_checked(ids[4]));
        assert!(!workspace.batch().is_checked(ids[1]) && !workspace.batch().is_checked(ids[2]));
    }

    #[test]
    fn ctrl_click_after_shift_click_moves_the_anchor() {
        let (_test_dir, mut workspace) = open_folder(5);
        let ids: Vec<FileId> = (0..5).map(|i| file_id_at(&workspace, i)).collect();
        ctrl_click(&mut workspace, 3); // anchor = file_3
        shift_click(&mut workspace, 1); // checked = {1, 2, 3}, anchor unchanged
        ctrl_click(&mut workspace, 0); // toggles file_0 in; anchor moves to file_0
        assert_eq!(workspace.select_anchor, Some(ids[0]));
        shift_click(&mut workspace, 2); // ranges from the new anchor: [0, 2]
        assert_eq!(workspace.batch().checked_count(), 3);
        for id in ids.iter().take(3) {
            assert!(workspace.batch().is_checked(*id));
        }
    }

    #[test]
    fn a_shift_click_with_an_anchor_no_longer_listed_checks_only_the_clicked_file() {
        let (_test_dir, mut workspace) = open_folder(3);
        // An anchor from a file that has since left the list under a filter (or, as here,
        // simply does not exist any more) cannot define a range: fall back to just the click.
        workspace.select_anchor = Some(FileId::new());
        let clicked = file_id_at(&workspace, 2);
        shift_click(&mut workspace, 2);
        assert_eq!(workspace.batch().checked_count(), 1);
        assert!(workspace.batch().is_checked(clicked));
    }

    #[test]
    fn a_plain_click_during_multi_select_only_changes_the_open_file() {
        let (_test_dir, mut workspace) = open_folder(3);
        let (a, b) = (file_id_at(&workspace, 0), file_id_at(&workspace, 1));
        ctrl_click(&mut workspace, 1); // checked = {a, b}, multi-select active
        let _ = workspace.update(Message::Folder(folder::Message::SelectFile(0)));
        flush_file_opened(&mut workspace);
        assert!(
            workspace.batch().is_active(),
            "a plain click does not leave multi-select"
        );
        assert!(
            workspace.batch().is_checked(a) && workspace.batch().is_checked(b),
            "checks are unaffected, as clicking any row already did before this feature"
        );
        assert!(workspace.current_file().is_some_and(|f| f.id() == a));
    }

    #[test]
    fn escape_leaves_multi_select_and_clears_the_anchor() {
        let (_test_dir, mut workspace) = open_folder(3);
        ctrl_click(&mut workspace, 1);
        assert!(workspace.batch().is_active());
        let _ = workspace.update(Message::EscapePressed);
        assert!(!workspace.batch().is_active());
        assert_eq!(workspace.select_anchor, None);
    }

    #[test]
    fn turning_batch_mode_off_clears_the_anchor() {
        let (_test_dir, mut workspace) = open_folder(3);
        ctrl_click(&mut workspace, 1);
        let _ = workspace.update(Message::Folder(folder::Message::SetBatchMode(false)));
        assert_eq!(workspace.select_anchor, None);
    }

    /// Esc closes the panel of a running job (#249), and the anchor goes like it does out of a
    /// job.
    #[test]
    fn escape_during_a_running_batch_job_closes_the_panel_and_the_job_goes_on() {
        let (_test_dir, mut workspace) = open_folder(3);
        ctrl_click(&mut workspace, 1);
        ctrl_click(&mut workspace, 2);
        let _ = workspace.update(Message::Batch(batch::Message::Run));
        assert!(
            workspace.is_batch_running(),
            "the job must actually be running"
        );
        let _ = workspace.update(Message::EscapePressed);
        assert!(!workspace.batch().is_active());
        assert!(workspace.is_batch_running());
        assert_eq!(workspace.select_anchor, None);
    }

    /// Ctrl/Shift+click must index the *filtered* list (as the issue's own "in the list's
    /// current order (with the current filter/search applied)" says), not the unfiltered one.
    #[test]
    fn multi_select_indexes_the_filtered_list_not_the_unfiltered_one() {
        let (_test_dir, mut workspace) = open_folder(5);
        let ids: Vec<FileId> = (0..5).map(|i| file_id_at(&workspace, i)).collect();
        let _ = workspace.update(Message::Folder(folder::Message::SetUntaggedOnly(true)));
        // Tags file_2, dropping it out of the untagged-only list: filtered order becomes
        // [file_0, file_1, file_3, file_4] (file_2 is not the selected file, so it is hidden).
        let snapshot =
            FileSnapshot::new(vec!["Comedy".to_string()], "file_2", ".mp4", "file_2.mp4");
        let _ = workspace.update(Message::FileUpdated {
            id: ids[2],
            snapshot,
        });
        assert_eq!(
            workspace
                .directory()
                .unwrap()
                .files_in_order()
                .map(|f| f.id())
                .collect::<Vec<_>>(),
            vec![ids[0], ids[1], ids[3], ids[4]],
            "file_2 must be filtered out"
        );

        ctrl_click(&mut workspace, 2); // filtered index 2 = file_3; anchor = file_3
        shift_click(&mut workspace, 3); // filtered index 3 = file_4: range [file_3, file_4]

        assert_eq!(workspace.batch().checked_count(), 2);
        assert!(workspace.batch().is_checked(ids[3]) && workspace.batch().is_checked(ids[4]));
        assert!(!workspace.batch().is_checked(ids[0]));
        assert!(
            !workspace.batch().is_checked(ids[2]),
            "file_2 was never a real position in the filtered range"
        );
    }

    /// The anchor is stored by `FileId`, not by the index it had when set — it must keep
    /// pointing at the right file once a filter that changed the list's shape is turned off.
    #[test]
    fn the_anchor_keeps_working_after_the_filter_that_hid_other_files_is_turned_off() {
        let (_test_dir, mut workspace) = open_folder(5);
        let ids: Vec<FileId> = (0..5).map(|i| file_id_at(&workspace, i)).collect();
        let _ = workspace.update(Message::Folder(folder::Message::SetUntaggedOnly(true)));
        let snapshot =
            FileSnapshot::new(vec!["Comedy".to_string()], "file_2", ".mp4", "file_2.mp4");
        let _ = workspace.update(Message::FileUpdated {
            id: ids[2],
            snapshot,
        });
        // Filtered order: [0, 1, 3, 4]; ctrl-click filtered index 2 = file_3, becoming the anchor.
        ctrl_click(&mut workspace, 2);
        assert_eq!(workspace.select_anchor, Some(ids[3]));

        let _ = workspace.update(Message::Folder(folder::Message::SetUntaggedOnly(false)));
        // Unfiltered order is [0,1,2,3,4] again; file_3 (the anchor) is now at index 3.
        shift_click(&mut workspace, 1); // range [1, 3] in the now-unfiltered order
        assert_eq!(workspace.batch().checked_count(), 3);
        for id in [ids[1], ids[2], ids[3]] {
            assert!(workspace.batch().is_checked(id));
        }
        assert!(!workspace.batch().is_checked(ids[0]) && !workspace.batch().is_checked(ids[4]));
    }

    /// A file menu action on the open file waits for its pending edits to be saved (here a
    /// tag, which renames it), and then sees the file's new name.
    #[test]
    fn a_file_action_saves_the_open_files_edits_first_and_sees_the_new_name() {
        use crate::features::file_menu::{system, FileAction};
        let test_dir = TestDirectory::new(2);
        let mut workspace = workspace_with_unsaved_tag(&test_dir);
        let id = file_id_at(&workspace, 0);
        let path_of = |workspace: &FolderWorkspace| {
            workspace
                .directory()
                .and_then(|d| d.file_by_id(id))
                .map(|f| f.file_path().to_path_buf())
                .expect("the file is listed")
        };

        let _ = workspace.update(Message::FileAction(FileAction::CopyName));
        assert_eq!(
            workspace.pending_file_action,
            Some((id, FileAction::CopyName)),
            "waits for the save it asked for"
        );
        assert_eq!(path_of(&workspace), test_dir.file_path("file_0.mp4"));

        // The save runs: the same-file refresh unloads the video, then saves.
        flush_file_opened(&mut workspace);
        assert!(workspace.pending_file_action.is_some(), "still unloading");
        let _ = workspace.update(Message::MediaViewer(
            crate::features::media_viewer::Message::Unloaded,
        ));
        assert_eq!(workspace.pending_file_action, None, "ran after the save");
        let name = system::clipboard_text(FileAction::CopyName, &path_of(&workspace));
        assert_eq!(name.as_deref(), Some("pick.file_0.mp4"));
    }

    /// A file with nothing to save (another file in the list, or the open one already saved)
    /// runs the action at once.
    #[test]
    fn a_file_action_on_a_file_with_nothing_to_save_does_not_wait() {
        use crate::features::file_menu::{self, FileAction};
        let (_test_dir, mut workspace) = open_folder(2);
        let _ = workspace.update(Message::FileAction(FileAction::ShowInFileManager));
        assert_eq!(workspace.pending_file_action, None);
        let other = file_id_at(&workspace, 1);
        let _ = workspace.update(Message::FileMenu(file_menu::Message::Choose(
            other,
            FileAction::CopyPath,
        )));
        assert_eq!(workspace.pending_file_action, None);
    }

    /// The waiting action runs on its own file's save only, and not when that save was refused
    /// (the notice of the refused save says why).
    #[test]
    fn a_waiting_file_action_runs_on_its_files_save_unless_it_was_refused() {
        use crate::features::file_menu::FileAction;
        let (_test_dir, mut workspace) = open_folder(2);
        let (open, other) = (file_id_at(&workspace, 0), file_id_at(&workspace, 1));
        workspace.pending_file_action = Some((open, FileAction::CopyPath));
        assert_eq!(workspace.file_action_after_save(other, false).units(), 0);
        assert!(
            workspace.pending_file_action.is_some(),
            "another file's save"
        );
        assert_eq!(workspace.file_action_after_save(open, false).units(), 1);
        assert_eq!(workspace.pending_file_action, None);

        workspace.pending_file_action = Some((open, FileAction::CopyPath));
        assert_eq!(workspace.file_action_after_save(open, true).units(), 0);
        assert_eq!(workspace.pending_file_action, None, "dropped");
    }

    /// Esc closes the file list's filter menu and does nothing else: the searches stay; the
    /// next Esc clears them (#592).
    #[test]
    fn escape_closes_the_filter_menu_first() {
        let (_test_dir, mut workspace) = open_folder(2);
        let _ = workspace.update(Message::Folder(folder::Message::SetNameFilter(
            "beach".to_string(),
        )));
        workspace.file_workspace.set_tag_filter("pi".to_string());
        let _ = workspace.update(Message::Folder(folder::Message::ToggleFilterMenu));
        let _ = workspace.update(Message::EscapePressed);
        assert!(!workspace.filter_menu_open(), "Esc closes the filter menu");
        let name_filter = workspace
            .directory()
            .map(|dir| dir.name_filter().to_string());
        assert_eq!(
            name_filter.as_deref(),
            Some("beach"),
            "the file search stays"
        );
        assert_eq!(workspace.file_workspace().tag_list().filter_query(), "pi");
        let _ = workspace.update(Message::EscapePressed);
        assert_eq!(workspace.file_workspace().tag_list().filter_query(), "");
    }

    /// A workspace with a clip whose video is drawn in a pane narrow enough to fold controls
    /// into More, More open, and the tag search holding "pi".
    fn workspace_with_more_open(test_dir: &TestDirectory) -> FolderWorkspace {
        let mut workspace = marker_workspace(test_dir, 1);
        workspace.left_width = 200.0;
        workspace.media_viewer_mut().pretend_video_shown();
        workspace.file_workspace.set_tag_filter("pi".to_string());
        let _ = workspace.update(Message::MediaViewer(media_viewer::Message::Video(
            media_viewer_video::Message::ToggleMore,
        )));
        assert!(workspace.media_viewer().more_shown(workspace.left_width()));
        workspace
    }

    /// Esc closes the video's More when it is on screen, and does nothing else (#592).
    #[test]
    fn escape_closes_more_first_when_it_is_on_screen() {
        let test_dir = TestDirectory::new(1);
        let mut workspace = workspace_with_more_open(&test_dir);
        let _ = workspace.update(Message::EscapePressed);
        assert!(!workspace.media_viewer().more_shown(workspace.left_width()));
        assert_eq!(workspace.file_workspace().tag_list().filter_query(), "pi");
    }

    /// In fullscreen the list and More are not on screen: the first Esc leaves fullscreen, and
    /// the menus stay as they were (#592).
    #[test]
    fn escape_in_fullscreen_passes_the_hidden_menus_by() {
        let test_dir = TestDirectory::new(1);
        let mut workspace = workspace_with_more_open(&test_dir);
        let _ = workspace.update(Message::Folder(folder::Message::ToggleFilterMenu));
        let _ = workspace.update(Message::ToggleMediaFullscreen);
        assert!(workspace.media_fullscreen);
        let _ = workspace.update(Message::EscapePressed);
        assert!(
            !workspace.media_fullscreen,
            "the first Esc leaves fullscreen"
        );
        assert!(
            workspace.filter_menu_open(),
            "the filter menu was not touched"
        );
        assert!(workspace.media_viewer().more_shown(workspace.left_width()));
    }

    /// A pane too wide to fold anything has no More on screen: Esc clears the search (#592).
    #[test]
    fn escape_passes_more_by_in_a_wide_pane() {
        let test_dir = TestDirectory::new(1);
        let mut workspace = workspace_with_more_open(&test_dir);
        workspace.left_width = 5000.0;
        let _ = workspace.update(Message::EscapePressed);
        assert_eq!(workspace.file_workspace().tag_list().filter_query(), "");
    }

    /// Without a video drawn (still loading, cannot play) there is no More on screen: Esc
    /// clears the search (#592).
    #[test]
    fn escape_passes_more_by_without_a_video() {
        let test_dir = TestDirectory::new(1);
        let mut workspace = marker_workspace(&test_dir, 1);
        workspace.left_width = 200.0;
        workspace.file_workspace.set_tag_filter("pi".to_string());
        let _ = workspace.update(Message::MediaViewer(media_viewer::Message::Video(
            media_viewer_video::Message::ToggleMore,
        )));
        let _ = workspace.update(Message::EscapePressed);
        assert_eq!(workspace.file_workspace().tag_list().filter_query(), "");
    }

    /// While a folder loads, its list and the filter menu with it are not on screen: Esc goes
    /// on (#592).
    #[test]
    fn escape_passes_the_filter_menu_by_while_a_folder_loads() {
        let (_test_dir, mut workspace) = open_folder(2);
        workspace.file_workspace.set_tag_filter("pi".to_string());
        let _ = workspace.update(Message::Folder(folder::Message::ToggleFilterMenu));
        workspace.loading = true;
        let _ = workspace.update(Message::EscapePressed);
        assert!(
            workspace.filter_menu_open(),
            "the hidden menu was not touched"
        );
        assert_eq!(workspace.file_workspace().tag_list().filter_query(), "");
    }

    /// Esc closes an open file menu and does nothing else.
    #[test]
    fn escape_closes_the_file_menu_first() {
        use crate::features::file_menu;
        let (_test_dir, mut workspace) = open_folder(2);
        let _ = workspace.update(Message::FileNamePanel(
            crate::features::file_name_panel::Message::OpenFileMenu,
        ));
        assert!(!workspace.file_menu().is_open(), "no right press: no menu");
        let _ = workspace.update(Message::FileMenu(file_menu::Message::RightPressed(
            iced::Point::new(10.0, 10.0),
        )));
        let _ = workspace.update(Message::Folder(folder::Message::OpenFileMenu(1)));
        // The row's message becomes the menu's own `Open` (a task in the app).
        let _ = workspace.update(Message::FileMenu(file_menu::Message::Open(file_id_at(
            &workspace, 1,
        ))));
        assert!(workspace.file_menu().is_open());
        workspace.file_workspace.set_tag_filter("pi".to_string());
        let _ = workspace.update(Message::EscapePressed);
        assert!(!workspace.file_menu().is_open());
        assert_eq!(
            workspace.file_workspace().tag_list().filter_query(),
            "pi",
            "the search is cleared by the next Esc, not this one"
        );
    }

    // --- Issue #139: every single-file edit is undoable ---

    fn open_file_name(workspace: &FolderWorkspace) -> String {
        workspace
            .file_workspace()
            .get_snapshot()
            .expect("a file is open")
            .1
            .file_name()
    }

    fn comment_of(workspace: &FolderWorkspace) -> (String, String) {
        (
            workspace.file_workspace().tag_list().comment().to_string(),
            workspace
                .file_workspace()
                .comment_content
                .text()
                .trim_end_matches('\n')
                .to_string(),
        )
    }

    /// Ctrl+Z while a name is being typed in the file list's rename field: iced's text field
    /// does not take the key (it types no character), so the app's Undo runs. With the move to
    /// the renamed clip on top of the history, it goes back to the clip before, which closes
    /// the rename field and drops the name being typed. As for the comment box and Shift+Space,
    /// the field must keep the key while it has it (the workspace may ask for its focus first).
    #[test]
    fn undo_while_typing_a_name_does_not_leave_the_clip_being_renamed() {
        let (_test_dir, mut workspace) = open_folder(2);
        // A double-click on the second row: it opens and its name is being edited.
        let _ = workspace.update(Message::Folder(folder::Message::StartRename(1)));
        flush_file_opened(&mut workspace);
        // The first clip's video lets go and its save lands: the move is the top step.
        let _ = workspace.update(Message::MediaViewer(
            crate::features::media_viewer::Message::Unloaded,
        ));
        assert!(workspace.inline_rename.is_some(), "renaming file_1");
        let _ = workspace.update(Message::Folder(folder::Message::RenameInput(
            "typed name.mp4".to_string(),
        )));

        for key in [Message::Undo, Message::Redo] {
            let task = workspace.update(key);
            assert_eq!(task.units(), 1, "the focus of the rename field is asked");
            flush_file_opened(&mut workspace);
        }

        assert_eq!(
            workspace.directory().and_then(|d| d.selected_index()),
            Some(1),
            "Ctrl+Z in the rename field must not move back to file_0"
        );
        assert_eq!(
            workspace.inline_rename.as_ref().map(|r| r.text.as_str()),
            Some("typed name.mp4"),
            "the name being typed must stay"
        );
    }

    /// The second step of Ctrl+Z with a rename open: the field did not have the key (the focus
    /// is elsewhere), so the step is undone as without a rename.
    #[test]
    fn undo_with_a_rename_open_elsewhere_undoes() {
        let (_test_dir, mut workspace) = open_folder(1);
        let first = workspace
            .file_workspace()
            .tag_list()
            .filtered_display_tag_ids()[0];
        let checked = |w: &FolderWorkspace| {
            w.file_workspace()
                .tag_list()
                .get_tag(first)
                .is_some_and(|t| t.is_checked())
        };
        let before = checked(&workspace);
        let _ = workspace.update(Message::TagPanel(tag_panel::Message::ToggleTag(first)));
        assert_eq!(checked(&workspace), !before);
        let _ = workspace.update(Message::Folder(folder::Message::StartRename(0)));
        assert!(workspace.inline_rename.is_some());

        let _ = workspace.update(Message::UndoUnlessTyping);
        assert_eq!(checked(&workspace), before, "undone");
        let _ = workspace.update(Message::RedoUnlessTyping);
        assert_eq!(checked(&workspace), !before, "redone");
    }

    /// Issue #499: Ctrl+Z / Ctrl+Y in the time field, as in the file-name field (#488): iced's
    /// text field leaves them alone, so the app's Undo ran and took back the clip's last turn
    /// while a time was being typed. With the field open, its focus is asked first; only when
    /// it does not have the keys is the step undone.
    #[test]
    fn undo_while_typing_a_time_asks_the_field_first() {
        let test_dir = TestDirectory::new(1);
        let mut workspace = marker_workspace(&test_dir, 1);
        let file = test_dir.target_file();
        let degrees = || {
            frename_core::FileTagger::video_rotation(&file)
                .expect("rotation")
                .degrees()
        };
        let _ = workspace.update(Message::RotateVideo(1));
        assert_eq!(degrees(), 90);
        let _ = workspace.update(Message::MediaViewer(
            crate::features::media_viewer::Message::Video(
                crate::features::media_viewer::video::Message::Controls(
                    crate::features::video_controls::Message::TimeEdited("1:0".to_string()),
                ),
            ),
        ));
        assert!(workspace.media_viewer.is_editing_time());

        for key in [Message::Undo, Message::Redo] {
            let task = workspace.update(key);
            assert_eq!(task.units(), 1, "the focus of the time field is asked");
        }
        assert_eq!(
            degrees(),
            90,
            "Ctrl+Z in the time field must not undo the turn"
        );
        assert!(
            workspace.media_viewer.is_editing_time(),
            "the typed time stays"
        );

        // The field does not have the keys: the turn is undone as without it.
        let _ = workspace.update(Message::UndoUnlessTyping);
        assert_eq!(degrees(), 0);
    }

    /// #621: the time field and batch mode's one-line fields keep `Ctrl+Alt+←/→`, `Alt+←/→` and
    /// `Home` as the comment box does: they are among the fields whose focus is asked.
    #[test]
    fn the_line_fields_keep_the_video_keys() {
        // Every one-line field Undo waits for, except the rename field, and the comment box.
        for field in LINE_FIELDS
            .iter()
            .filter(|field| **field != folder::FOLDER_RENAME_INPUT_ID)
        {
            assert!(WRITING_FIELDS.contains(field), "{field} keeps the keys");
        }
        assert!(WRITING_FIELDS.contains(&crate::features::file_workspace::view::COMMENT_EDITOR_ID));
        assert!(!WRITING_FIELDS.contains(&folder::FOLDER_RENAME_INPUT_ID));

        // The answer decides: a field with the focus keeps the key, none sends it on.
        assert!(matches!(
            keep_or_send(
                Some(batch::describe_ai::ONE_OFF_NOTES_ID),
                Message::RotateVideo(1)
            ),
            Message::Noop
        ));
        assert!(matches!(
            keep_or_send(None, Message::RotateVideo(1)),
            Message::RotateVideo(1)
        ));
    }

    /// Issue #499: in batch mode, Ctrl+Z in a one-line field ("notes for this run", the clips
    /// cap) undid the open clip's last turn while the text stayed as typed. Batch mode asks the
    /// focus of its fields first.
    #[test]
    fn undo_in_batch_mode_asks_the_line_fields_first() {
        let test_dir = TestDirectory::new(1);
        let mut workspace = marker_workspace(&test_dir, 1);
        let file = test_dir.target_file();
        let degrees = || {
            frename_core::FileTagger::video_rotation(&file)
                .expect("rotation")
                .degrees()
        };
        let _ = workspace.update(Message::RotateVideo(1));
        let _ = workspace.update(Message::Batch(batch::Message::SetActive(true)));
        assert!(workspace.batch.is_active());

        let task = workspace.update(Message::Undo);
        assert_eq!(task.units(), 1, "the focus of the batch fields is asked");
        assert_eq!(
            degrees(),
            90,
            "Ctrl+Z in a batch field must not undo the turn"
        );

        let _ = workspace.update(Message::UndoUnlessTyping);
        assert_eq!(degrees(), 0, "no field had the keys: the turn is undone");
    }

    #[test]
    fn an_inline_rename_undoes_and_redoes() {
        let (_test_dir, mut workspace) = open_folder(1);
        let _ = workspace.update(Message::Folder(folder::Message::StartRename(0)));
        let _ = workspace.update(Message::Folder(folder::Message::RenameInput(
            "renamed.mp4".to_string(),
        )));
        let _ = workspace.update(Message::Folder(folder::Message::SubmitRename));
        assert_eq!(open_file_name(&workspace), "renamed.mp4");

        let _ = workspace.update(Message::Undo);
        assert_eq!(open_file_name(&workspace), "file_0.mp4");
        let _ = workspace.update(Message::Redo);
        assert_eq!(open_file_name(&workspace), "renamed.mp4");
    }

    #[test]
    fn typing_in_the_comment_box_is_one_undo_step_per_focus_session() {
        use iced::widget::text_editor::{Action, Edit};
        let (_test_dir, mut workspace) = open_folder(1);
        for c in ['h', 'i'] {
            let _ = workspace.update(Message::CommentAction(Action::Edit(Edit::Insert(c))));
        }
        // Ctrl+Z belongs to the box while it has the keys.
        let _ = workspace.update(Message::Undo);
        assert_eq!(comment_of(&workspace).0, "hi");

        let _ = workspace.update(Message::CommentFocused(false));
        let _ = workspace.update(Message::Undo);
        assert_eq!(comment_of(&workspace), (String::new(), String::new()));
        let _ = workspace.update(Message::Redo);
        assert_eq!(comment_of(&workspace), ("hi".to_string(), "hi".to_string()));
    }

    /// Issue #479: `]` while the comment box has the keys types `]` and sets the Out point.
    /// Undoing the comment must not take the Out point with it: they are two steps.
    #[test]
    fn undoing_a_comment_keeps_an_out_point_set_while_typing() {
        use iced::widget::text_editor::{Action, Edit};
        let (_test_dir, mut workspace) = open_folder(1);
        // `]` reaches the box first; the Out point comes back later from the player.
        for c in ['a', ']'] {
            let _ = workspace.update(Message::CommentAction(Action::Edit(Edit::Insert(c))));
        }
        let _ = workspace.update(Message::MediaViewer(
            media_viewer::Message::SegmentEndMarked(4.0),
        ));
        let _ = workspace.update(Message::CommentAction(Action::Edit(Edit::Insert('b'))));
        let _ = workspace.update(Message::CommentFocused(false));
        let segment_end = |w: &FolderWorkspace| w.file_workspace().segment_end_secs();

        let _ = workspace.update(Message::Undo);
        assert_eq!(
            comment_of(&workspace).0,
            "a]",
            "the text typed after the Out point goes first"
        );
        assert_eq!(segment_end(&workspace), Some(4.0));
        let _ = workspace.update(Message::Undo);
        assert_eq!(segment_end(&workspace), None, "then the Out point");
        assert_eq!(comment_of(&workspace).0, "a]");
        let _ = workspace.update(Message::Undo);
        assert_eq!(
            comment_of(&workspace).0,
            "",
            "then the text typed before it"
        );

        for _ in 0..3 {
            let _ = workspace.update(Message::Redo);
        }
        assert_eq!(comment_of(&workspace).0, "a]b");
        assert_eq!(segment_end(&workspace), Some(4.0));
    }

    /// Issue #479: a tag ticked while the comment box has the keys is its own undo step.
    #[test]
    fn undoing_a_comment_keeps_a_tag_ticked_while_typing() {
        use iced::widget::text_editor::{Action, Edit};
        let (_test_dir, mut workspace) = open_folder(1);
        let tag_id = workspace
            .file_workspace()
            .tag_list()
            .filtered_display_tag_ids()[0];
        let checked = |w: &FolderWorkspace| {
            w.file_workspace()
                .tag_list()
                .get_tag(tag_id)
                .is_some_and(|t| t.is_checked())
        };
        let was_checked = checked(&workspace);
        let _ = workspace.update(Message::CommentAction(Action::Edit(Edit::Insert('x'))));
        let _ = workspace.update(Message::TagPanel(tag_panel::Message::ToggleTag(tag_id)));
        let _ = workspace.update(Message::CommentFocused(false));
        assert_ne!(checked(&workspace), was_checked);

        let _ = workspace.update(Message::Undo);
        assert_eq!(checked(&workspace), was_checked, "the tag goes first");
        assert_eq!(comment_of(&workspace).0, "x");
        let _ = workspace.update(Message::Undo);
        assert_eq!(comment_of(&workspace).0, "");
        assert_eq!(checked(&workspace), was_checked);
    }

    /// Issue #480: a Ctrl+V or Shift+Space a text field took changes nothing by itself; only
    /// the answer that the tag search has the keys pastes or toggles.
    #[test]
    fn a_paste_or_shift_space_typed_into_a_field_leaves_the_tags() {
        let (_test_dir, mut workspace) = open_folder(2);
        let _ = workspace.update(Message::CopyTags);
        let tag_id = workspace
            .file_workspace()
            .tag_list()
            .filtered_display_tag_ids()[0];
        let _ = workspace.update(Message::TagPanel(tag_panel::Message::ToggleTag(tag_id)));
        let tags =
            |w: &FolderWorkspace| w.file_workspace().get_snapshot().unwrap().1.tags().to_vec();
        let before = tags(&workspace);
        let paste = workspace.update(Message::PasteTagsWhileTyping);
        let toggle = workspace.update(Message::ToggleSelectedTagWhileTyping);
        assert_eq!(tags(&workspace), before);
        assert_eq!(paste.units(), 1, "the focus of the tag search is asked");
        assert_eq!(toggle.units(), 1, "the focus of the tag search is asked");
    }

    #[test]
    fn a_comment_typed_before_leaving_the_file_is_a_step_of_that_file() {
        use iced::widget::text_editor::{Action, Edit};
        let (_test_dir, mut workspace) = open_folder(2);
        let _ = workspace.update(Message::CommentAction(Action::Edit(Edit::Insert('x'))));
        assert!(!workspace.history.can_undo(), "still being typed");
        let _ = workspace.update(Message::Folder(folder::Message::NextFile));
        flush_file_opened(&mut workspace);
        assert!(workspace.history.can_undo(), "the typing is a step now");
        assert_eq!(comment_of(&workspace).0, "", "the next file has its own");
    }

    #[test]
    fn a_marker_name_is_one_undo_step_per_row() {
        use crate::features::markers::Message as M;
        let test_dir = TestDirectory::new(1);
        let mut workspace = marker_workspace(&test_dir, 1);
        send_marker(&mut workspace, M::Add, 1_000);
        let guid = first_marker_guid(&workspace);
        send_marker(&mut workspace, M::Open(guid), 1_000);
        send_marker(&mut workspace, type_name("hel"), 1_000);
        send_marker(&mut workspace, type_name("lo"), 1_000);
        send_marker(&mut workspace, M::Close, 1_000);
        assert_eq!(marker_names(&workspace), [(1_000, "hello".to_string())]);

        let _ = workspace.update(Message::Undo);
        assert_eq!(marker_names(&workspace), [(1_000, String::new())]);
        let _ = workspace.update(Message::Redo);
        assert_eq!(marker_names(&workspace), [(1_000, "hello".to_string())]);
    }

    #[test]
    fn a_marker_name_typed_in_an_open_row_is_undone_by_ctrl_z() {
        use crate::features::markers::Message as M;
        let test_dir = TestDirectory::new(1);
        let mut workspace = marker_workspace(&test_dir, 1);
        send_marker(&mut workspace, M::Add, 1_000);
        let guid = first_marker_guid(&workspace);
        send_marker(&mut workspace, M::Open(guid), 1_000);
        send_marker(&mut workspace, type_name("name"), 1_000);
        let _ = workspace.update(Message::Undo);
        assert_eq!(marker_names(&workspace), [(1_000, String::new())]);
    }

    struct Stub(bool);
    impl iced::advanced::widget::operation::Focusable for Stub {
        fn is_focused(&self) -> bool {
            self.0
        }
        fn focus(&mut self) {
            self.0 = true;
        }
        fn unfocus(&mut self) {
            self.0 = false;
        }
    }

    /// Issue #32: after Shift+Space toggled a tag the search bar kept the keys, so Ctrl+C went
    /// to its text. Only the search bar lets go: the rename field and the comment box keep them.
    #[test]
    fn unfocus_only_takes_the_keys_from_the_search_bar() {
        use super::{unfocus_only, SEARCH_BAR_INPUT_ID};
        use iced::advanced::widget::Operation;
        let search = iced::widget::Id::from(SEARCH_BAR_INPUT_ID);
        let mut op = unfocus_only(search.clone());
        let bounds = iced::Rectangle::default();
        let (mut bar, mut rename, mut comment) = (Stub(true), Stub(true), Stub(true));
        op.focusable(Some(&search), bounds, &mut bar);
        op.focusable(Some(&iced::widget::Id::new("rename")), bounds, &mut rename);
        op.focusable(None, bounds, &mut comment);
        assert!(!bar.0, "the search bar lets go");
        assert!(rename.0, "the inline rename field keeps the keys");
        assert!(comment.0, "a widget without an id keeps the keys");
    }

    /// The operation, run through the real widgets of a small tree like the tag panel's (a text
    /// input in a container in a column, another input beside it): the walk must reach both.
    #[test]
    fn unfocus_only_reaches_the_search_input_in_a_real_widget_tree() {
        use super::{unfocus_only, SEARCH_BAR_INPUT_ID};
        use iced::advanced::layout::Node;
        use iced::advanced::widget::{operation::Focusable, Operation, Tree};
        use iced::advanced::Layout;
        use iced::widget::{column, container, text_input, Id};
        use iced::{Element, Rectangle, Size, Theme};

        struct Probe(Vec<(Option<Id>, bool)>, bool);
        impl Operation<()> for Probe {
            fn focusable(&mut self, id: Option<&Id>, _: Rectangle, state: &mut dyn Focusable) {
                if self.1 {
                    state.focus();
                }
                self.0.push((id.cloned(), state.is_focused()));
            }
            fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation<()>)) {
                operate(self);
            }
        }

        let search = Id::from(SEARCH_BAR_INPUT_ID);
        let rename = Id::new("rename");
        let mut element: Element<'_, (), Theme, ()> = container(column![
            container(text_input("", "").id(search.clone())),
            text_input("", "").id(rename.clone()),
        ])
        .into();
        let mut tree = Tree::new(&element);
        let leaf = || Node::new(Size::new(10.0, 10.0));
        let node = Node::with_children(
            Size::new(10.0, 20.0),
            vec![Node::with_children(
                Size::new(10.0, 20.0),
                vec![
                    Node::with_children(Size::new(10.0, 10.0), vec![leaf()]),
                    leaf(),
                ],
            )],
        );
        let layout = Layout::new(&node);
        let mut run = |op: &mut dyn Operation<()>| {
            element.as_widget_mut().operate(&mut tree, layout, &(), op);
        };

        let mut both = Probe(Vec::new(), true);
        run(&mut both);
        assert_eq!(both.0.len(), 2, "both inputs are reached and focused");
        run(&mut unfocus_only(search.clone()));
        let mut after = Probe(Vec::new(), false);
        run(&mut after);
        assert_eq!(
            after.0,
            [(Some(search), false), (Some(rename), true)],
            "the search input let go, the other kept the keys"
        );
    }

    #[test]
    fn toggling_the_selected_tag_releases_the_search_bar() {
        use crate::features::tag_panel;
        let (_test_dir, mut workspace) = open_folder(1);
        let task = workspace.update(Message::TagPanel(tag_panel::Message::ToggleSelectedTag));
        assert_eq!(task.units(), 1, "the release is issued");
    }

    /// Issue #260: Shift+Space toggles the tag under the tag cursor, but not while a file name
    /// is being typed: with a rename open the focus of its field is asked first.
    #[test]
    fn shift_space_toggles_a_tag_unless_the_rename_field_has_the_keys() {
        use crate::features::tag_panel;
        let (_test_dir, mut workspace) = open_folder(1);
        let first = workspace
            .file_workspace()
            .tag_list()
            .filtered_display_tag_ids()[0];
        let checked = |w: &FolderWorkspace| {
            w.file_workspace()
                .tag_list()
                .get_tag(first)
                .is_some_and(|t| t.is_checked())
        };
        let before = checked(&workspace);

        let _ = workspace.update(Message::Folder(folder::Message::StartRename(0)));
        assert!(workspace.inline_rename.is_some());
        let task = workspace.update(Message::TagPanel(tag_panel::Message::ToggleSelectedTag));
        assert_eq!(task.units(), 1, "the focus of the rename field is asked");
        assert_eq!(checked(&workspace), before, "nothing is toggled yet");

        // The field did not have the key (focus is elsewhere): the tag is toggled.
        let _ = workspace.update(Message::ToggleSelectedTagUnlessRenaming);
        assert_eq!(checked(&workspace), !before);
    }

    #[test]
    fn shift_space_toggles_a_tag_with_no_rename_open() {
        use crate::features::tag_panel;
        let (_test_dir, mut workspace) = open_folder(1);
        let first = workspace
            .file_workspace()
            .tag_list()
            .filtered_display_tag_ids()[0];
        let before = workspace
            .file_workspace()
            .tag_list()
            .get_tag(first)
            .is_some_and(|t| t.is_checked());
        assert!(workspace.inline_rename.is_none());
        let _ = workspace.update(Message::TagPanel(tag_panel::Message::ToggleSelectedTag));
        let after = workspace
            .file_workspace()
            .tag_list()
            .get_tag(first)
            .is_some_and(|t| t.is_checked());
        assert_eq!(
            after, !before,
            "toggled at once, with the search bar's release"
        );
    }

    #[test]
    fn sync_up_and_the_lock_undo_and_redo() {
        use crate::features::sync_panel;
        let (_test_dir, mut workspace) = open_folder(1);
        let locked = |w: &FolderWorkspace| w.file_workspace().tag_list().sync_locked();
        let _ = workspace.update(Message::SyncPanel(sync_panel::Message::ToggleLock));
        assert!(!locked(&workspace));
        let _ = workspace.update(Message::SyncPanel(sync_panel::Message::SyncUp));
        assert!(locked(&workspace));
        let _ = workspace.update(Message::SyncPanel(sync_panel::Message::ToggleLock));
        assert!(!locked(&workspace));

        let _ = workspace.update(Message::Undo);
        assert!(locked(&workspace), "the unlock is undone");
        let _ = workspace.update(Message::Undo);
        assert!(!locked(&workspace), "Sync up and its lock are undone");
        let _ = workspace.update(Message::Undo);
        assert!(locked(&workspace), "the first unlock is undone");
        let _ = workspace.update(Message::Redo);
        assert!(!locked(&workspace));
        let _ = workspace.update(Message::Redo);
        assert!(locked(&workspace), "redo of Sync up locks again");
    }

    #[test]
    fn a_click_on_a_chip_without_a_move_leaves_redo_alone() {
        use crate::features::file_name_panel::Message as P;
        let (_test_dir, mut workspace) = open_folder(1);
        let tag_list = workspace.file_workspace().tag_list();
        let ids = tag_list.filtered_display_tag_ids().to_vec();
        let (tag_id, other) = (ids[0], ids[1]);
        let _ = workspace.update(Message::TagPanel(tag_panel::Message::ToggleTag(tag_id)));
        let _ = workspace.update(Message::TagPanel(tag_panel::Message::ToggleTag(other)));
        let _ = workspace.update(Message::Undo);
        assert!(workspace.history.can_redo());

        let _ = workspace.update(Message::FileNamePanel(P::DragStarted {
            tag_id,
            initial_index: 0,
        }));
        let _ = workspace.update(Message::FileNamePanel(P::DragEnded));
        assert!(
            workspace.history.can_redo(),
            "a press and release in place records nothing"
        );
        let _ = workspace.update(Message::Redo);
        assert!(workspace
            .file_workspace()
            .tag_list()
            .get_tag(other)
            .is_some_and(|t| t.is_checked()));
    }

    /// Issue #381: `[` or `]` again on the frame already marked changes nothing, so it is no
    /// undo step and Redo stays.
    #[test]
    fn marking_the_same_in_or_out_again_leaves_redo_alone() {
        let (_test_dir, mut workspace) = open_folder(1);
        let tag_id = workspace
            .file_workspace()
            .tag_list()
            .filtered_display_tag_ids()[0];
        let mark = |w: &mut FolderWorkspace, m: media_viewer::Message| {
            let _ = w.update(Message::MediaViewer(m));
        };
        mark(
            &mut workspace,
            media_viewer::Message::SegmentStartMarked(1.5),
        );
        mark(&mut workspace, media_viewer::Message::SegmentEndMarked(4.0));
        let _ = workspace.update(Message::TagPanel(tag_panel::Message::ToggleTag(tag_id)));
        let _ = workspace.update(Message::Undo);
        assert!(workspace.history.can_redo());

        mark(
            &mut workspace,
            media_viewer::Message::SegmentStartMarked(1.5),
        );
        assert!(workspace.history.can_redo(), "the same In records nothing");
        mark(&mut workspace, media_viewer::Message::SegmentEndMarked(4.0));
        assert!(workspace.history.can_redo(), "the same Out records nothing");
        let _ = workspace.update(Message::Redo);
        assert!(workspace
            .file_workspace()
            .tag_list()
            .get_tag(tag_id)
            .is_some_and(|t| t.is_checked()));

        // A new frame is still a step.
        mark(
            &mut workspace,
            media_viewer::Message::SegmentStartMarked(2.0),
        );
        assert_eq!(workspace.file_workspace().segment_start_secs(), Some(2.0));
        let _ = workspace.update(Message::Undo);
        assert_eq!(workspace.file_workspace().segment_start_secs(), Some(1.5));
    }

    /// Issue #381: pasting the tags the clip already has changes nothing, so it is no undo step
    /// and Redo stays.
    #[test]
    fn pasting_the_same_tags_leaves_redo_alone() {
        let (_test_dir, mut workspace) = open_folder(1);
        let ids = workspace
            .file_workspace()
            .tag_list()
            .filtered_display_tag_ids()
            .to_vec();
        let _ = workspace.update(Message::TagPanel(tag_panel::Message::ToggleTag(ids[0])));
        let _ = workspace.update(Message::CopyTags);
        let _ = workspace.update(Message::TagPanel(tag_panel::Message::ToggleTag(ids[1])));
        let _ = workspace.update(Message::Undo);
        assert!(workspace.history.can_redo());

        // The search bar also takes the paste (the file name Ctrl+C put on the clipboard).
        workspace
            .file_workspace
            .set_tag_filter("clip name".to_string());
        let _ = workspace.update(Message::PasteTags);
        assert!(workspace.history.can_redo(), "the same tags record nothing");
        assert_eq!(
            workspace.file_workspace().tag_list().filter_query(),
            "",
            "the paste still clears the search filter"
        );
        let _ = workspace.update(Message::Redo);
        assert!(workspace
            .file_workspace()
            .tag_list()
            .get_tag(ids[1])
            .is_some_and(|t| t.is_checked()));

        // Different tags are still pasted as a step.
        let _ = workspace.update(Message::PasteTags);
        assert!(!workspace.history.can_redo());
        assert!(workspace
            .file_workspace()
            .tag_list()
            .get_tag(ids[1])
            .is_some_and(|t| !t.is_checked()));
    }

    /// Issue #392: clearing an In or Out point that is already clear changes nothing, so it is
    /// no undo step and Redo stays.
    #[test]
    fn clearing_an_in_or_out_that_is_already_clear_leaves_redo_alone() {
        use crate::features::file_name_panel::Message as P;
        let (_test_dir, mut workspace) = open_folder(1);
        let tag_id = workspace
            .file_workspace()
            .tag_list()
            .filtered_display_tag_ids()[0];
        let _ = workspace.update(Message::TagPanel(tag_panel::Message::ToggleTag(tag_id)));
        let _ = workspace.update(Message::Undo);
        assert!(workspace.history.can_redo());
        assert_eq!(workspace.file_workspace().segment_start_secs(), None);

        let _ = workspace.update(Message::FileNamePanel(P::ClearSegmentStart));
        assert!(
            workspace.history.can_redo(),
            "clearing no In records nothing"
        );
        let _ = workspace.update(Message::FileNamePanel(P::ClearSegmentEnd));
        assert!(
            workspace.history.can_redo(),
            "clearing no Out records nothing"
        );

        // A point that is set is still cleared as one undo step.
        let _ = workspace.update(Message::MediaViewer(
            media_viewer::Message::SegmentStartMarked(2.0),
        ));
        let _ = workspace.update(Message::FileNamePanel(P::ClearSegmentStart));
        assert_eq!(workspace.file_workspace().segment_start_secs(), None);
        let _ = workspace.update(Message::Undo);
        assert_eq!(workspace.file_workspace().segment_start_secs(), Some(2.0));
    }

    #[test]
    fn dropping_the_last_chip_past_the_end_leaves_redo_alone() {
        use crate::features::file_name_panel::Message as P;
        let (_test_dir, mut workspace) = open_folder(1);
        let ids = workspace
            .file_workspace()
            .tag_list()
            .filtered_display_tag_ids()
            .to_vec();
        for id in &ids[..3] {
            let _ = workspace.update(Message::TagPanel(tag_panel::Message::ToggleTag(*id)));
        }
        let _ = workspace.update(Message::Undo);
        let last = ids[1];
        assert_eq!(
            workspace.file_workspace().tag_list().checked_index_of(last),
            Some(1)
        );
        let _ = workspace.update(Message::FileNamePanel(P::DragStarted {
            tag_id: last,
            initial_index: 1,
        }));
        // Released in the empty space after the last chip: the drop index is the count.
        let _ = workspace.update(Message::FileNamePanel(P::PanelBounds(
            iced::Rectangle::new(iced::Point::ORIGIN, iced::Size::new(1000.0, 100.0)),
        )));
        let _ = workspace.update(Message::FileNamePanel(P::DragHoverCursor {
            x: 900.0,
            y: 5.0,
        }));
        let _ = workspace.update(Message::FileNamePanel(P::DragEnded));
        assert!(
            workspace.history.can_redo(),
            "nothing moved, nothing recorded"
        );
    }

    #[test]
    fn an_edit_after_an_undo_clears_redo() {
        let (_test_dir, mut workspace) = open_folder(1);
        let _ = workspace.update(Message::Folder(folder::Message::StartRename(0)));
        let _ = workspace.update(Message::Folder(folder::Message::RenameInput(
            "a.mp4".to_string(),
        )));
        let _ = workspace.update(Message::Folder(folder::Message::SubmitRename));
        let _ = workspace.update(Message::Undo);
        assert!(workspace.history.can_redo());

        let _ = workspace.update(Message::Folder(folder::Message::StartRename(0)));
        let _ = workspace.update(Message::Folder(folder::Message::RenameInput(
            "b.mp4".to_string(),
        )));
        let _ = workspace.update(Message::Folder(folder::Message::SubmitRename));
        assert!(
            !workspace.history.can_redo(),
            "a redo of `a` would be stale"
        );
    }

    /// Two navigations before the video unloads: each leaves a file with a save still waiting,
    /// and each gets its own step, from the file left to the file reached.
    #[test]
    fn two_quick_navigations_are_two_undo_steps() {
        let (_test_dir, mut workspace) = open_folder(3);
        let first = file_id_at(&workspace, 0);
        let second = file_id_at(&workspace, 1);
        let snapshot_of = |w: &FolderWorkspace| w.file_workspace().get_snapshot().expect("open");

        let (id0, snap0) = snapshot_of(&workspace);
        assert_eq!(id0, first);
        let _ = workspace.update(Message::Folder(folder::Message::SelectFile(1)));
        flush_file_opened(&mut workspace);
        let (id1, snap1) = snapshot_of(&workspace);
        assert_eq!(id1, second);
        let _ = workspace.update(Message::Folder(folder::Message::SelectFile(2)));
        flush_file_opened(&mut workspace);

        let _ = workspace.update(Message::FileUpdated {
            id: id0,
            snapshot: snap0,
        });
        let _ = workspace.update(Message::FileUpdated {
            id: id1,
            snapshot: snap1,
        });
        assert_eq!(workspace.directory().unwrap().selected_index(), Some(2));
        let _ = workspace.update(Message::Undo);
        assert_eq!(workspace.directory().unwrap().selected_index(), Some(1));
        let _ = workspace.update(Message::Undo);
        assert_eq!(workspace.directory().unwrap().selected_index(), Some(0));
    }

    /// #357: opening another clip of the folder by path (picker, drop, "Open with") leaves the
    /// clip like a click does, so Ctrl+Z goes back to it instead of running its commands on the
    /// clip just opened.
    #[test]
    fn opening_a_clip_by_path_is_an_undo_step() {
        let (_test_dir, mut workspace) = open_folder(2);
        let first = file_id_at(&workspace, 0);
        let second_path = workspace
            .directory()
            .unwrap()
            .files_in_order()
            .nth(1)
            .expect("second file")
            .file_path()
            .to_path_buf();
        // `open_path` only accepts a path that exists.
        std::fs::write(&second_path, b"").expect("second clip on disk");
        let (id0, snap0) = workspace.file_workspace().get_snapshot().expect("open");
        assert_eq!(id0, first);

        let _ = workspace.update(Message::OpenPath(second_path));
        flush_file_opened(&mut workspace);
        let _ = workspace.update(Message::FileUpdated {
            id: id0,
            snapshot: snap0,
        });
        assert_eq!(workspace.directory().unwrap().selected_index(), Some(1));
        let _ = workspace.update(Message::Undo);
        assert_eq!(
            workspace.directory().unwrap().selected_index(),
            Some(0),
            "undo goes back to the clip that was left"
        );
    }

    /// Shift+F2 on a marker without a GUID (written by another tool) says it is read-only.
    #[test]
    fn shift_f2_on_a_read_only_marker_says_so() {
        let test_dir = TestDirectory::new(1);
        let mut workspace = marker_workspace(&test_dir, 1);
        let mut marker = frename_core::Marker::new(1_000);
        marker.guid = None;
        workspace.file_workspace.tag_list_mut().add_marker(marker);
        let before = marker_names(&workspace);
        assert_eq!(before.len(), 1);
        let _ = workspace.handle_marker(crate::features::markers::Message::DeleteAtPlayhead, 1_000);
        assert_eq!(marker_names(&workspace), before, "it is not deleted");
    }

    #[test]
    fn undo_closes_a_renamed_marker_row_even_with_nothing_else_to_undo() {
        use crate::features::markers::Message as M;
        let test_dir = TestDirectory::new(1);
        let mut workspace = marker_workspace(&test_dir, 1);
        send_marker(&mut workspace, M::Add, 1_000);
        let guid = first_marker_guid(&workspace);
        // Nothing earlier in the history: as if the marker came from the file.
        workspace.history = super::WorkspaceHistory::new(super::HISTORY_DEPTH);
        send_marker(&mut workspace, M::Open(guid), 1_000);
        send_marker(&mut workspace, type_name("x"), 1_000);
        let _ = workspace.update(Message::Undo);
        assert_eq!(marker_names(&workspace), [(1_000, String::new())]);
    }

    #[test]
    fn opening_another_marker_row_makes_the_first_rows_name_a_step() {
        use crate::features::markers::Message as M;
        let test_dir = TestDirectory::new(1);
        let mut workspace = marker_workspace(&test_dir, 1);
        send_marker(&mut workspace, M::Add, 1_000);
        send_marker(&mut workspace, M::AddRange(5_000, 7_000), 5_000);
        let guids: Vec<String> = workspace
            .file_workspace()
            .markers()
            .unwrap()
            .iter()
            .map(|m| m.guid.clone().unwrap())
            .collect();
        send_marker(&mut workspace, M::Open(guids[0].clone()), 1_000);
        send_marker(&mut workspace, type_name("first"), 1_000);
        send_marker(&mut workspace, M::Open(guids[1].clone()), 5_000);
        send_marker(&mut workspace, M::Close, 5_000);
        let _ = workspace.update(Message::Undo);
        assert_eq!(marker_names(&workspace)[0], (1_000, String::new()));
        assert_eq!(marker_names(&workspace).len(), 2, "no marker was undone");
    }

    /// Issue #142: fullscreen builds the lists anew, so their scroll offsets are kept in the
    /// state, carried by the toggle's task and put back, both ways.
    #[test]
    fn the_list_scrolls_are_kept_across_fullscreen() {
        use crate::features::markers::Message as M;
        let test_dir = TestDirectory::new(1);
        let mut workspace = marker_workspace(&test_dir, 1);
        let _ = workspace.update(Message::MediaViewer(
            crate::features::media_viewer::Message::Video(
                crate::features::media_viewer::video::Message::Markers(M::Scrolled(120.0, 400.0)),
            ),
        ));
        assert_eq!(workspace.markers.scroll_y(), 120.0);

        let _ = workspace.update(Message::MediaViewer(
            crate::features::media_viewer::Message::Video(
                crate::features::media_viewer::video::Message::CueListScrolled(80.0, 300.0),
            ),
        ));
        assert!(matches!(
            workspace.restore_lists_message(),
            Message::RestoreListScrolls { markers_y, cues_y } if markers_y == 120.0 && cues_y == 80.0
        ));
        for expect_fullscreen in [true, false] {
            let task = workspace.update(Message::ToggleMediaFullscreen);
            assert_eq!(workspace.media_fullscreen, expect_fullscreen);
            // Entering also takes the keys from the fields under the video (#585): the second
            // task is the unfocus.
            assert_eq!(
                task.units(),
                if expect_fullscreen { 2 } else { 1 },
                "the toggle asks for the lists to be put back (and, entering, for the unfocus)"
            );
        }
        // The fresh list reports offset 0 before the restore runs: the offset carried by the
        // task is what is put back, and the report of the restore ends the wait.
        let _ = workspace.update(Message::MediaViewer(
            crate::features::media_viewer::Message::Video(
                crate::features::media_viewer::video::Message::Markers(M::Scrolled(0.0, 400.0)),
            ),
        ));
        let task = workspace.update(Message::RestoreListScrolls {
            markers_y: 120.0,
            cues_y: 80.0,
        });
        assert_eq!(
            task.units(),
            2,
            "marker list and subtitle list are scrolled back"
        );
        assert_eq!(workspace.media_viewer.cue_scroll_y(), 80.0);
        let _ = workspace.update(Message::MediaViewer(
            crate::features::media_viewer::Message::Video(
                crate::features::media_viewer::video::Message::Markers(M::Scrolled(120.0, 300.0)),
            ),
        ));
        assert_eq!(workspace.markers.scroll_y(), 120.0);
    }

    /// A workspace whose recent folders are `names` under `/shoots`, newest first, kept in a
    /// database of its own: tests running at the same time never share the list.
    fn workspace_with_recent_folders(names: &[&str]) -> FolderWorkspace {
        let dir = unique_test_folder();
        std::fs::create_dir_all(&dir).expect("create test folder");
        let store = AppDatabase::with_path(dir.join("recent.db"));
        store.initialize().expect("migrate");
        for (age, name) in names.iter().enumerate().rev() {
            store.record_recent_folder(
                &frename_core::FolderAndFile::new(format!("/shoots/{name}"), None::<PathBuf>),
                2_000 - age as i64,
            );
        }
        let mut workspace = FolderWorkspace::with_app_db(store);
        workspace
            .recent_folders
            .set_entries(workspace.app_db.get_recent_folders(), 0);
        workspace
    }

    #[test]
    fn the_recent_folders_list_takes_the_arrows_enter_and_escape_only_while_open() {
        let mut workspace = workspace_with_recent_folders(&["a", "b"]);
        let down = Message::TagPanel(tag_panel::Message::SelectDown);
        assert!(workspace.recent_folders_key(&down).is_none(), "closed");

        let _ = workspace.update(Message::RecentFolders(recent_folders::Message::Toggle));
        assert!(workspace.recent_folders.is_open());
        assert!(matches!(
            workspace.recent_folders_key(&down),
            Some(Some(recent_folders::Message::Move(1)))
        ));
        assert!(matches!(
            workspace.recent_folders_key(&Message::TagPanel(tag_panel::Message::SelectUp)),
            Some(Some(recent_folders::Message::Move(-1)))
        ));
        assert!(matches!(
            workspace.recent_folders_key(&Message::SaveSelectedTag),
            Some(Some(recent_folders::Message::ChooseHighlighted))
        ));
        assert!(matches!(
            workspace.recent_folders_key(&Message::EscapePressed),
            Some(Some(recent_folders::Message::Escape))
        ));
        // The keys it has no use for do nothing behind it.
        assert!(matches!(
            workspace.recent_folders_key(&Message::TagPanel(tag_panel::Message::SelectLeft)),
            Some(None)
        ));
        assert!(matches!(
            workspace.recent_folders_key(&Message::Folder(folder::Message::NextFile)),
            Some(None)
        ));
        assert!(workspace.recent_folders_key(&Message::Noop).is_none());
    }

    #[test]
    fn walking_the_list_and_escape_work_through_the_workspace() {
        let mut workspace = workspace_with_recent_folders(&["a", "b"]);
        let _ = workspace.update(Message::RecentFolders(recent_folders::Message::Toggle));
        let _ = workspace.update(Message::TagPanel(tag_panel::Message::SelectDown));
        let _ = workspace.update(Message::TagPanel(tag_panel::Message::SelectDown));
        assert_eq!(workspace.recent_folders.highlight(), Some(1));
        let _ = workspace.update(Message::EscapePressed);
        assert!(!workspace.recent_folders.is_open());
    }

    #[test]
    fn the_title_bar_switch_closes_an_open_list() {
        // It sits outside the workspace's click-elsewhere layer (#64).
        let mut workspace = workspace_with_recent_folders(&["a"]);
        let _ = workspace.update(Message::RecentFolders(recent_folders::Message::Toggle));
        assert!(workspace.recent_folders.is_open());
        let _ = workspace.update(Message::Folder(folder::Message::SetBatchMode(true)));
        assert!(!workspace.recent_folders.is_open());
    }

    #[test]
    fn a_folder_that_opens_closes_a_list_left_open() {
        let test_dir = TestDirectory::new(1);
        let mut workspace = workspace_with_recent_folders(&["a"]);
        let _ = workspace.update(Message::RecentFolders(recent_folders::Message::Toggle));
        let _ = workspace.update(Message::FolderLoaded {
            directory: test_dir.directory(),
            target_file: Some(test_dir.target_file()),
        });
        assert!(!workspace.recent_folders.is_open());
    }

    /// #585: in fullscreen the tag search is out of sight; a letter must not be typed into it.
    #[test]
    fn a_letter_in_fullscreen_does_not_go_to_the_hidden_tag_search() {
        let test_dir = TestDirectory::new(1);
        let mut workspace = marker_workspace(&test_dir, 1);
        let _ = workspace.update(Message::ToggleMediaFullscreen);
        assert!(
            workspace.media_fullscreen,
            "a video is open, so fullscreen starts"
        );
        let _ = workspace.update(Message::FocusSearchBarAndKey(super::GlobalSearchKey::Char(
            'k',
        )));
        assert_eq!(workspace.file_workspace.tag_list().filter_query(), "");
    }

    /// #585: the comment box stays in the layout under the fullscreen video. Entering
    /// fullscreen takes its keys and closes what was typed so far as its own undo step.
    #[test]
    fn fullscreen_takes_the_keys_from_the_comment_box() {
        let test_dir = TestDirectory::new(1);
        let mut workspace = marker_workspace(&test_dir, 1);
        let _ = workspace.update(Message::CommentAction(
            iced::widget::text_editor::Action::Edit(iced::widget::text_editor::Edit::Insert('a')),
        ));
        assert!(workspace.file_workspace.comment_focused());
        assert!(workspace.comment_session.is_some());
        let _ = workspace.update(Message::ToggleMediaFullscreen);
        assert!(workspace.media_fullscreen);
        assert!(!workspace.file_workspace.comment_focused());
        assert!(
            workspace.comment_session.is_none(),
            "the typing is one undo step"
        );
        assert!(workspace.history.can_undo());
    }

    /// #585: a rename left open under the fullscreen video would take `[` and the first Esc.
    #[test]
    fn fullscreen_closes_an_open_rename() {
        let test_dir = TestDirectory::new(1);
        let mut workspace = marker_workspace(&test_dir, 1);
        let _ = workspace.update(Message::Folder(folder::Message::StartRename(0)));
        assert!(workspace.inline_rename.is_some());
        let _ = workspace.update(Message::ToggleMediaFullscreen);
        assert!(workspace.media_fullscreen);
        assert!(workspace.inline_rename.is_none());
        let task = workspace.update(Message::SetSegmentStart);
        assert!(task.units() > 0, "[ sets the In point");
        let _ = workspace.update(Message::EscapePressed);
        assert!(
            !workspace.media_fullscreen,
            "the first Esc leaves fullscreen"
        );
    }

    /// #587: in fullscreen the tag panel is hidden; its keys must not change it out of sight.
    #[test]
    fn the_tag_keys_do_nothing_in_fullscreen() {
        let test_dir = TestDirectory::new(1);
        let mut workspace = marker_workspace(&test_dir, 1);
        let pick = workspace
            .file_workspace()
            .tag_list()
            .tag_id_by_name("pick")
            .expect("pick is a built-in tag");
        workspace.tag_panel.set_selected(Some(pick));
        let _ = workspace.update(Message::ToggleMediaFullscreen);
        assert!(workspace.media_fullscreen);

        for key in [
            tag_panel::Message::SelectLeft,
            tag_panel::Message::SelectRight,
            tag_panel::Message::SelectUp,
            tag_panel::Message::SelectDown,
        ] {
            let _ = workspace.update(Message::TagPanel(key));
            assert_eq!(workspace.tag_panel.selected_tag_id(), Some(pick), "arrows");
        }
        let _ = workspace.update(Message::TagPanel(tag_panel::Message::ToggleSelectedTag));
        let list = workspace.file_workspace().tag_list();
        assert!(
            list.get_tag(pick).is_some_and(|t| !t.is_checked()),
            "Shift+Space leaves the clip's tags"
        );
        workspace
            .file_workspace
            .tag_list_mut()
            .unsave_tag(pick)
            .expect("unsave");
        let _ = workspace.update(Message::SaveSelectedTag);
        let stored = workspace
            .file_workspace()
            .tag_list()
            .get_tag(pick)
            .map(|t| t.is_stored());
        assert_eq!(stored, Some(false), "Enter leaves the unsaved tag unsaved");
        let _ = workspace.update(Message::RemoveTag);
        assert!(
            workspace
                .file_workspace()
                .tag_list()
                .tag_id_by_name("pick")
                .is_some(),
            "Delete keeps the folder's tag"
        );
        assert!(
            !workspace.history.can_undo(),
            "no step from any of the keys"
        );
    }

    /// #633: a tag list change the folder's tag file does not take (a write-protected card) says
    /// so instead of only logging it: here `.frename` is a folder, which cannot be read or
    /// replaced, so every save of the tag list fails.
    /// Starring, saving a "+" tag, deleting and Sync Up each give the note and no undo step.
    #[test]
    fn a_tag_change_the_tag_file_does_not_take_says_so() {
        let test_dir = TestDirectory::new(1);
        let mut workspace = marker_workspace(&test_dir, 1);
        let pick = workspace
            .file_workspace()
            .tag_list()
            .tag_id_by_name("pick")
            .expect("pick is a built-in tag");
        let fresh = workspace
            .file_workspace
            .tag_list_mut()
            .create_new_tag("fresh")
            .expect("an unsaved tag");
        let folder = test_dir.target_file().parent().unwrap().to_path_buf();
        let tag_file = folder.join(".frename");
        let _ = std::fs::remove_file(&tag_file);
        std::fs::create_dir(&tag_file).expect("a folder in the way");

        for message in [
            Message::TagPanel(tag_panel::Message::ToggleStar(pick)),
            Message::TagPanel(tag_panel::Message::SaveTag(fresh)),
            Message::TagPanel(tag_panel::Message::DeleteTag(pick)),
            Message::SyncPanel(crate::features::sync_panel::Message::SyncUp),
        ] {
            let what = format!("{message:?}");
            assert_eq!(workspace.update(message).units(), 1, "a note for {what}");
            assert!(!workspace.history.can_undo(), "no step for {what}");
        }

        // With a tag file that takes it, a star (here: taking back the one shown) gives no note.
        std::fs::remove_dir(&tag_file).expect("out of the way");
        let task = workspace.update(Message::TagPanel(tag_panel::Message::ToggleStar(pick)));
        assert_eq!(task.units(), 0);
        assert!(workspace.history.can_undo());
    }

    /// #824: the note names the cause: a mistake in the tag file, or a file that cannot be written.
    #[test]
    fn the_note_for_tags_not_saved_names_a_mistake_in_the_tag_file() {
        let test_dir = TestDirectory::new(1);
        let workspace = marker_workspace(&test_dir, 1);
        assert_eq!(
            workspace.why_tags_not_saved(),
            fl!("tag-file-not-writable"),
            "a tag file that can be read"
        );
        std::fs::write(
            test_dir.path().join(".frename"),
            "tags = [ { name = \"pick }",
        )
        .expect("typo");
        assert_eq!(
            workspace.why_tags_not_saved(),
            fl!("tag-file-has-a-mistake")
        );
    }

    /// #633: a drag in the file name panel while the order is locked saves the folder's order;
    /// a tag file that does not take it says so.
    #[test]
    fn a_locked_reorder_the_tag_file_does_not_take_says_so() {
        use crate::features::file_name_panel::Message as P;
        let (test_dir, mut workspace) = open_folder(1);
        let ids = workspace
            .file_workspace()
            .tag_list()
            .filtered_display_tag_ids()
            .to_vec();
        for id in &ids[..2] {
            let _ = workspace.update(Message::TagPanel(tag_panel::Message::ToggleTag(*id)));
        }
        workspace
            .file_workspace
            .tag_list_mut()
            .set_sync_locked(true);
        let tag_file = test_dir.target_file().parent().unwrap().join(".frename");
        let _ = std::fs::remove_file(&tag_file);
        std::fs::create_dir(&tag_file).expect("a folder in the way");

        let second = ids[1];
        assert_eq!(
            workspace
                .file_workspace()
                .tag_list()
                .checked_index_of(second),
            Some(1)
        );
        let _ = workspace.update(Message::FileNamePanel(P::DragStarted {
            tag_id: second,
            initial_index: 0,
        }));
        let task = workspace.update(Message::FileNamePanel(P::DragEnded));
        assert_eq!(
            workspace
                .file_workspace()
                .tag_list()
                .checked_index_of(second),
            Some(0),
            "the chip moved"
        );
        assert_eq!(task.units(), 1, "a note");
    }

    /// #755: undoing and redoing a move of a tag while the order is locked saves the folder's
    /// order, as the drag did. A tag file that does not take it says so, and the step goes
    /// through, so it does not block the ones under it. Going back to the order on disk is quiet.
    #[test]
    fn an_undone_reorder_the_tag_file_does_not_take_says_so() {
        use crate::features::file_name_panel::Message as P;
        let (test_dir, mut workspace) = open_folder(1);
        let ids = workspace
            .file_workspace()
            .tag_list()
            .filtered_display_tag_ids()[..2]
            .to_vec();
        for id in &ids {
            let _ = workspace.update(Message::TagPanel(tag_panel::Message::ToggleTag(*id)));
        }
        let second = ids[1];
        let tag_list = workspace.file_workspace.tag_list_mut();
        tag_list.sync_selected_to_display().expect("saved");
        tag_list.set_sync_locked(true);
        let place = |w: &FolderWorkspace| w.file_workspace().tag_list().checked_index_of(second);
        let drag = |w: &mut FolderWorkspace, initial_index| {
            let _ = w.update(Message::FileNamePanel(P::DragStarted {
                tag_id: second,
                initial_index,
            }));
            w.update(Message::FileNamePanel(P::DragEnded)).units()
        };
        assert_eq!((drag(&mut workspace, 0), place(&workspace)), (0, Some(0)));

        let folder = test_dir.target_file().parent().unwrap().to_path_buf();
        let scratch = folder.join(".frename.tmp");
        std::fs::create_dir(&scratch).expect("no scratch file can be written");
        // The step's own work is one unit (the refresh); a note is a second one.
        let step = |w: &mut FolderWorkspace, message| (w.update(message).units(), place(w));
        assert_eq!(step(&mut workspace, Message::Undo), (2, Some(1)), "refused");
        assert_eq!(step(&mut workspace, Message::Redo), (1, Some(0)), "on disk");
        assert_eq!(step(&mut workspace, Message::Undo), (2, Some(1)), "refused");
        let _ = workspace.update(Message::Undo);
        let tag_list = workspace.file_workspace().tag_list();
        assert!(
            tag_list.get_tag(second).is_some_and(|t| !t.is_checked()),
            "the step under it"
        );
    }

    /// #761: the clip opened again after a refused drag has the grid's order from the disk. The undo
    /// of a click on the lock brings the order of the drag back, says that it is not saved, and does
    /// not hold up the undo of the drag, which goes back to the order on disk.
    #[test]
    fn the_lock_is_undone_in_a_list_built_again_after_a_refused_drag() {
        let (test_dir, mut workspace) = open_folder(1);
        let folder = test_dir.target_file().parent().unwrap().to_path_buf();
        let names = |w: &FolderWorkspace| -> Vec<String> {
            let list = w.file_workspace().tag_list();
            let ids = list.filtered_display_tag_ids().iter();
            ids.filter_map(|id| list.get_tag(*id))
                .map(|tag| tag.tag().to_string())
                .collect()
        };
        let on_disk = names(&workspace);
        for name in &on_disk[..2] {
            toggle_tag(&mut workspace, name);
        }
        let tag_list = workspace.file_workspace.tag_list_mut();
        let second = tag_list.tag_id_by_name(&on_disk[1]).expect("a tag");
        std::fs::create_dir(folder.join(".frename.tmp")).expect("no scratch file can be written");
        assert!(tag_list.sync_locked());
        assert!(!tag_list.reorder_tag_to_index(second, 0), "refused");
        let drag = frename_core::ReorderTagCommand::new(tag_list, second, 1, 0);
        let before = tag_list.order_state();
        tag_list.set_sync_locked(false);
        let after = tag_list.order_state();
        let snapshot = tag_list.file_snapshot();
        workspace.history.push(Box::new(drag));
        let lock = frename_core::SyncTagOrderCommand { before, after };
        workspace.history.push(Box::new(lock));
        workspace
            .file_workspace
            .reinitialize_tags_from_snapshot(snapshot);
        assert_eq!(names(&workspace), on_disk, "setup: built again");

        let task = workspace.update(Message::Undo);
        assert_eq!(task.units(), 2, "the refresh and a note");
        assert!(workspace.file_workspace().tag_list().sync_locked());
        let task = workspace.update(Message::Undo);
        assert_eq!(task.units(), 1, "the order on disk: no note");
        assert_eq!(names(&workspace), on_disk);
        assert!(workspace.file_workspace().tag_list().sync_locked());
    }

    /// #633: the first words of a comment check the commented tag; when it is new and the tag
    /// file does not take it, that says so.
    #[test]
    fn a_first_comment_whose_new_tag_is_not_saved_says_so() {
        use iced::widget::text_editor::{Action, Edit};
        let units_of_first_letter = |block: bool| {
            let test_dir = TestDirectory::new(1);
            let mut workspace = test_workspace();
            let _ = workspace.update(Message::FolderLoaded {
                directory: test_dir.directory(),
                target_file: Some(test_dir.target_file()),
            });
            flush_file_opened(&mut workspace);
            if block {
                let tag_file = test_dir.target_file().parent().unwrap().join(".frename");
                let _ = std::fs::remove_file(&tag_file);
                std::fs::create_dir(&tag_file).expect("a folder in the way");
            }
            let task = workspace.update(Message::CommentAction(Action::Edit(Edit::Insert('g'))));
            assert_eq!(
                workspace.file_workspace().tag_list().file_snapshot().tags(),
                ["Commented"],
                "the commented tag is checked either way"
            );
            task.units()
        };
        assert_eq!(
            units_of_first_letter(true),
            units_of_first_letter(false) + 1
        );
    }

    /// #620: a tag search keeps the selection it hides; once the search lets go of the keys,
    /// Delete and Enter must not act on that tag out of sight.
    #[test]
    fn delete_and_enter_leave_a_tag_the_search_hides() {
        let test_dir = TestDirectory::new(1);
        let mut workspace = marker_workspace(&test_dir, 1);
        let pick = workspace
            .file_workspace()
            .tag_list()
            .tag_id_by_name("pick")
            .expect("pick is a built-in tag");
        workspace.tag_panel.set_selected(Some(pick));
        let _ = workspace.update(Message::TagPanel(tag_panel::Message::SetFilter(
            "zzz".into(),
        )));
        assert!(!workspace
            .file_workspace()
            .tag_list()
            .filtered_display_tag_ids()
            .contains(&pick));
        assert_eq!(workspace.tag_panel.selected_tag_id(), Some(pick));
        workspace
            .file_workspace
            .tag_list_mut()
            .unsave_tag(pick)
            .expect("unsave");
        let _ = workspace.update(Message::SaveSelectedTag);
        let stored = workspace
            .file_workspace()
            .tag_list()
            .get_tag(pick)
            .map(|t| t.is_stored());
        assert_eq!(stored, Some(false), "Enter leaves the hidden tag unsaved");
        let _ = workspace.update(Message::RemoveTag);
        assert!(
            workspace
                .file_workspace()
                .tag_list()
                .tag_id_by_name("pick")
                .is_some(),
            "Delete keeps the tag the grid does not show"
        );
        assert!(!workspace.history.can_undo(), "no step from either key");

        // Shown again, Enter saves it and Delete removes the folder's tag, as before.
        let _ = workspace.update(Message::TagPanel(tag_panel::Message::SetFilter(
            String::new(),
        )));
        let _ = workspace.update(Message::SaveSelectedTag);
        assert!(
            workspace
                .file_workspace()
                .tag_list()
                .get_tag(pick)
                .is_some_and(|t| t.is_stored()),
            "Enter saves a visible selection"
        );
        assert!(workspace.history.can_undo(), "saving is a step");
        let _ = workspace.update(Message::RemoveTag);
        assert!(
            workspace
                .file_workspace()
                .tag_list()
                .tag_id_by_name("pick")
                .is_none(),
            "a visible selection is deleted"
        );
    }

    /// #600: ⛶ gives the comment box the whole panel and hides the tag search and grid; their
    /// keys must not change them out of sight, as in fullscreen (#587, #585).
    #[test]
    fn the_tag_keys_do_nothing_while_the_comment_has_the_whole_panel() {
        let test_dir = TestDirectory::new(1);
        let mut workspace = marker_workspace(&test_dir, 1);
        let pick = workspace
            .file_workspace()
            .tag_list()
            .tag_id_by_name("pick")
            .expect("pick is a built-in tag");
        workspace.tag_panel.set_selected(Some(pick));
        let _ = workspace.update(Message::CommentLayout(
            crate::features::file_workspace::CommentLayout::ToggleExpanded,
        ));
        assert!(workspace.file_workspace.comment_expanded());

        for key in [
            tag_panel::Message::SelectLeft,
            tag_panel::Message::SelectRight,
            tag_panel::Message::SelectUp,
            tag_panel::Message::SelectDown,
        ] {
            let _ = workspace.update(Message::TagPanel(key));
            assert_eq!(workspace.tag_panel.selected_tag_id(), Some(pick), "arrows");
        }
        let _ = workspace.update(Message::TagPanel(tag_panel::Message::ToggleSelectedTag));
        let list = workspace.file_workspace().tag_list();
        assert!(
            list.get_tag(pick).is_some_and(|t| !t.is_checked()),
            "Shift+Space leaves the clip's tags"
        );
        workspace
            .file_workspace
            .tag_list_mut()
            .unsave_tag(pick)
            .expect("unsave");
        let _ = workspace.update(Message::SaveSelectedTag);
        let stored = workspace
            .file_workspace()
            .tag_list()
            .get_tag(pick)
            .map(|t| t.is_stored());
        assert_eq!(stored, Some(false), "Enter leaves the unsaved tag unsaved");
        let _ = workspace.update(Message::RemoveTag);
        assert!(
            workspace
                .file_workspace()
                .tag_list()
                .tag_id_by_name("pick")
                .is_some(),
            "Delete keeps the folder's tag"
        );
        let _ = workspace.update(Message::FocusSearchBarAndKey(super::GlobalSearchKey::Char(
            'k',
        )));
        assert_eq!(
            workspace.file_workspace.tag_list().filter_query(),
            "",
            "a letter does not go to the hidden tag search"
        );
        assert!(
            !workspace.history.can_undo(),
            "no step from any of the keys"
        );
    }

    #[test]
    fn the_list_cannot_be_opened_in_fullscreen() {
        let mut workspace = workspace_with_recent_folders(&["a"]);
        workspace.media_fullscreen = true;
        let _ = workspace.update(Message::RecentFolders(recent_folders::Message::Toggle));
        assert!(!workspace.recent_folders.is_open());
    }

    #[test]
    fn fullscreen_closes_the_open_recent_folders_list() {
        let test_dir = TestDirectory::new(1);
        let mut workspace = workspace_with_recent_folders(&["a"]);
        let _ = workspace.update(Message::FolderLoaded {
            directory: test_dir.directory(),
            target_file: Some(test_dir.target_file()),
        });
        let _ = workspace.update(Message::RecentFolders(recent_folders::Message::Toggle));
        assert!(workspace.recent_folders.is_open());
        let _ = workspace.set_fullscreen(true);
        assert!(!workspace.recent_folders.is_open());
    }

    #[test]
    fn starting_a_batch_closes_the_open_recent_folders_list() {
        let test_dir = TestDirectory::new(2);
        let mut workspace = workspace_with_recent_folders(&["a"]);
        let _ = workspace.update(Message::FolderLoaded {
            directory: test_dir.directory(),
            target_file: Some(test_dir.target_file()),
        });
        let _ = workspace.update(Message::RecentFolders(recent_folders::Message::Toggle));
        assert!(workspace.recent_folders.is_open());
        let _ = workspace.start_batch();
        assert!(!workspace.recent_folders.is_open());
    }

    /// Issue #213: a workspace reads and writes only the app database it was given. What one
    /// saves (the panel widths, the last batch run) a second one with a database of its own
    /// does not see, and the global `frename.db` is not touched.
    #[test]
    fn workspaces_with_their_own_app_database_share_no_panel_widths_or_batch_run() {
        use crate::features::batch;
        let global = AppDatabase::new();
        let widths_of = |db: &AppDatabase| {
            db.get_window_state()
                .map(|w| (w.left_panel_width, w.folder_panel_width))
        };
        let widths_before = widths_of(&global);
        let run_before = global.get_batch_run();

        let test_dir = TestDirectory::new(2);
        let db_a = fresh_app_db();
        // `main` saves the window at startup; the panel widths update that row.
        db_a.set_window_state(frename_core::WindowGeometry {
            x: 0.0,
            y: 0.0,
            width: 1600.0,
            height: 900.0,
            is_maximized: false,
            monitor_width: 0.0,
            monitor_height: 0.0,
            left_panel_width: 0.0,
            folder_panel_width: 0.0,
        });
        let mut a = FolderWorkspace::with_app_db(db_a.clone());
        let _ = a.update(Message::FolderLoaded {
            directory: test_dir.directory(),
            target_file: Some(test_dir.target_file()),
        });
        let _ = a.update(Message::LeftSplitterDragged(777.0));
        assert_eq!(
            db_a.get_window_state().map(|w| w.left_panel_width),
            Some(777.0)
        );
        let ids: Vec<_> = a
            .directory
            .as_ref()
            .unwrap()
            .all_files()
            .map(|f| f.id())
            .collect();
        let _ = a.update(Message::Batch(batch::Message::SelectAction(
            batch::Action::FixTags,
        )));
        let _ = a.update(Message::Batch(batch::Message::CheckAll(ids)));
        let _ = a.start_batch();
        assert_eq!(
            db_a.get_batch_run().map(|r| r.action),
            Some(batch::Action::FixTags.id().to_string()),
            "the batch run went to the workspace's own database"
        );

        // A second workspace with a database of its own starts from the defaults.
        let b = test_workspace();
        assert_ne!(b.left_width, 777.0);
        assert_eq!(b.batch.action(), super::BatchState::default().action());
        // One built on A's database sees what A saved.
        let c = FolderWorkspace::with_app_db(db_a);
        assert_eq!(c.left_width, 777.0);
        assert_eq!(c.batch.action(), batch::Action::FixTags);

        let global = AppDatabase::new();
        assert_eq!(widths_of(&global), widths_before);
        assert_eq!(global.get_batch_run(), run_before);
    }

    // ---- Search in the side lists (#170) ----

    use crate::features::media_viewer::{self, video as media_viewer_video};
    use std::time::Duration;

    fn side_search(workspace: &mut FolderWorkspace, msg: media_viewer_video::SearchMessage) {
        let _ = workspace.update(Message::MediaViewer(media_viewer::Message::Video(
            media_viewer_video::Message::SideSearch(msg),
        )));
    }

    fn type_search(workspace: &mut FolderWorkspace, text: &str) {
        side_search(
            workspace,
            media_viewer_video::SearchMessage::Input(text.to_string()),
        );
    }

    /// A workspace whose clip has three markers (1 s "goat", 5 s "sheep", 9 s "Goat herd").
    fn searchable_workspace(test_dir: &TestDirectory) -> FolderWorkspace {
        let mut workspace = marker_workspace(test_dir, 2);
        let named = |ms, name: &str| {
            let mut marker = frename_core::Marker::new(ms);
            marker.name = name.to_string();
            marker
        };
        workspace
            .file_workspace
            .tag_list_mut()
            .set_markers(Some(vec![
                named(1_000, "goat"),
                named(5_000, "sheep"),
                named(9_000, "Goat herd"),
            ]));
        workspace
            .media_viewer_mut()
            .pretend_video_shown_at(Duration::ZERO);
        workspace
    }

    /// #609: Ctrl+F takes the keys from the comment box. The typing so far is its own undo
    /// step, and Ctrl+Z, dropped while the comment box has the keys, undoes it.
    #[test]
    fn ctrl_f_takes_the_keys_from_the_comment_box() {
        use iced::widget::text_editor::{Action, Edit};
        let test_dir = TestDirectory::new(2);
        let mut workspace = searchable_workspace(&test_dir);
        let _ = workspace.update(Message::CommentAction(Action::Edit(Edit::Insert('a'))));
        assert!(workspace.file_workspace.comment_focused());
        side_search(&mut workspace, media_viewer_video::SearchMessage::Open);
        assert!(workspace.side_search().is_open());
        assert!(!workspace.file_workspace.comment_focused());
        assert!(
            workspace.comment_session.is_none(),
            "the typing is one step"
        );
        let _ = workspace.update(Message::Undo);
        assert_eq!(workspace.file_workspace().tag_list().comment(), "");
    }

    /// #609: Ctrl+R takes the keys from every field, so the comment and notes boxes lose them.
    #[test]
    fn ctrl_r_takes_the_keys_from_the_comment_and_notes_boxes() {
        use iced::widget::text_editor::{Action, Edit};
        let test_dir = TestDirectory::new(1);
        let mut workspace = marker_workspace(&test_dir, 1);
        let _ = workspace.update(Message::CommentAction(Action::Edit(Edit::Insert('a'))));
        workspace.notes_focused = true;
        let _ = workspace.update(Message::RecentFolders(recent_folders::Message::Toggle));
        assert!(workspace.recent_folders.is_open());
        assert!(!workspace.file_workspace.comment_focused());
        assert!(!workspace.notes_focused);
        assert!(
            workspace.comment_session.is_none(),
            "the typing is one step"
        );
        let _ = workspace.update(Message::Undo);
        assert_eq!(workspace.file_workspace().tag_list().comment(), "");
    }

    #[test]
    fn ctrl_f_opens_the_bar_and_the_list_it_searches() {
        let test_dir = TestDirectory::new(2);
        let mut workspace = searchable_workspace(&test_dir);
        assert!(!workspace.media_viewer().marker_list_shown());
        side_search(&mut workspace, media_viewer_video::SearchMessage::Open);
        assert!(workspace.side_search().is_open());
        assert!(workspace.media_viewer().marker_list_shown());
    }

    #[test]
    fn typing_narrows_the_markers_and_enter_goes_from_match_to_match() {
        let test_dir = TestDirectory::new(2);
        let mut workspace = searchable_workspace(&test_dir);
        side_search(&mut workspace, media_viewer_video::SearchMessage::Open);
        type_search(&mut workspace, "GOAT");
        assert!(workspace.side_search().is_filtering());
        let next = |workspace: &FolderWorkspace, forward| {
            workspace
                .search_match(forward)
                .map(|m| (m.index, m.start_ms, m.shown))
        };
        assert_eq!(next(&workspace, true), Some((0, 1_000, vec![0, 2])));
        workspace
            .media_viewer_mut()
            .pretend_video_shown_at(Duration::from_secs(1));
        assert_eq!(next(&workspace, true).map(|m| m.1), Some(9_000));
        assert_eq!(
            next(&workspace, false).map(|m| m.1),
            Some(9_000),
            "before the first: the last"
        );
        workspace
            .media_viewer_mut()
            .pretend_video_shown_at(Duration::from_secs(9));
        assert_eq!(
            next(&workspace, true).map(|m| m.1),
            Some(1_000),
            "after the last: the first"
        );
        type_search(&mut workspace, "sheep goat");
        assert_eq!(next(&workspace, true), None, "every word must be found");
    }

    #[test]
    fn a_typed_time_finds_the_marker_at_that_time() {
        let test_dir = TestDirectory::new(2);
        let mut workspace = searchable_workspace(&test_dir);
        side_search(&mut workspace, media_viewer_video::SearchMessage::Open);
        type_search(&mut workspace, "0:05");
        assert_eq!(workspace.search_match(true).map(|m| m.index), Some(1));
    }

    #[test]
    fn the_subtitle_tab_is_searched_by_the_cue_text() {
        let test_dir = TestDirectory::new(2);
        let mut workspace = searchable_workspace(&test_dir);
        workspace.media_viewer_mut().pretend_subtitles(frename_core::Subtitles::parse(
            "1\n00:00:02,000 --> 00:00:03,000\nКоза на лугу\n\n2\n00:00:06,000 --> 00:00:07,000\nA sheep\n",
        ));
        side_search(&mut workspace, media_viewer_video::SearchMessage::Open);
        assert_eq!(
            workspace.media_viewer().shown_overlay(),
            media_viewer_video::Overlay::Subtitles,
            "a clip with subtitles opens their list"
        );
        type_search(&mut workspace, "КОЗА");
        let found = workspace.search_match(true).expect("a cue");
        assert_eq!((found.index, found.start_ms), (0, 2_000));
        type_search(&mut workspace, "sheep");
        assert_eq!(workspace.search_match(true).map(|m| m.index), Some(1));
    }

    #[test]
    fn escape_clears_the_text_then_closes_the_bar() {
        let test_dir = TestDirectory::new(2);
        let mut workspace = searchable_workspace(&test_dir);
        side_search(&mut workspace, media_viewer_video::SearchMessage::Open);
        type_search(&mut workspace, "goat");
        let _ = workspace.update(Message::EscapePressed);
        assert!(workspace.side_search().is_open());
        assert_eq!(workspace.side_search().query(), "");
        let _ = workspace.update(Message::EscapePressed);
        assert!(!workspace.side_search().is_open());
    }

    #[test]
    fn another_clip_starts_with_an_empty_search_and_the_bar_as_it_was() {
        let test_dir = TestDirectory::new(2);
        let mut workspace = searchable_workspace(&test_dir);
        side_search(&mut workspace, media_viewer_video::SearchMessage::Open);
        type_search(&mut workspace, "goat");
        let _ = workspace.update(Message::Folder(folder::Message::SelectFile(1)));
        flush_file_opened(&mut workspace);
        assert!(workspace.side_search().is_open());
        assert_eq!(workspace.side_search().query(), "");
    }

    #[test]
    fn escape_goes_on_to_fullscreen_when_the_bar_is_not_on_screen() {
        let test_dir = TestDirectory::new(2);
        let mut workspace = searchable_workspace(&test_dir);
        side_search(&mut workspace, media_viewer_video::SearchMessage::Open);
        assert!(workspace.media_viewer().marker_list_shown());
        // The list is closed: the bar is open but hidden.
        let _ = workspace.update(Message::MediaViewer(media_viewer::Message::Video(
            media_viewer_video::Message::ToggleMarkerList,
        )));
        assert!(!workspace.media_viewer().marker_list_shown());
        workspace.media_fullscreen = true;
        let _ = workspace.update(Message::EscapePressed);
        assert!(!workspace.media_fullscreen, "the Esc left fullscreen");
        assert!(workspace.side_search().is_open(), "and left the hidden bar");
    }

    #[test]
    fn the_marker_being_edited_stays_listed_whatever_the_search_says() {
        use crate::features::markers::Message as M;
        let test_dir = TestDirectory::new(2);
        let mut workspace = searchable_workspace(&test_dir);
        side_search(&mut workspace, media_viewer_video::SearchMessage::Open);
        type_search(&mut workspace, "goat");
        let markers = workspace
            .file_workspace()
            .markers()
            .expect("markers")
            .to_vec();
        let words = workspace.side_search().words().to_vec();
        let shown = |workspace: &FolderWorkspace| {
            crate::features::markers::view::shown_markers(&markers, workspace.markers(), &words)
        };
        assert_eq!(shown(&workspace), [0, 2]);
        // The row of "sheep" is open, as after F2 on a new marker: it is listed too.
        let guid = markers[1].guid.clone().expect("a guid");
        send_marker(&mut workspace, M::Open(guid), 5_000);
        assert!(workspace.markers().is_editing());
        assert_eq!(shown(&workspace), [0, 1, 2]);
    }

    #[test]
    fn a_marker_just_added_while_the_search_filters_stays_listed() {
        use crate::features::markers::Message as M;
        let test_dir = TestDirectory::new(2);
        let mut workspace = searchable_workspace(&test_dir);
        side_search(&mut workspace, media_viewer_video::SearchMessage::Open);
        type_search(&mut workspace, "goat");
        send_marker(&mut workspace, M::Add, 3_000);
        let markers = workspace
            .file_workspace()
            .markers()
            .expect("markers")
            .to_vec();
        let words = workspace.side_search().words().to_vec();
        let new = markers
            .iter()
            .position(|m| m.start_ms == 3_000)
            .expect("the new marker");
        let shown =
            crate::features::markers::view::shown_markers(&markers, workspace.markers(), &words);
        assert!(shown.contains(&new), "the nameless new marker is listed");
    }

    #[test]
    fn escape_cancels_a_rename_before_it_touches_the_search() {
        let test_dir = TestDirectory::new(2);
        let mut workspace = searchable_workspace(&test_dir);
        side_search(&mut workspace, media_viewer_video::SearchMessage::Open);
        type_search(&mut workspace, "goat");
        let id = file_id_at(&workspace, 0);
        workspace.inline_rename = Some(folder::InlineRename {
            id,
            text: "x.mp4".to_string(),
            error: None,
        });
        let _ = workspace.update(Message::EscapePressed);
        assert!(workspace.inline_rename.is_none(), "the rename is cancelled");
        assert_eq!(workspace.side_search().query(), "goat", "the search stays");
    }
}
