//! Traits for app state storage: session read/write, stored tags, tag color mapping, and one-time initialization.

use std::path::Path;
use std::time::Duration;

use uuid::Uuid;

use crate::ai::{MomentsMode, SummaryLanguage};
use crate::recent_folders::RecentFolder;
use crate::{
    CommentStorage, CueLength, FolderAndFile, InOutStorage, MarkerStorage, StoredTag,
    SubtitleFormat, SubtitleSize, TagColorMapping, TimecodeStyle,
};

/// Saved window position and size (logical pixels).
#[derive(Debug, Clone, Copy)]
pub struct WindowGeometry {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    /// Whether the window was maximized when last saved.
    pub is_maximized: bool,
    /// Width of the monitor the window was on (logical pixels); 0.0 if unknown.
    pub monitor_width: f32,
    /// Height of the monitor the window was on (logical pixels); 0.0 if unknown.
    pub monitor_height: f32,
    /// Width of the left (media) panel; 0.0 means use default.
    pub left_panel_width: f32,
    /// Width of the folder list (middle) panel; 0.0 means use default.
    pub folder_panel_width: f32,
}

/// Saved video player settings.
#[derive(Debug, Clone, Copy)]
pub struct VideoSettings {
    /// Volume level 0.0..=1.0. Defaults to 1.0.
    pub volume: f32,
}

impl Default for VideoSettings {
    fn default() -> Self {
        Self { volume: 1.0 }
    }
}

/// User-facing app settings, edited in the settings window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppSettings {
    /// Start playing a video as soon as it is opened. Defaults to true.
    pub autoplay_video: bool,
    /// Draw every tag in one neutral color instead of its own palette color. Defaults to false.
    pub monochrome_tags: bool,
    /// Where file comments are saved. Defaults to inside the video file.
    pub comment_storage: CommentStorage,
    /// Where in/out points are saved. Defaults to inside the video.
    pub in_out_storage: InOutStorage,
    /// Where clip markers are saved. Defaults to inside the video file.
    pub marker_storage: MarkerStorage,
    /// Tag checked on videos that get a comment while comments are stored inside them; empty
    /// turns it off. Defaults to [`crate::DEFAULT_COMMENTED_TAG`].
    pub commented_tag: String,
    /// Whether commented videos get [`Self::commented_tag`] at all. Defaults to true.
    pub commented_tag_enabled: bool,
    /// Whether file names put a space after each tag (`Food. clip.mp4`). Defaults to false.
    pub space_after_tags: bool,
    /// The language AI descriptions are written in. Defaults to the subtitles' language.
    pub summary_language: SummaryLanguage,
    /// The id of the model AI descriptions are written with (see
    /// [`clipscribe::Model::from_id`]). Defaults to the cheapest.
    pub ai_model: String,
    /// Which moments AI descriptions get: only what stands out (the default, which alone
    /// suggests an In/Out) or the whole clip.
    pub ai_moments: MomentsMode,
    /// Whether "Describe with AI" also suggests tags from the folder's own tags, in the same
    /// request. Defaults to true.
    pub ai_tag_suggestions: bool,
    /// Languages spoken in the footage, as hints for generating subtitles (codes such as
    /// "en"). Empty: detect automatically. Defaults to
    /// [`crate::DEFAULT_SUBTITLE_LANGUAGES`].
    pub subtitle_languages: Vec<String>,
    /// How long generated subtitle cues may get. Defaults to short.
    pub subtitle_cue_length: CueLength,
    /// How large subtitles are drawn on the video. Defaults to medium.
    pub subtitle_size: SubtitleSize,
    /// How times are written in the player and the lists. Defaults to `mm:ss`.
    pub timecode_style: TimecodeStyle,
    /// UI language code (`en`, `ru`); empty follows the OS language. Defaults to empty. Core
    /// only stores it; the UI owns the supported languages.
    pub ui_language: String,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            autoplay_video: true,
            monochrome_tags: false,
            comment_storage: CommentStorage::default(),
            in_out_storage: InOutStorage::default(),
            marker_storage: MarkerStorage::default(),
            commented_tag: crate::DEFAULT_COMMENTED_TAG.to_string(),
            commented_tag_enabled: true,
            space_after_tags: false,
            summary_language: SummaryLanguage::default(),
            ai_model: clipscribe::MODELS[0].id.to_string(),
            ai_moments: MomentsMode::default(),
            ai_tag_suggestions: true,
            subtitle_languages: crate::DEFAULT_SUBTITLE_LANGUAGES
                .iter()
                .map(|code| code.to_string())
                .collect(),
            subtitle_cue_length: CueLength::default(),
            subtitle_size: SubtitleSize::default(),
            timecode_style: TimecodeStyle::default(),
            ui_language: String::new(),
        }
    }
}

impl AppSettings {
    /// The commented tag as core should use it (see [`crate::set_commented_tag`]): empty while
    /// turned off.
    pub fn effective_commented_tag(&self) -> &str {
        if self.commented_tag_enabled {
            &self.commented_tag
        } else {
            ""
        }
    }
}

/// The update check's saved state (Settings -> Updates).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpdateCheckState {
    /// Check for updates in the background when frename starts. Defaults to true.
    pub check_on_start: bool,
    /// When the last successful check ran, in seconds since the Unix epoch; 0 for never.
    pub last_check: u64,
    /// The newest version the last check found (`0.68.0`); empty when none was found.
    pub newest_version: String,
    /// The version (`0.68.0`) frename last started as, to tell the first start of a newer one;
    /// empty before any start recorded it.
    pub seen_version: String,
}

impl Default for UpdateCheckState {
    fn default() -> Self {
        Self {
            check_on_start: true,
            last_check: 0,
            newest_version: String::new(),
            seen_version: String::new(),
        }
    }
}

/// The last batch action run, and its options, so batch mode reopens with them selected (#65).
/// Options are simple `key=value` pairs the UI's own action list understands; a key it no longer
/// has, or a value it cannot parse, is for the reader to fall back on quietly.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BatchRun {
    /// The stable id of the action that ran (see the UI's action list); empty when none has run
    /// yet.
    pub action: String,
    pub options: Vec<(String, String)>,
}

/// Interface for storing and restoring app state (last folder and file, window geometry).
/// Implemented by the application database and by the test fake (e.g. `FakeAppStorage`).
/// Pass by value (e.g. `Box<dyn AppStateStore>`); no singleton, connection is opened per use.
pub trait AppStateStore: Send + Sync {
    /// Returns the last opened folder and file in it, if any.
    fn get_last_session(&self) -> Option<FolderAndFile>;

    /// Sets the last opened folder and file in it (inserts or updates). It also records the
    /// folder as opened now in the recent folders ([`Self::record_recent_folder`]), so every way of
    /// opening a folder lands in that list.
    fn set_last_folder_and_file(&self, value: &FolderAndFile);

    /// The folders opened recently, newest first, each once, at most
    /// [`crate::recent_folders::MAX_RECENT_FOLDERS`] (#63).
    fn get_recent_folders(&self) -> Vec<RecentFolder> {
        Vec::new()
    }

    /// Records that `value`'s folder was opened at `opened_at_ms` (Unix milliseconds): it moves to
    /// the top of the recent folders, and with a file in `value` remembers that file (see
    /// [`crate::recent_folders::record`]).
    fn record_recent_folder(&self, _value: &FolderAndFile, _opened_at_ms: i64) {}

    /// Takes one folder off the recent folders.
    fn forget_recent_folder(&self, _folder: &Path) {}

    /// Empties the recent folders.
    fn clear_recent_folders(&self) {}

    /// Returns the saved window geometry, if any.
    fn get_window_state(&self) -> Option<WindowGeometry> {
        None
    }

    /// Saves the window geometry (position + size).
    fn set_window_state(&self, _geometry: WindowGeometry) {}

    /// Returns the saved video settings, if any.
    fn get_video_settings(&self) -> Option<VideoSettings> {
        None
    }

    /// Saves the video settings.
    fn set_video_settings(&self, _settings: VideoSettings) {}

    /// Returns the saved app settings, if any.
    fn get_app_settings(&self) -> Option<AppSettings> {
        None
    }

    /// Saves the app settings.
    fn set_app_settings(&self, _settings: AppSettings) {}

    /// Returns the saved update check state, if any.
    fn get_update_check(&self) -> Option<UpdateCheckState> {
        None
    }

    /// Saves the update check state.
    fn set_update_check(&self, _state: UpdateCheckState) {}

    /// Returns the last batch action run and its options, if any.
    fn get_batch_run(&self) -> Option<BatchRun> {
        None
    }

    /// Saves the last batch action run and its options.
    fn set_batch_run(&self, _run: BatchRun) {}

    /// Where playback stopped in the clip at `clip` (#161), if that is remembered.
    fn get_playback_position(&self, _clip: &Path) -> Option<Duration> {
        None
    }

    /// Remembers where playback stopped in the clip at `clip`; a moment too near its start to be
    /// worth continuing ([`crate::playback::worth_remembering`]) forgets it instead.
    fn set_playback_position(&self, _clip: &Path, _position: Duration) {}

    /// The clip at `from` was renamed to `to`: its remembered position goes along.
    fn move_playback_position(&self, _from: &Path, _to: &Path) {}

    /// `folder` now lists the files `names`: the playback positions and subtitle picks (#593) of
    /// files that are gone are dropped, or follow a file renamed outside frename (see
    /// [`crate::playback::tidy`]).
    fn tidy_after_listing(&self, _folder: &Path, _names: &[String]) {}

    /// The subtitle file the editor picked to show for the clip at `clip` (#242), if any.
    fn get_subtitle_choice(&self, _clip: &Path) -> Option<SubtitleFormat> {
        None
    }

    /// Remembers which subtitle file `clip` shows.
    fn set_subtitle_choice(&self, _clip: &Path, _choice: SubtitleFormat) {}

    /// The clip at `from` was renamed to `to`: the subtitle file picked for it goes along.
    fn move_subtitle_choice(&self, _from: &Path, _to: &Path) {}
}

/// Interface for stored tags and tag color mapping. Tags are keyed by tag id (UUID); tag colors are keyed by tag name.
pub trait StoredTagStore: Send + Sync {
    /// Returns stored tags in sort order (no color; use tag color mapping for colors).
    fn get_stored_tags(&self) -> Result<Vec<StoredTag>, Box<dyn std::error::Error + Send + Sync>>;

    /// Returns the tag name -> color index mapping (tag colors keyed by tag name).
    fn get_tag_color_mapping(
        &self,
    ) -> Result<TagColorMapping, Box<dyn std::error::Error + Send + Sync>>;

    /// Saves or updates a stored tag by id: insert if id not present, else update name and color.
    fn save_tag(
        &mut self,
        tag: StoredTag,
        color_index: u8,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>>;

    /// Removes a tag by tag id (UUID) from stored_tags and its entry from tag_color_mapping (by tag name).
    fn remove_stored_tag_by_id(
        &mut self,
        tag_id: Uuid,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>>;

    /// Puts the given stored tags in the order of their keys (after a tag is added or brought back, and when the order changes). Ids not present in the store are ignored; stored tags not given keep their place.
    fn update_tag_orders(
        &mut self,
        tag_orders: &[(Uuid, i64)],
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>>;
}

/// One-time setup (e.g. run migrations). Implemented by the database; the logging decorator wraps it.
pub trait Initializable: Send + Sync {
    /// Performs one-time setup. Call once at startup before using the store.
    fn initialize(&self) -> Result<(), rusqlite::Error>;
}
