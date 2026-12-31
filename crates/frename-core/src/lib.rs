//! Core logic for frename - file renaming utility.

pub mod ai;
mod app_dir;
mod atomic_write;
pub(crate) mod comment;
mod db;
pub mod demo;
pub mod description;
mod directory;
mod file;
mod file_kind;
mod folder_file;
mod markers;
mod metadata;
pub mod old_settings;
mod ordered;
pub mod playback;
pub mod recent_folders;
pub mod recovery;
mod search;
mod subtitles;
mod tags;
#[cfg(any(test, feature = "test-support"))]
pub mod test_support;
mod text_encoding;
pub mod timecode;
pub(crate) mod transliteration;
pub mod undo;

pub use app_dir::{
    app_data_dir, appimage_gstreamer_registry, is_appimage, log_path, set_app_data_dir,
    DATA_DIR_VAR,
};
pub(crate) use atomic_write::{read, refuse_read_only, remove_file, rename, write_atomically};
pub use db::{
    AppDatabase, AppSettings, AppStateStore, BatchRun, Initializable, LoggingAppStateStore,
    StoredTagStore, UpdateCheckState, VideoSettings, WindowGeometry,
};
pub use directory::Directory;
pub use file::{File, FileId};
pub use file_kind::FileKind;
pub use folder_file::{choose_dropped_path, FolderAndFile};
pub use markers::{
    ai_marker, comment_holds_markers, comment_kept_markers, comment_to_markers, format_marker_line,
    format_marker_time, keep_marker_ids, marker_text_with_moment, markers_from_comment,
    markers_into_comment, markers_text, markers_text_path, markers_to_comment,
    merge_duplicate_markers, native_line_breaks, parse_ai_line, parse_marker_line,
    replace_ai_markers, sort_markers, write_markers_text, CommentToMarkers, Marker, MarkerColor,
    MarkerLine, AI_MARKER_COLOR, MARKER_SNAP_MS, PAUSE_MARKER_COLOR,
};
pub use metadata::{
    active_commented_tag, cache::modified_ms, clean_commented_tag, commented_tag,
    format_in_out_range, marker_storage, metadata_storage, set_comment_storage, set_commented_tag,
    set_in_out_storage, set_marker_storage, use_storage_on_this_thread, write_marker_lines,
    CommentStorage, InOutStorage, MarkerStorage, MarkersError, MetadataMove, MetadataStorage,
    MoveOutcome, Rotation, RotationError, Segment, StorageGuard, DEFAULT_COMMENTED_TAG,
};
pub use ordered::{OrderKey, OrderableEntry, OrderedCollection, OrderedThing};
pub use search::{
    hits as search_hits, matches_all, matching_cues, matching_markers, words as search_words,
    CommentFragment,
};
pub use subtitles::{
    capt_path, cue_length, existing_subtitle_path, open_subtitles, set_cue_length, subtitle_bytes,
    subtitle_candidates, subtitle_cues, subtitle_path, transcript_path, CueLength, SubtitleCue,
    SubtitleFile, SubtitleFormat, SubtitleSize, SubtitleView, Subtitles,
    DEFAULT_SUBTITLE_LANGUAGES,
};
pub use tags::{
    has_forbidden_file_name_char, install_file_tagger, is_allowed_tag_name, same_tag_name,
    set_space_after_tags, space_after_tags, tag_name_problem, CachedFile, DefaultTag, FileSnapshot,
    FileTagger, FileTaggerBackend, FolderInfo, FolderTagStore, InMemoryFileTagger,
    LoggingFileTagger, ProductionFileTagger, SaveAndReparse, Saved, Screenshot, StoredTag, Tag,
    TagColorMapping, TagId, TagList, TagNameProblem, TagOrderState, Unread, DEFAULT_TAGS,
};
pub use timecode::{TimeFormat, TimecodeStyle};
pub use undo::{
    AddMarkerCommand, CheckTagsCommand, CreateTagCommand, DeleteMarkerCommand, DeleteTagCommand,
    History, Mark, NavigateFileCommand, PasteTagsCommand, RenameFileCommand, ReorderTagCommand,
    RotateVideoCommand, SaveTagCommand, SetCommentCommand, SetMarkerColorCommand,
    SetMarkerNameCommand, SetMarkerSpanCommand, SetMarkerTextCommand, SetSegmentCommand,
    SetSegmentEndCommand, SetSegmentStartCommand, StarTagCommand, SyncTagOrderCommand,
    ToggleTagCommand, UndoContext, UndoError,
};
